//! A message from the system that a job is over.

use std::io;

#[cfg(windows)]
pub fn show(title: &str, text: &str) -> io::Result<()> {
    use tauri_winrt_notification::Toast;
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

    const ID: &str = "io.github.ma1984.onewaymirror";
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // Windows shows messages only from programs it knows, and this one has no installer.
    let (key, name, value) = (wide(&format!("Software\\Classes\\AppUserModelId\\{ID}")), wide("DisplayName"), wide("One Way Mirror"));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr() as _, value.len() as u32 * 2) };
    if r != 0 {
        return Err(io::Error::from_raw_os_error(r as i32));
    }
    Toast::new(ID).title(title).text1(text).show().map_err(io::Error::other)
}

#[cfg(target_os = "macos")]
pub fn show(title: &str, text: &str) -> io::Result<()> {
    // The texts are arguments, so nothing in them can be taken for a script.
    let script = "on run a\ndisplay notification (item 2 of a) with title (item 1 of a)\nend run";
    std::process::Command::new("osascript").args(["-e", script, title, text]).status().map(|_| ())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn show(title: &str, text: &str) -> io::Result<()> {
    std::process::Command::new("notify-send").args(["--app-name=One Way Mirror", "--", title, text]).status().map(|_| ())
}
