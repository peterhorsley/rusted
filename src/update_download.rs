use semver::Version;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use url::Url;

const RELEASE_DOWNLOADS: &str = "https://github.com/peterhorsley/rusted/releases/download";
const MAX_SIGNATURE: u64 = 4096;
const MAX_EXECUTABLE: u64 = 256 * 1024 * 1024;

// A verified update next to the installed executable. Dropping it removes the file unless it
// has been renamed into place.
pub(crate) struct StagedUpdate {
    path: PathBuf,
}

impl StagedUpdate {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for StagedUpdate {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                app_log!("Cannot remove update {}: {error}", self.path.display());
            }
            _ => {}
        }
    }
}

pub(crate) fn start(
    version: Version,
    ctx: eframe::egui::Context,
) -> io::Result<Receiver<Result<StagedUpdate, String>>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("update-download".into())
        .spawn(move || {
            let result = download(&version);
            match &result {
                Ok(staged) => app_log!("Update download: version {version} verified and staged at {}", staged.path().display()),
                Err(error) => app_log!("Update download failed: {error}"),
            }
            // If the receiver was dropped (cancelled), the unsent update is removed on drop.
            let _ = sender.send(result);
            ctx.request_repaint();
        })?;
    Ok(receiver)
}

pub(crate) fn download(version: &Version) -> Result<StagedUpdate, String> {
    app_log!("Update download: starting version {version}");
    let current = Version::parse(env!("RUSTED_VERSION"))
        .map_err(|error| format!("Invalid installed version: {error}"))?;
    if version.cmp_precedence(&current) != std::cmp::Ordering::Greater {
        return Err("The update is not newer than the installed version".into());
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("Cannot determine the executable location: {error}"))?;
    let directory = executable
        .parent()
        .ok_or("Cannot determine the executable directory")?;
    let agent = ureq::AgentBuilder::new()
        .https_only(true)
        .redirects(0)
        .timeout(Duration::from_secs(120))
        .build();
    download_with(
        &agent,
        crate::update::RELEASE_URL,
        RELEASE_DOWNLOADS,
        directory,
        version,
        allowed_download_url,
        |file, signature, version| {
            crate::update_signature::verify_executable(file, signature, version)
        },
    )
}

fn allowed_download_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port_or_known_default() == Some(443)
        && matches!(
            url.host_str(),
            Some("api.github.com" | "github.com" | "release-assets.githubusercontent.com")
        )
}

fn get(
    agent: &ureq::Agent,
    url: &str,
    accept: &str,
    allowed: impl Fn(&Url) -> bool,
) -> Result<ureq::Response, String> {
    let mut url = Url::parse(url).map_err(|error| format!("Invalid update URL: {error}"))?;
    for redirects in 0..=5 {
        if !allowed(&url) {
            return Err("Update request redirected to an untrusted URL".into());
        }
        app_log!("Update request: GET {url}");
        let response = agent
            .get(url.as_str())
            .set("User-Agent", "RustEd-update-download")
            .set("Accept", accept)
            .call()
            .map_err(|error| {
                app_log!("Update request to {url} failed: {error}");
                match error {
                    ureq::Error::Status(status, _) => format!("Update request failed: HTTP {status}"),
                    ureq::Error::Transport(error) => format!("Update request failed: {}", error.kind()),
                }
            })?;
        match response.status() {
            200 => return Ok(response),
            301 | 302 | 303 | 307 | 308 if redirects < 5 => {
                let location = response
                    .header("Location")
                    .ok_or("Update redirect has no location")?;
                app_log!("Update request redirected to {location}");
                url = url
                    .join(location)
                    .map_err(|_| "Invalid update redirect location")?;
            }
            301 | 302 | 303 | 307 | 308 => return Err("Too many update redirects".into()),
            status => return Err(format!("Unexpected update response: HTTP {status}")),
        }
    }
    unreachable!()
}

fn read_bounded(reader: impl Read, limit: u64, description: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read {description}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{description} is too large"));
    }
    Ok(bytes)
}

fn copy_executable(reader: impl Read, writer: &mut impl Write, limit: u64) -> Result<(), String> {
    let count = io::copy(&mut reader.take(limit + 1), writer)
        .map_err(|error| format!("Cannot download update: {error}"))?;
    if count > limit {
        return Err("Update executable is too large".into());
    }
    Ok(())
}

