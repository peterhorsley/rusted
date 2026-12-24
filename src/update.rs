use eframe::egui;
use semver::Version;
use std::io::Read;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

pub(super) const RELEASE_URL: &str = "https://api.github.com/repos/peterhorsley/rusted/releases/latest";
pub(super) const MAX_RESPONSE: u64 = 512 * 1024;

pub(crate) type CheckResult = Result<Option<Version>, String>;

pub(crate) fn start(ctx: egui::Context) -> std::io::Result<Receiver<CheckResult>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new().name("update-check".into()).spawn(move || {
        app_log!("Update check: querying {RELEASE_URL} (installed version {})", env!("RUSTED_VERSION"));
        let result = check(RELEASE_URL, env!("RUSTED_VERSION"));
        match &result {
            Ok(Some(version)) => app_log!("Update check: version {version} is available"),
            Ok(None) => app_log!("Update check: the installed version is up to date"),
            Err(error) => app_log!("Update check failed: {error}"),
        }
        let _ = sender.send(result);
        ctx.request_repaint();
    })?;
    Ok(receiver)
}

fn check(url: &str, current: &str) -> CheckResult {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .redirects(0)
        .build();
    check_with_agent(&agent, url, current)
}

fn check_with_agent(agent: &ureq::Agent, url: &str, current: &str) -> CheckResult {
    let response = agent.get(url)
        .set("User-Agent", "RustEd-update-check")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| format!("GitHub request failed: {error}"))?;
    let mut body = Vec::new();
    response.into_reader().take(MAX_RESPONSE + 1).read_to_end(&mut body)
        .map_err(|error| format!("Cannot read GitHub response: {error}"))?;
    if body.len() as u64 > MAX_RESPONSE {
        return Err("GitHub response is too large".into());
    }
    parse_release(&body, current)
}

fn parse_release(body: &[u8], current: &str) -> CheckResult {
    let current = Version::parse(current)
        .map_err(|error| format!("Invalid installed version: {error}"))?;
    let release: serde_json::Value = serde_json::from_slice(body)
        .map_err(|error| format!("Invalid GitHub response: {error}"))?;
    let tag = release.get("tag_name").and_then(|value| value.as_str())
        .ok_or("GitHub response has no release tag")?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|error| format!("Invalid release version {tag:?}: {error}"))?;
    if release.get("draft").and_then(|value| value.as_bool()) != Some(false)
        || release.get("prerelease").and_then(|value| value.as_bool()) != Some(false)
    {
        return Err("GitHub response is not a published stable release".into());
    }
    // A branch build (pre-release or build metadata) of the same version counts as newer than the release.
    if (version.major, version.minor, version.patch) <= (current.major, current.minor, current.patch) {
        return Ok(None);
    }
    let assets = release.get("assets").and_then(|value| value.as_array())
        .ok_or("GitHub response has no asset list")?;
    if !assets.iter().any(|asset| {
        asset.get("name").and_then(|value| value.as_str()) == Some("RustEd.exe")
            && asset.get("state").and_then(|value| value.as_str()) == Some("uploaded")
    }) {
        return Err("The latest release has no uploaded RustEd.exe".into());
    }
    Ok(Some(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn release(tag: &str, assets: serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false, "assets": assets,
        })).unwrap()
    }

    fn executable() -> serde_json::Value {
        serde_json::json!([{"name": "RustEd.exe", "state": "uploaded"}])
    }

    #[test]
    fn compares_releases_using_semver_precedence() {
        assert_eq!(parse_release(&release("v1.10.0", executable()), "1.9.9").unwrap().unwrap().to_string(), "1.10.0");
        assert!(parse_release(&release("1.2.3", executable()), "1.2.3+42").unwrap().is_none());
        assert!(parse_release(&release("1.2.3", executable()), "1.2.4").unwrap().is_none());
        assert!(parse_release(&release("1.2.3", executable()), "1.2.3-alpha.1+42").unwrap().is_none());
        assert!(parse_release(&release("0.2.5", executable()), "0.2.5-alpha.1+3").unwrap().is_none());
        assert!(parse_release(&release("1.2.4", executable()), "1.2.3-alpha.1+42").unwrap().is_some());
    }

    #[test]
    fn rejects_invalid_or_unusable_releases() {
        assert!(parse_release(b"invalid", "1.0.0").is_err());
        assert!(parse_release(&release("build-123", executable()), "1.0.0").is_err());
        assert!(parse_release(&release("2.0.0", serde_json::json!([])), "1.0.0").is_err());
        assert!(parse_release(&release("2.0.0", serde_json::json!([{"name":"RustEd.exe","state":"new"}])), "1.0.0").is_err());
        assert!(parse_release(&release("2.0.0", executable()), "invalid").is_err());
        let prerelease = serde_json::json!({"tag_name":"2.0.0", "draft":false, "prerelease":true, "assets":executable()});
        assert!(parse_release(&serde_json::to_vec(&prerelease).unwrap(), "1.0.0").is_err());
    }

    fn serve_once(status: &str, body: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest", listener.local_addr().unwrap());
        let status = status.to_owned();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0);
                request.extend_from_slice(&buffer[..count]);
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(&body).unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, server)
    }

    #[test]
    fn checks_http_response_and_reports_failures() {
        let agent = ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .timeout(Duration::from_secs(5))
            .redirects(0)
            .build();
        let (url, server) = serve_once("200 OK", release("2.0.0", executable()));
        assert_eq!(check_with_agent(&agent, &url, "1.0.0").unwrap().unwrap().to_string(), "2.0.0");
        let request = server.join().unwrap().to_ascii_lowercase();
        assert!(request.contains("user-agent: rusted-update-check"));
        assert!(request.contains("accept: application/vnd.github+json"));

        let (url, server) = serve_once("503 Service Unavailable", Vec::new());
        assert!(check_with_agent(&agent, &url, "1.0.0").unwrap_err().contains("503"));
        server.join().unwrap();

        let (url, server) = serve_once("200 OK", vec![b'x'; MAX_RESPONSE as usize + 1]);
        assert!(check_with_agent(&agent, &url, "1.0.0").unwrap_err().contains("too large"));
        server.join().unwrap();
    }

    #[test]
    #[ignore = "requires network access to GitHub"]
    fn checks_live_github_release() {
        assert!(check(RELEASE_URL, "0.0.0").unwrap().is_some());
    }
}
