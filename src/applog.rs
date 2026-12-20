use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

const FILE_NAME: &str = "app.log";
const MAX_BYTES: u64 = 1024 * 1024;

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

macro_rules! app_log {
    ($($arg:tt)*) => { $crate::applog::write(format_args!($($arg)*)) };
}

fn path() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let directory = executable.parent().ok_or_else(|| io::Error::other("Cannot determine the executable directory"))?;
    Ok(directory.join(FILE_NAME))
}

// A log over MAX_BYTES is moved to `app.log.old`, replacing any earlier one.
fn open_at(path: &Path) -> io::Result<File> {
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_BYTES) {
        let mut old = path.as_os_str().to_owned();
        old.push(".old");
        let _ = std::fs::rename(path, old);
    }
    OpenOptions::new().append(true).create(true).open(path)
}

fn format_line(args: fmt::Arguments) -> String {
    format!("{} [{}] {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), std::process::id(), args)
}

// Appends one line to `app.log` beside the executable. If the log cannot be opened or written
// (for example in a read-only install directory) the line goes to stderr instead.
pub(crate) fn write(args: fmt::Arguments) {
    if cfg!(test) {
        return;
    }
    let log = LOG.get_or_init(|| {
        Mutex::new(path().and_then(|path| open_at(&path)).map_err(|error| eprintln!("Cannot open {FILE_NAME}: {error}")).ok())
    });
    let mut file = log.lock().unwrap_or_else(PoisonError::into_inner);
    let line = format_line(args);
    // A single write per line keeps lines from concurrent RustEd processes intact.
    if file.as_mut().is_none_or(|file| file.write_all(line.as_bytes()).is_err()) {
        eprint!("{line}");
    }
}

pub(crate) fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        app_log!("Panic: {info}");
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_a_millisecond_timestamp_and_process_id() {
        let line = format_line(format_args!("hello {}", 1));
        let (timestamp, rest) = line.split_at(23);
        let digits = |range: std::ops::Range<usize>| timestamp[range].bytes().all(|byte| byte.is_ascii_digit());
        assert!(digits(0..4) && digits(5..7) && digits(8..10) && digits(11..13) && digits(14..16) && digits(17..19) && digits(20..23));
        assert_eq!((&timestamp[4..5], &timestamp[7..8], &timestamp[10..11], &timestamp[13..14], &timestamp[16..17], &timestamp[19..20]),
            ("-", "-", " ", ":", ":", "."));
        assert_eq!(rest, format!(" [{}] hello 1\n", std::process::id()));
    }

    #[test]
    fn appends_and_rotates_an_oversized_log() {
        let directory = std::env::temp_dir().join(format!("rusted-log-test-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join(FILE_NAME);
        writeln!(open_at(&path).unwrap(), "first").unwrap();
        writeln!(open_at(&path).unwrap(), "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\nsecond\n");
        std::fs::write(&path, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        writeln!(open_at(&path).unwrap(), "fresh").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh\n");
        assert_eq!(std::fs::metadata(directory.join("app.log.old")).unwrap().len(), MAX_BYTES + 1);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