fn release_tag(body: &[u8], version: &Version) -> Result<String, String> {
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("Updates require a numeric release version".into());
    }
    let release: serde_json::Value = serde_json::from_slice(body)
        .map_err(|error| format!("Invalid GitHub response: {error}"))?;
    if release.get("draft").and_then(|value| value.as_bool()) != Some(false)
        || release.get("prerelease").and_then(|value| value.as_bool()) != Some(false)
    {
        return Err("GitHub response is not a published stable release".into());
    }
    let tag = release
        .get("tag_name")
        .and_then(|value| value.as_str())
        .ok_or("GitHub response has no release tag")?;
    let numeric = version.to_string();
    if tag != numeric && tag != format!("v{numeric}") {
        return Err("The latest release changed; check for updates again".into());
    }
    let assets = release
        .get("assets")
        .and_then(|value| value.as_array())
        .ok_or("GitHub response has no asset list")?;
    for name in ["RustEd.exe", "RustEd.exe.minisig"] {
        let matches: Vec<_> = assets
            .iter()
            .filter(|asset| asset.get("name").and_then(|value| value.as_str()) == Some(name))
            .collect();
        if matches.len() != 1
            || matches[0].get("state").and_then(|value| value.as_str()) != Some("uploaded")
        {
            return Err(format!(
                "The latest release does not have exactly one uploaded {name}"
            ));
        }
    }
    Ok(tag.to_owned())
}

