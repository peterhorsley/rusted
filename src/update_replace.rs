use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

// Tells the restarted process to wait for the previous instance to exit.
pub(crate) const RESTART_ARGUMENT: &str = "--rusted-restart";

fn backup_path(installed: &Path) -> PathBuf {
    let mut backup = installed.as_os_str().to_owned();
    backup.push(".old");
    backup.into()
}

// A running executable can be renamed but not overwritten, so the current executable is moved
// aside and the update takes its place. The previous version stays next to it as `.old`.
pub(crate) fn replace_and_restart(staged: &Path, installed: &Path) -> io::Result<()> {
    replace_and_start(staged, installed, |executable| {
        let child = Command::new(executable).arg(RESTART_ARGUMENT).spawn()?;
        app_log!("Started the updated RustEd (process {})", child.id());
        Ok(())
    })
}

fn replace_and_start(
    staged: &Path,
    installed: &Path,
    start: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let backup = backup_path(installed);
    app_log!("Replacing {} with {}; the current executable becomes {}", installed.display(), staged.display(), backup.display());
    std::fs::rename(installed, &backup).map_err(|error| {
        app_log!("Cannot move {} aside: {error}", installed.display());
        io::Error::new(error.kind(), format!("Cannot move the current executable aside: {error}"))
    })?;
    if let Err(error) = std::fs::rename(staged, installed) {
        return Err(roll_back(&backup, installed, format!("Cannot move the update into place: {error}")));
    }
    start(installed).map_err(|error| roll_back(&backup, installed, format!("Cannot start the updated RustEd: {error}")))
}

fn roll_back(backup: &Path, installed: &Path, reason: String) -> io::Error {
    app_log!("{reason}; restoring {}", backup.display());
    match std::fs::rename(backup, installed) {
        Ok(()) => {
            app_log!("Restored the original executable");
            io::Error::other(reason)
        }
        Err(error) => {
            app_log!("Cannot restore the original executable from {}: {error}", backup.display());
            io::Error::other(format!(
                "{reason}; cannot restore the original executable from {}: {error}",
                backup.display()
            ))
        }
    }
}

// Best effort: the previous process may still be exiting, in which case a later launch retries.
pub(crate) fn remove_backup() {
    let Ok(installed) = std::env::current_exe() else { return };
    let backup = backup_path(&installed);
    match std::fs::remove_file(&backup) {
        Ok(()) => app_log!("Removed the previous version {}", backup.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => app_log!("Cannot remove the previous version {}: {error}", backup.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture {
        dir: PathBuf,
        installed: PathBuf,
        staged: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "rusted-replace-test-{}-{}",
                std::process::id(),
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
            ));
            std::fs::create_dir(&dir).unwrap();
            let fixture = Self {
                installed: dir.join("RustEd.exe"),
                staged: dir.join("RustEd_2.0.0.exe"),
                dir,
            };
            std::fs::write(&fixture.installed, b"old version").unwrap();
            std::fs::write(&fixture.staged, b"new version").unwrap();
            fixture
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).unwrap();
        }
    }

    #[test]
    fn installs_update_and_keeps_previous_version_as_backup() {
        let fixture = Fixture::new();
        replace_and_start(&fixture.staged, &fixture.installed, |executable| {
            assert_eq!(std::fs::read(executable).unwrap(), b"new version");
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(&fixture.installed).unwrap(), b"new version");
        assert_eq!(std::fs::read(backup_path(&fixture.installed)).unwrap(), b"old version");
        assert!(!fixture.staged.exists());
    }

    #[test]
    fn restores_original_when_the_update_cannot_start() {
        let fixture = Fixture::new();
        let error = replace_and_start(&fixture.staged, &fixture.installed, |_| {
            Err(io::Error::other("blocked"))
        })
        .unwrap_err();
        assert!(error.to_string().contains("blocked"));
        assert_eq!(std::fs::read(&fixture.installed).unwrap(), b"old version");
        assert!(!backup_path(&fixture.installed).exists());
    }

    #[test]
    fn restores_original_when_the_update_cannot_be_moved_into_place() {
        let fixture = Fixture::new();
        std::fs::remove_file(&fixture.staged).unwrap();
        let error = replace_and_start(&fixture.staged, &fixture.installed, |_| panic!("must not start")).unwrap_err();
        assert!(error.to_string().contains("move the update"));
        assert_eq!(std::fs::read(&fixture.installed).unwrap(), b"old version");
        assert!(!backup_path(&fixture.installed).exists());
    }

    #[test]
    fn replaces_a_stale_backup() {
        let fixture = Fixture::new();
        std::fs::write(backup_path(&fixture.installed), b"stale").unwrap();
        replace_and_start(&fixture.staged, &fixture.installed, |_| Ok(())).unwrap();
        assert_eq!(std::fs::read(backup_path(&fixture.installed)).unwrap(), b"old version");
    }
}
