//! What we know about the disk behind a path: identity, type, free space.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Media {
    Ssd,
    Hdd,
    /// USB stick or memory card.
    Flash,
    Network,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// Permanent volume identifier; `None` when it cannot be determined (network).
    pub id: Option<String>,
    pub label: String,
    pub fs: String,
    pub media: Media,
    pub free: u64,
    pub total: u64,
    /// Root of the volume.
    pub root: PathBuf,
    /// Can be disconnected, like a USB disk.
    pub external: bool,
}

impl Volume {
    /// Largest file the file system can hold.
    pub fn max_file(&self) -> Option<u64> {
        matches!(self.fs.to_lowercase().as_str(), "fat32" | "vfat" | "fat" | "msdos").then_some(u32::MAX as u64)
    }

    /// How precisely the file system stores times, in milliseconds.
    /// Anything not known to be precise is treated like FAT with its two-second steps.
    pub fn time_step_ms(&self) -> i64 {
        const PRECISE: &[&str] = &["ntfs", "ntfs3", "refs", "ext4", "xfs", "btrfs", "f2fs", "tmpfs", "overlay"];
        match self.fs.to_lowercase().as_str() {
            _ if self.media == Media::Network => 2000,
            fs if PRECISE.contains(&fs) => 1,
            "exfat" => 20,
            _ => 2000,
        }
    }

    /// Are "Photo.jpg" and "photo.jpg" the same file on this disk?
    pub fn ignores_case(&self) -> bool {
        cfg!(any(windows, target_os = "macos"))
            || matches!(self.fs.as_str(), "vfat" | "msdos" | "exfat" | "cifs" | "smb3" | "smbfs")
    }
}

/// The disk a profile belongs to, regardless of drive letter or mount point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub id: String,
    pub label: String,
    /// Path from the root of the volume.
    pub rel: PathBuf,
}

impl Binding {
    pub fn of(path: &Path) -> Option<Binding> {
        let full = full_path(path).ok()?;
        let v = volume(&full)?;
        let rel = full.strip_prefix(full_path(&v.root).ok()?).ok()?.to_path_buf();
        Some(Binding { id: v.id?, label: v.label, rel })
    }
}

#[derive(Debug, PartialEq)]
pub enum Resolved {
    Here(PathBuf),
    /// The disk is now mounted elsewhere.
    Moved(PathBuf),
    /// The path leads to a different disk than the profile expects.
    WrongDisk,
    NotConnected,
}

/// Finds the profile's folder on the right disk.
pub fn resolve(path: &Path, binding: Option<&Binding>) -> Resolved {
    let Some(b) = binding else { return Resolved::Here(path.to_path_buf()) };
    let here = volume(path);
    if here.as_ref().and_then(|v| v.id.as_ref()) == Some(&b.id) {
        return Resolved::Here(path.to_path_buf());
    }
    if let Some(root) = mounted().into_iter().find(|r| volume(r).and_then(|v| v.id).as_ref() == Some(&b.id)) {
        return Resolved::Moved(if b.rel.as_os_str().is_empty() { root } else { root.join(&b.rel) });
    }
    if path.exists() { Resolved::WrongDisk } else { Resolved::NotConnected }
}

/// Without the `\\\\?\\` prefix that Windows uses for long paths.
pub fn shown(p: &Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(r) => format!(r"\\{r}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}

/// Full path, even for a folder that does not exist yet (its parent must).
pub fn full_path(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A dangling link would otherwise pass for a folder that does not exist.
            if path.symlink_metadata().is_ok() {
                return Err(e);
            }
            match (path.parent(), path.file_name()) {
                (Some(p), Some(n)) if !p.as_os_str().is_empty() => Ok(std::fs::canonicalize(p)?.join(n)),
                _ => Err(e),
            }
        }
        r => r,
    }
}

/// How many (small, large) files to copy at once.
pub fn workers(a: Media, b: Media) -> (usize, usize) {
    use Media::*;
    let any = |m| a == m || b == m;
    if any(Hdd) || any(Flash) || any(Unknown) {
        (1, 1)
    } else if any(Network) {
        (3, 1)
    } else {
        (6, 2)
    }
}