fn download_with(
    agent: &ureq::Agent,
    release_url: &str,
    download_base: &str,
    directory: &Path,
    version: &Version,
    allowed: impl Fn(&Url) -> bool + Copy,
    verify: impl Fn(&mut File, &str, &Version) -> io::Result<()>,
) -> Result<StagedUpdate, String> {
    let response = get(agent, release_url, "application/vnd.github+json", allowed)?;
    let body = read_bounded(
        response.into_reader(),
        crate::update::MAX_RESPONSE,
        "GitHub response",
    )?;
    let tag = release_tag(&body, version)?;
    app_log!("Update download: release {tag} has RustEd.exe and RustEd.exe.minisig");
    let base = format!("{download_base}/{tag}");
    let signature = get(
        agent,
        &format!("{base}/RustEd.exe.minisig"),
        "application/octet-stream",
        allowed,
    )?;
    let signature = read_bounded(signature.into_reader(), MAX_SIGNATURE, "Update signature")?;
    let signature = std::str::from_utf8(&signature)
        .map_err(|error| format!("Invalid update signature encoding: {error}"))?;
    let response = get(
        agent,
        &format!("{base}/RustEd.exe"),
        "application/octet-stream",
        allowed,
    )?;

    let path = directory.join(format!("RustEd_{version}.exe"));
    // Exclusive until verified, so nothing can change the file between download and check.
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .map_err(|error| format!("Cannot create {}: {error}", path.display()))?;
    let staged = StagedUpdate { path };
    let result = (|| -> Result<(), String> {
        copy_executable(response.into_reader(), &mut file, MAX_EXECUTABLE)?;
        file.flush()
            .and_then(|_| file.sync_all())
            .and_then(|_| file.rewind())
            .map_err(|error| format!("Cannot save downloaded update: {error}"))?;
        verify(&mut file, signature, version)
            .map_err(|error| format!("Cannot verify downloaded update: {error}"))?;
        app_log!("Update download: signature verified for {} ({} bytes)", staged.path.display(), file.metadata().map_or(0, |metadata| metadata.len()));
        Ok(())
    })();
    // The exclusive handle must be closed before a failed update can be removed.
    drop(file);
    result?;
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_signature::tests::{KEY, SIGNATURE};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn release(tag: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": "RustEd.exe", "state": "uploaded"},
                {"name": "RustEd.exe.minisig", "state": "uploaded"}
            ]
        }))
        .unwrap()
    }

    fn serve(
        responses: Vec<(&'static str, &'static str, Vec<u8>, Option<usize>)>,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for (path, status, body, advertised_size) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert_ne!(count, 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                assert!(String::from_utf8_lossy(&request).starts_with(&format!("GET {path} ")));
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    advertised_size.unwrap_or(body.len())
                )
                .unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        (address, server)
    }

    fn test_directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "rusted-download-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    fn test_agent() -> ureq::Agent {
        ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .timeout(Duration::from_secs(5))
            .redirects(0)
            .build()
    }

    fn allow_local(url: &Url) -> bool {
        url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
    }

    fn verify_fixture(file: &mut File, signature: &str, version: &Version) -> io::Result<()> {
        crate::update_signature::verify_with_key(file, signature, version, KEY)
    }

    fn responses(
        binary: &[u8],
        advertised_size: Option<usize>,
    ) -> Vec<(&'static str, &'static str, Vec<u8>, Option<usize>)> {
        vec![
            ("/latest", "200 OK", release("v1.2.3"), None),
            (
                "/v1.2.3/RustEd.exe.minisig",
                "200 OK",
                SIGNATURE.as_bytes().to_vec(),
                None,
            ),
            (
                "/v1.2.3/RustEd.exe",
                "200 OK",
                binary.to_vec(),
                advertised_size,
            ),
        ]
    }

    #[test]
    fn downloads_verifies_and_removes_versioned_executable_when_dropped() {
        let directory = test_directory();
        let (address, server) = serve(responses(b"test", None));
        let staged = download_with(
            &test_agent(),
            &format!("{address}/latest"),
            &address,
            &directory,
            &Version::parse("1.2.3").unwrap(),
            allow_local,
            verify_fixture,
        )
        .unwrap();
        let path = directory.join("RustEd_1.2.3.exe");
        assert_eq!(staged.path(), path);
        assert_eq!(std::fs::read(&path).unwrap(), b"test");
        drop(staged);
        assert!(!path.exists());
        server.join().unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn rejects_tampered_and_truncated_downloads_without_leaving_files() {
        let directory = test_directory();
        let version = Version::parse("1.2.3").unwrap();
        for (body, advertised_size) in [(&b"TEST"[..], None), (&b"test"[..], Some(20))] {
            let (address, server) = serve(responses(body, advertised_size));
            let result = download_with(
                &test_agent(),
                &format!("{address}/latest"),
                &address,
                &directory,
                &version,
                allow_local,
                verify_fixture,
            );
            assert!(result.is_err());
            assert!(!directory.join("RustEd_1.2.3.exe").exists());
            server.join().unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn rejects_missing_or_invalid_signatures() {
        let directory = test_directory();
        let version = Version::parse("1.2.3").unwrap();
        let mut invalid = responses(b"test", None);
        invalid[1].2 = b"invalid".to_vec();
        let (address, server) = serve(invalid);
        let result = download_with(
            &test_agent(),
            &format!("{address}/latest"),
            &address,
            &directory,
            &version,
            allow_local,
            verify_fixture,
        );
        assert!(result.is_err());
        assert!(!directory.join("RustEd_1.2.3.exe").exists());
        server.join().unwrap();

        let (address, server) = serve(vec![
            ("/latest", "200 OK", release("v1.2.3"), None),
            (
                "/v1.2.3/RustEd.exe.minisig",
                "404 Not Found",
                Vec::new(),
                None,
            ),
        ]);
        let result = download_with(
            &test_agent(),
            &format!("{address}/latest"),
            &address,
            &directory,
            &version,
            allow_local,
            verify_fixture,
        );
        assert!(result.is_err());
        assert!(!directory.join("RustEd_1.2.3.exe").exists());
        server.join().unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn never_overwrites_an_existing_versioned_file() {
        let directory = test_directory();
        let path = directory.join("RustEd_1.2.3.exe");
        std::fs::write(&path, "existing").unwrap();
        let (address, server) = serve(responses(b"test", None));
        let result = download_with(
            &test_agent(),
            &format!("{address}/latest"),
            &address,
            &directory,
            &Version::parse("1.2.3").unwrap(),
            allow_local,
            verify_fixture,
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn rejects_bad_release_metadata_and_oversized_downloads() {
        let version = Version::parse("1.2.3").unwrap();
        assert_eq!(release_tag(&release("v1.2.3"), &version).unwrap(), "v1.2.3");
        assert!(release_tag(&release("1.2.4"), &version).is_err());
        let mut value: serde_json::Value = serde_json::from_slice(&release("1.2.3")).unwrap();
        value["assets"].as_array_mut().unwrap().pop();
        assert!(release_tag(&serde_json::to_vec(&value).unwrap(), &version).is_err());
        assert!(
            release_tag(
                &release("1.2.3-alpha"),
                &Version::parse("1.2.3-alpha").unwrap()
            )
            .is_err()
        );
        assert!(read_bounded(&b"1234"[..], 3, "Signature").is_err());
        assert!(copy_executable(&b"1234"[..], &mut Vec::new(), 3).is_err());
    }

    #[test]
    fn refuses_to_download_the_installed_version() {
        let current = Version::parse(env!("RUSTED_VERSION")).unwrap();
        let receiver = start(current, eframe::egui::Context::default()).unwrap();
        assert!(
            receiver
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .err()
                .unwrap()
                .contains("not newer")
        );
    }

    #[test]
    fn allows_only_https_github_release_hosts() {
        assert!(allowed_download_url(
            &Url::parse("https://github.com/x").unwrap()
        ));
        assert!(allowed_download_url(
            &Url::parse("https://release-assets.githubusercontent.com/x").unwrap()
        ));
        for value in [
            "http://github.com/x",
            "https://github.com.evil.example/x",
            "https://user@github.com/x",
            "https://github.com:444/x",
            "https://127.0.0.1/x",
        ] {
            assert!(!allowed_download_url(&Url::parse(value).unwrap()));
        }
    }

    #[test]
    fn follows_allowed_redirects_and_rejects_untrusted_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for response in [
                "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                "HTTP/1.1 302 Found\r\nLocation: https://untrusted.example/file\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = [0; 1024];
                assert_ne!(stream.read(&mut request).unwrap(), 0);
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let response = get(
            &test_agent(),
            &address,
            "application/octet-stream",
            allow_local,
        )
        .unwrap();
        assert_eq!(response.into_string().unwrap(), "ok");
        let error = get(
            &test_agent(),
            &address,
            "application/octet-stream",
            allow_local,
        )
        .err()
        .unwrap();
        assert!(error.contains("untrusted"));
        server.join().unwrap();
    }
}
