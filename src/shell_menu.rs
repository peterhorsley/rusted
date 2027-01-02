use std::io;
use std::path::Path;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteTreeW, RegSetValueExW,
};

const MENU_TEXT: &str = "Edit in RustEd";
pub(crate) const DEFAULT_KEY: &str = r"Software\Classes\*\shell\EditInRustEd";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn check(code: u32) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

fn set_default_value(key: &str, name: &str, value: &str) -> io::Result<()> {
    let key = wide(key);
    let name = wide(name);
    let value = wide(value);
    let mut handle: HKEY = std::ptr::null_mut();
    check(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER, key.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE,
            std::ptr::null(), &mut handle, std::ptr::null_mut(),
        )
    })?;
    let result = check(unsafe {
        RegSetValueExW(handle, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32)
    });
    unsafe { RegCloseKey(handle) };
    result
}

// Adds "Edit in RustEd" to the File Explorer context menu of every file for the current user.
pub(crate) fn register(key: &str, exe: &Path) -> io::Result<()> {
    let exe = exe.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Executable path is not UTF-8"))?;
    set_default_value(key, "", MENU_TEXT)?;
    // The executable embeds the application icon as its first icon resource.
    set_default_value(key, "Icon", &format!("\"{exe}\",0"))?;
    set_default_value(&format!(r"{key}\command"), "", &format!("\"{exe}\" \"%1\""))
}

pub(crate) fn unregister(key: &str) -> io::Result<()> {
    let key = wide(key);
    match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code),
    }
}

#[cfg(test)]
pub(crate) fn test_key() -> String {
    format!(
        r"Software\RustEdTests\{}-{}\EditInRustEd", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    )
}

#[cfg(test)]
pub(crate) fn remove_test_key(key: &str) {
    let parent = key.rsplit_once('\\').map_or(key, |(parent, _)| parent);
    unregister(parent).unwrap();
}

#[cfg(test)]
pub(crate) fn read_value(key: &str, name: &str) -> io::Result<Option<String>> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(key);
    let name = wide(name);
    let mut size = 0u32;
    match unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size)
    } {
        ERROR_FILE_NOT_FOUND => return Ok(None),
        code => check(code)?,
    }
    let mut buffer = vec![0u16; size as usize / 2];
    check(unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    })?;
    let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    Ok(Some(String::from_utf16_lossy(&buffer[..length])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_writes_menu_text_icon_and_command_and_unregister_removes_them() {
        let key = test_key();
        let exe = Path::new(r"C:\Program Files\RustEd\RustEd.exe");
        register(&key, exe).unwrap();
        assert_eq!(read_value(&key, "").unwrap().as_deref(), Some("Edit in RustEd"));
        assert_eq!(read_value(&key, "Icon").unwrap().as_deref(), Some(r#""C:\Program Files\RustEd\RustEd.exe",0"#));
        assert_eq!(
            read_value(&format!(r"{key}\command"), "").unwrap().as_deref(),
            Some(r#""C:\Program Files\RustEd\RustEd.exe" "%1""#),
        );
        // Registering again repoints the entry at the new executable.
        register(&key, Path::new(r"D:\RustEd.exe")).unwrap();
        assert_eq!(read_value(&format!(r"{key}\command"), "").unwrap().as_deref(), Some(r#""D:\RustEd.exe" "%1""#));
        unregister(&key).unwrap();
        assert_eq!(read_value(&key, "").unwrap(), None);
        unregister(&key).unwrap();
        remove_test_key(&key);
    }
}