pub use os::{mounted, volume};
#[cfg(target_os = "linux")]
pub use os::device;
#[cfg(all(unix, not(target_os = "linux")))]
pub fn device(_: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Ioctl::*;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const REMOVABLE: u32 = 2;
    const REMOTE: u32 = 4;
    const BUS_1394: i32 = 4;
    const BUS_USB: i32 = 7;
    const BUS_SD: i32 = 12;
    const BUS_MMC: i32 = 13;
    const BUS_NVME: i32 = 17;

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain([0]).collect()
    }
    fn text(w: &[u16]) -> String {
        String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
    }

    pub fn volume(path: &Path) -> Option<Volume> {
        // \\?\C:\… → C:\…, \\?\UNC\server\… → \\server\…
        let s = path.to_string_lossy();
        let plain = if let Some(r) = s.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{r}")
        } else {
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        };
        let mut root = [0u16; 512];
        if unsafe { GetVolumePathNameW(wide(Path::new(&plain)).as_ptr(), root.as_mut_ptr(), 512) } == 0 {
            return None;
        }
        let (mut label, mut fs, mut serial) = ([0u16; 261], [0u16; 261], 0u32);
        let ok = unsafe {
            GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), 261, &mut serial, null_mut(), null_mut(), fs.as_mut_ptr(), 261)
        };
        if ok == 0 {
            return None;
        }
        let (mut free, mut total) = (0u64, 0u64);
        unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) };
        let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
        let remote = kind == REMOTE;
        let (media, usb) = if remote { (Media::Network, false) } else { media(&root, kind) };
        Some(Volume {
            id: (!remote && serial != 0).then(|| format!("{serial:08X}")),
            label: text(&label),
            fs: text(&fs),
            media,
            external: kind == REMOVABLE || usb,
            free,
            total,
            root: PathBuf::from(text(&root)),
        })
    }

    fn media(root: &[u16], kind: u32) -> (Media, bool) {
        let mut name = [0u16; 64];
        if unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), 64) } == 0 {
            return (Media::Unknown, false);
        }
        // The device is opened without the trailing slash; no administrator rights needed.
        let dev = wide(Path::new(text(&name).trim_end_matches('\\')));
        let h = unsafe { CreateFileW(dev.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            return (Media::Unknown, false);
        }
        let query = |property: i32, out: *mut core::ffi::c_void, len: usize| -> bool {
            let q = STORAGE_PROPERTY_QUERY { PropertyId: property, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
            let mut got = 0u32;
            let ok = unsafe {
                DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as _, size_of::<STORAGE_PROPERTY_QUERY>() as u32, out, len as u32, &mut got, null_mut())
            };
            ok != 0 && got > 0
        };
        // The descriptor has a variable length, hence the reserve; u64 for alignment.
        let mut raw = [0u64; 128];
        let bus = query(StorageDeviceProperty, raw.as_mut_ptr() as _, size_of_val(&raw))
            .then(|| unsafe { (*(raw.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR)).BusType });
        let mut seek: DEVICE_SEEK_PENALTY_DESCRIPTOR = unsafe { std::mem::zeroed() };
        let seek = query(StorageDeviceSeekPenaltyProperty, &mut seek as *mut _ as _, size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>())
            .then_some(seek.IncursSeekPenalty);
        unsafe { CloseHandle(h) };
        if kind == REMOVABLE || matches!(bus, Some(BUS_SD) | Some(BUS_MMC)) {
            return (Media::Flash, false);
        }
        let media = match (seek, bus) {
            (_, Some(BUS_NVME)) => Media::Ssd,
            (Some(false), _) => Media::Ssd,
            (Some(true), _) => Media::Hdd,
            _ => Media::Unknown,
        };
        (media, matches!(bus, Some(BUS_USB) | Some(BUS_1394)))
    }

    pub fn mounted() -> Vec<PathBuf> {
        let bits = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| bits & (1 << i) != 0)
            .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
            // A disconnected network drive would stall the search.
            .filter(|p| unsafe { GetDriveTypeW(wide(p).as_ptr()) } != REMOTE)
            .collect()
    }
}

