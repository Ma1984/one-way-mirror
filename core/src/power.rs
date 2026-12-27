//! Sleep, shutting down and disconnecting a disk.

use std::io;
use std::path::Path;

/// Keeps the computer awake for as long as it lives. The display may still turn off, and nobody
/// can stop a user who closes the lid or chooses to sleep.
pub struct KeepAwake(#[allow(dead_code)] Option<os::Request>);

impl KeepAwake {
    pub fn new() -> Self {
        KeepAwake(os::request())
    }
    /// Did the system accept it?
    pub fn active(&self) -> bool {
        self.0.is_some()
    }
}
impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

/// Asks the system to turn the computer off. Programs with unsaved work can still object.
pub fn shut_down() -> io::Result<()> {
    let mut c = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut c = std::process::Command::new(Path::new(&root).join("System32").join("shutdown.exe"));
        c.args(["/s", "/t", "0"]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("osascript");
        c.args(["-e", "tell application \"System Events\" to shut down"]);
        c
    } else {
        let mut c = std::process::Command::new("systemctl");
        c.arg("poweroff");
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let out = c.output()?;
    if out.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
}

/// Flushes the disk with this folder and lets the user unplug it. Refused while somebody uses it.
pub fn eject(path: &Path) -> io::Result<()> {
    os::eject(path)
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Ioctl::*;
    use windows_sys::Win32::System::Power::*;
    use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }

    /// Unlike the state of a thread, a request belongs to the whole program and shows its reason in `powercfg /requests`.
    pub struct Request(HANDLE);
    unsafe impl Send for Request {}
    impl Drop for Request {
        fn drop(&mut self) {
            // Closing the handle takes the requests back.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn request() -> Option<Request> {
        let mut text = wide("Synchronizing folders");
        let mut why: REASON_CONTEXT = unsafe { std::mem::zeroed() };
        why.Version = POWER_REQUEST_CONTEXT_VERSION;
        why.Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING;
        why.Reason.SimpleReasonString = text.as_mut_ptr();
        let h = unsafe { PowerCreateRequest(&why) };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return None;
        }
        let r = Request(h);
        // The second one also keeps the program running on laptops with modern standby.
        let ok = unsafe { PowerSetRequest(h, PowerRequestSystemRequired) };
        unsafe { PowerSetRequest(h, PowerRequestExecutionRequired) };
        (ok != 0).then_some(r)
    }

    fn open(path: &[u16], access: u32) -> io::Result<Handle> {
        let h = unsafe { CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
        if h == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Handle(h)) }
    }

    fn control(h: &Handle, code: u32) -> io::Result<()> {
        let mut got = 0;
        if unsafe { DeviceIoControl(h.0, code, null(), 0, null_mut(), 0, &mut got, null_mut()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn device_number(h: &Handle) -> io::Result<(u32, u32)> {
        let mut n: STORAGE_DEVICE_NUMBER = unsafe { std::mem::zeroed() };
        let mut got = 0;
        let ok = unsafe { DeviceIoControl(h.0, IOCTL_STORAGE_GET_DEVICE_NUMBER, null(), 0, &mut n as *mut _ as _, size_of_val(&n) as u32, &mut got, null_mut()) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok((n.DeviceType as u32, n.DeviceNumber)) }
    }

    /// `\\.\E:` and the root `E:\` of the volume with the path.
    fn volume_of(path: &Path) -> io::Result<(Vec<u16>, Vec<u16>)> {
        let s = path.to_string_lossy();
        let plain = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
        let mut root = [0u16; 512];
        if unsafe { GetVolumePathNameW(wide(&plain).as_ptr(), root.as_mut_ptr(), 512) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut name = [0u16; 64];
        if unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), 64) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let name = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(64)]);
        Ok((wide(name.trim_end_matches('\\')), root.to_vec()))
    }

    /// The device of the physical disk with a volume.
    pub(super) fn disk_device(path: &Path) -> io::Result<u32> {
        let wanted = device_number(&open(&volume_of(path)?.0, 0)?)?;
        let set = unsafe { SetupDiGetClassDevsW(&GUID_DEVINTERFACE_DISK, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) };
        if set == INVALID_HANDLE_VALUE as isize {
            return Err(io::Error::last_os_error());
        }
        let mut found = Err(io::Error::from(io::ErrorKind::NotFound));
        for i in 0.. {
            let mut face: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
            face.cbSize = size_of_val(&face) as u32;
            if unsafe { SetupDiEnumDeviceInterfaces(set, null(), &GUID_DEVINTERFACE_DISK, i, &mut face) } == 0 {
                break;
            }
            // The path has a variable length; u64 for alignment.
            let mut raw = [0u64; 256];
            let detail = raw.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
            let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
            info.cbSize = size_of_val(&info) as u32;
            if unsafe { SetupDiGetDeviceInterfaceDetailW(set, &face, detail, size_of_val(&raw) as u32, null_mut(), &mut info) } == 0 {
                continue;
            }
            // SAFETY: the system has put a text ending with zero into the buffer.
            let name: Vec<u16> = unsafe {
                let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                (0..).map(|i| *p.add(i)).take_while(|c| *c != 0).chain([0]).collect()
            };
            if open(&name, 0).and_then(|h| device_number(&h)).is_ok_and(|n| n == wanted) {
                found = Ok(info.DevInst);
                break;
            }
        }
        unsafe { SetupDiDestroyDeviceInfoList(set) };
        found
    }

    pub fn eject(path: &Path) -> io::Result<()> {
        const REMOVABLE: u32 = 2;
        let (volume, root) = volume_of(path)?;
        let mut last = io::Error::from(io::ErrorKind::ResourceBusy);
        // Antivirus programs and Explorer often let go of a disk after a moment.
        for attempt in 0..6 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(700));
            }
            // A card reader has to stay, only its card goes; a disk goes as a whole.
            let r = if unsafe { GetDriveTypeW(root.as_ptr()) } == REMOVABLE {
                open(&volume, GENERIC_READ | GENERIC_WRITE).and_then(|h| {
                    control(&h, FSCTL_LOCK_VOLUME)?;
                    control(&h, FSCTL_DISMOUNT_VOLUME)?;
                    control(&h, IOCTL_STORAGE_EJECT_MEDIA)
                })
            } else {
                let disk = disk_device(path)?;
                let (mut parent, mut veto, mut name) = (0u32, 0i32, [0u16; 260]);
                if unsafe { CM_Get_Parent(&mut parent, disk, 0) } != CR_SUCCESS {
                    return Err(io::ErrorKind::NotFound.into());
                }
                let r = unsafe { CM_Request_Device_EjectW(parent, &mut veto, name.as_mut_ptr(), 260, 0) };
                if r == CR_SUCCESS && veto == 0 { Ok(()) } else { Err(io::ErrorKind::ResourceBusy.into()) }
            };
            match r {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

/// A helper program holds the request; it ends with its input, even when this program crashes.
#[cfg(unix)]
mod os {
    use super::*;
    use std::process::{Child, Command, Stdio};

    pub struct Request(Child);
    impl Drop for Request {
        fn drop(&mut self) {
            drop(self.0.stdin.take());
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(target_os = "macos")]
    pub fn request() -> Option<Request> {
        let pid = std::process::id().to_string();
        Command::new("caffeinate").args(["-i", "-s", "-w", &pid]).stdin(Stdio::piped()).spawn().ok().map(Request)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn request() -> Option<Request> {
        use std::io::{BufRead, BufReader};
        let child = Command::new("systemd-inhibit")
            .args(["--what=idle:sleep", "--mode=block", "--who=One Way Mirror", "--why=Synchronizing folders", "sh", "-c", "echo ok; exec cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut r = Request(child.ok()?);
        let out = r.0.stdout.take()?;
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(out).read_line(&mut line);
            let _ = tell.send(line.trim() == "ok");
        });
        // The system may refuse, or have no such service at all.
        told.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false).then_some(r)
    }

    pub fn eject(path: &Path) -> io::Result<()> {
        let device = crate::volume::device(path).ok_or(io::ErrorKind::NotFound)?;
        for step in ["unmount", "power-off"] {
            let out = Command::new("udisksctl").args([step, "--no-user-interaction", "--block-device"]).arg(&device).output()?;
            if !out.status.success() {
                return Err(io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks the system itself whether the request is there. Needs administrator rights on Windows, which CI has.
    #[test]
    fn the_computer_stays_awake() {
        let listed = || -> Option<bool> {
            let (program, args, text) = if cfg!(windows) {
                ("powercfg", vec!["/requests"], "Synchronizing folders")
            } else if cfg!(target_os = "macos") {
                ("pmset", vec!["-g", "assertions"], "caffeinate")
            } else {
                ("systemd-inhibit", vec!["--list"], "Synchronizing folders")
            };
            let out = std::process::Command::new(program).args(args).output().ok().filter(|o| o.status.success())?;
            Some(String::from_utf8_lossy(&out.stdout).contains(text))
        };
        let soon = |f: &dyn Fn() -> bool| (0..100).any(|_| f() || { std::thread::sleep(std::time::Duration::from_millis(100)); false });
        let awake = KeepAwake::new();
        println!("active: {}, listed: {:?}", awake.active(), listed());
        if cfg!(windows) || cfg!(target_os = "macos") {
            assert!(awake.active());
        }
        if awake.active() {
            // The helper may need a moment to register.
            assert!(soon(&|| listed() != Some(false)));
        }
        drop(awake);
        if cfg!(windows) {
            // Other tests running at the same time hold requests of their own.
            assert!(soon(&|| listed() != Some(true)));
        }
    }

    #[cfg(windows)]
    #[test]
    fn finds_the_device_of_a_disk() {
        // Only looks it up; ejecting a real disk cannot be tested here.
        println!("{:?}", os::disk_device(Path::new("C:\\")).unwrap());
    }
}
