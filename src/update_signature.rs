use minisign_verify::{PublicKey, Signature};
use semver::Version;
use std::io::{self, Read};

const PUBLIC_KEY: &str = include_str!("..\\.github\\release-signing.pub");
const MAX_SIGNATURE_BYTES: usize = 4096;

pub(crate) fn verify_executable(
    executable: impl Read,
    signature: &str,
    version: &Version,
) -> io::Result<()> {
    verify_with_key(executable, signature, version, PUBLIC_KEY)
}

pub(super) fn verify_with_key(
    mut executable: impl Read,
    signature: &str,
    version: &Version,
    public_key: &str,
) -> io::Result<()> {
    if signature.len() > MAX_SIGNATURE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Update signature is too large",
        ));
    }
    let key = PublicKey::decode(public_key).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Invalid update public key: {error}"),
        )
    })?;
    let signature = Signature::decode(signature).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid update signature: {error}"),
        )
    })?;
    let mut verifier = key.verify_stream(&signature).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid update signature: {error}"),
        )
    })?;
    let mut buffer = [0; 8192];
    loop {
        let count = match executable.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            break;
        }
        verifier.update(&buffer[..count]);
    }
    verifier.finalize().map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Update signature verification failed: {error}"),
        )
    })?;
    let expected = format!("rusted-update-v1 version={version} target=x86_64-pc-windows-msvc");
    if signature.trusted_comment() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Update signature has an unexpected version or target",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const KEY: &str = "untrusted comment: minisign public key 5F69BB5E5952AFB1\nRWSxr1JZXrtpXz55tlkkmaoJM1E6oaXorQ4echrI9S3uWyZRVGwx1jiP\n";
    pub(crate) const SIGNATURE: &str = concat!(
        "untrusted comment: signature from minisign secret key\n",
        "RUSxr1JZXrtpX4JswVbjSngfILoe0VLMfyNyCZ4CMhii4R1Nj1cYDUCh7QIXfzin7bEmdBENj5Kmdj2Bb7kS6YuYId8pamD3RgA=\n",
        "trusted comment: rusted-update-v1 version=1.2.3 target=x86_64-pc-windows-msvc\n",
        "S9euRzdpYD35scQ1MhsgeOJdUzoR0Sqa0LzYUZ2gNXFD+495gYxyLEhhri+Tvl8WZtlcI+smLwHnQCeL9aZZAg=="
    );
    const EXTRA_METADATA_SIGNATURE: &str = concat!(
        "untrusted comment: signature from minisign secret key\n",
        "RUSxr1JZXrtpXym7HXL+SXsUaPczCi71hpL48kHXIGAB972gnUbNT/pCJHQmPbFJli1LJxo1jRANMSevyDcMp41iQCQal/863gc=\n",
        "trusted comment: rusted-update-v1 version=1.2.3 target=x86_64-pc-windows-msvc session-restore=1\n",
        "VoY1NiCUOkglb0uHF64Fvh58aHZ9ehozzyozLko9eKLCfbx6N4BER+Bau1n+vOpmX2G2NyRa+aLwAraavH/nBg=="
    );
    const OTHER_TARGET_SIGNATURE: &str = concat!(
        "untrusted comment: signature from minisign secret key\n",
        "RUSxr1JZXrtpXxqdXPz8ONv/5KvoBmGnQ0vfuE4JllOBW2SA8wHqoIH9mXaeJ+omUvVuCYSkJ53rgo9v3vCm8I5wM78lVzOb1ww=\n",
        "trusted comment: rusted-update-v1 version=1.2.3 target=aarch64-pc-windows-msvc session-restore=1\n",
        "sijUPMt56fuuQsn9Kt4CATcU3IT9N4fQdizr3/2nU+mV1e2y1mh8KzTTBtoWa6DvrMwiCk/UOmSsSaYR5vlLBA=="
    );

    #[test]
    fn release_signer_declares_the_expected_metadata() {
        let script = include_str!("..\\.github\\scripts\\sign-release.ps1");
        let expected = "$comment = \"rusted-update-v1 version=$Version target=x86_64-pc-windows-msvc\"";
        assert!(script.lines().any(|line| line.trim() == expected));
    }

    #[test]
    fn verifies_executable_and_authenticated_metadata() {
        let version = Version::parse("1.2.3").unwrap();
        verify_with_key(&b"test"[..], SIGNATURE, &version, KEY).unwrap();
        assert!(verify_with_key(&b"TEST"[..], SIGNATURE, &version, KEY).is_err());
        assert!(
            verify_with_key(
                &b"test"[..],
                SIGNATURE,
                &Version::parse("1.2.4").unwrap(),
                KEY
            )
            .is_err()
        );
        assert!(
            verify_with_key(
                &b"test"[..],
                &SIGNATURE.replace("x86_64", "aarch64"),
                &version,
                KEY
            )
            .is_err()
        );
        assert!(
            verify_with_key(&b"test"[..], OTHER_TARGET_SIGNATURE, &version, KEY)
                .unwrap_err()
                .to_string()
                .contains("unexpected version or target")
        );
        assert!(
            verify_with_key(&b"test"[..], EXTRA_METADATA_SIGNATURE, &version, KEY)
                .unwrap_err()
                .to_string()
                .contains("unexpected version or target")
        );
        PublicKey::decode(PUBLIC_KEY).unwrap();
        assert!(verify_executable(&b"test"[..], SIGNATURE, &version).is_err());
        assert!(verify_with_key(&b"test"[..], "invalid", &version, KEY).is_err());
        assert!(
            verify_with_key(
                &b"test"[..],
                &"x".repeat(MAX_SIGNATURE_BYTES + 1),
                &version,
                KEY
            )
            .is_err()
        );
        assert!(
            verify_with_key(
                &b"test"[..],
                &SIGNATURE.replacen("RUSx", "RWSx", 1),
                &version,
                KEY
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_a_modified_trusted_comment() {
        let version = Version::parse("1.2.3").unwrap();
        let modified = SIGNATURE.replace(
            "target=x86_64-pc-windows-msvc\n",
            "target=x86_64-pc-windows-msvc session-restore=1\n",
        );
        let error = verify_with_key(&b"test"[..], &modified, &version, KEY).unwrap_err();
        assert!(error.to_string().contains("signature"));
    }

    #[test]
    fn propagates_executable_read_errors() {
        struct BrokenReader;
        impl Read for BrokenReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "read failed",
                ))
            }
        }
        let error = verify_with_key(
            BrokenReader,
            SIGNATURE,
            &Version::parse("1.2.3").unwrap(),
            KEY,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}