#[cfg(unix)]
fn space(path: &Path) -> (u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return (0, 0) };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return (0, 0);
    }
    #[allow(clippy::unnecessary_cast)]
    (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64)
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::fs;

    struct Mount {
        root: PathBuf,
        fs: String,
        dev: String,
    }

    fn unescape(s: &str) -> String {
        s.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\")
    }

    fn mounts() -> Vec<Mount> {
        fs::read_to_string("/proc/self/mountinfo")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (a, b) = l.split_once(" - ")?;
                let root = unescape(a.split(' ').nth(4)?);
                let mut b = b.split(' ');
                Some(Mount { root: root.into(), fs: b.next()?.into(), dev: unescape(b.next()?) })
            })
            .collect()
    }

    pub fn volume(path: &Path) -> Option<Volume> {
        let full = path.ancestors().find_map(|p| fs::canonicalize(p).ok())?;
        let m = mounts().into_iter().filter(|m| full.starts_with(&m.root)).max_by_key(|m| m.root.as_os_str().len())?;
        let (free, total) = space(&full);
        let by = |dir: &str| -> Option<String> {
            let dev = fs::canonicalize(&m.dev).ok().filter(|d| d.starts_with("/dev"))?;
            fs::read_dir(dir).ok()?.flatten().find_map(|e| {
                (fs::canonicalize(e.path()).ok()? == dev).then(|| e.file_name().to_string_lossy().replace("\\x20", " "))
            })
        };
        Some(Volume {
            id: by("/dev/disk/by-uuid"),
            label: by("/dev/disk/by-label").unwrap_or_default(),
            media: media(&m),
            external: disk_of(&m.dev).is_some_and(|d| fs::read_to_string(d.join("removable")).is_ok_and(|s| s.trim() == "1") || d.components().any(|c| c.as_os_str().to_string_lossy().starts_with("usb"))),
            fs: m.fs,
            free,
            total,
            root: m.root,
        })
    }

    /// The whole disk in /sys.
    fn disk_of(dev: &str) -> Option<PathBuf> {
        let dev = fs::canonicalize(dev).ok()?;
        let sys = fs::canonicalize(Path::new("/sys/class/block").join(dev.file_name()?)).ok()?;
        // A partition has no "queue" of its own, it belongs to the whole disk.
        if sys.join("queue").exists() { Some(sys) } else { Some(sys.parent()?.to_path_buf()) }
    }

    /// The device with the volume of a path, such as /dev/sdb1.
    pub fn device(path: &Path) -> Option<PathBuf> {
        let root = volume(path)?.root;
        mounts().into_iter().rfind(|m| m.root == root && m.dev.starts_with("/dev/")).map(|m| m.dev.into())
    }

    fn media(m: &Mount) -> Media {
        if matches!(m.fs.as_str(), "nfs" | "nfs4" | "cifs" | "smb3" | "9p" | "fuse.sshfs" | "davfs" | "ceph") {
            return Media::Network;
        }
        let get = || -> Option<Media> {
            let disk = disk_of(&m.dev)?;
            let read = |f: &str| fs::read_to_string(disk.join(f)).ok().map(|s| s.trim().to_string());
            let name = disk.file_name()?.to_string_lossy().into_owned();
            if read("removable").as_deref() == Some("1") || name.starts_with("mmcblk") {
                return Some(Media::Flash);
            }
            Some(if read("queue/rotational")? == "0" { Media::Ssd } else { Media::Hdd })
        };
        get().unwrap_or_default()
    }

    pub fn mounted() -> Vec<PathBuf> {
        mounts().into_iter().filter(|m| m.dev.starts_with("/dev/")).map(|m| m.root).collect()
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
mod os {
    use super::*;

    // No disk detection on macOS yet: files are copied one at a time.
    pub fn volume(path: &Path) -> Option<Volume> {
        let full = path.ancestors().find_map(|p| std::fs::canonicalize(p).ok())?;
        let (free, total) = space(&full);
        Some(Volume { free, total, root: "/".into(), ..Default::default() })
    }
    pub fn mounted() -> Vec<PathBuf> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_rules() {
        assert_eq!(workers(Media::Ssd, Media::Ssd), (6, 2));
        assert_eq!(workers(Media::Ssd, Media::Hdd), (1, 1));
        assert_eq!(workers(Media::Network, Media::Ssd), (3, 1));
        assert_eq!(workers(Media::Network, Media::Hdd), (1, 1));
        assert_eq!(workers(Media::Ssd, Media::Unknown), (1, 1));
    }

    #[test]
    fn reads_current_volume() {
        let d = tempfile::tempdir().unwrap();
        let v = volume(d.path()).unwrap();
        println!("{v:?}");
        assert!(v.total > 0 && v.free > 0);
        // Also for a folder that does not exist yet.
        assert!(volume(&d.path().join("missing")).is_some());
    }

    #[test]
    fn foreign_disk_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let b = Binding { id: "nowhere".into(), label: "X".into(), rel: "z".into() };
        assert_eq!(resolve(d.path(), Some(&b)), Resolved::WrongDisk);
        assert_eq!(resolve(&d.path().join("a/b"), Some(&b)), Resolved::NotConnected);
        assert_eq!(resolve(d.path(), None), Resolved::Here(d.path().into()));
    }
}
