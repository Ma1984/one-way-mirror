//! File reading and writing, arranged so that verification reads the disk and not the cache.

use crate::control::Control;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::Path;

pub const BUF: usize = 1 << 20;
const ALIGN: usize = 4096;

pub enum IoFail {
    Cancelled,
    Io(io::Error),
}
impl From<io::Error> for IoFail {
    fn from(e: io::Error) -> Self {
        IoFail::Io(e)
    }
}
impl From<crate::control::Cancelled> for IoFail {
    fn from(_: crate::control::Cancelled) -> Self {
        IoFail::Cancelled
    }
}

/// Sector-aligned buffer, required for uncached reads on Windows.
pub struct Buffer {
    data: Vec<u8>,
    start: usize,
}
impl Default for Buffer {
    fn default() -> Self {
        let data = vec![0u8; BUF + ALIGN];
        let start = data.as_ptr().align_offset(ALIGN);
        Buffer { data, start }
    }
}
impl Buffer {
    fn slice(&mut self) -> &mut [u8] {
        &mut self.data[self.start..self.start + BUF]
    }
}

fn read_some(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        match f.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            r => return r,
        }
    }
}

/// Opens a source file for copying. On Windows nobody may write to it meanwhile, and a file
/// that somebody is already writing to is refused as being in use.
pub fn open_source(path: &Path) -> io::Result<File> {
    let mut o = File::options();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        o.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    o.open(path)
}

/// Copies the content and returns its checksum and length.
pub fn copy_hashed(src: &mut File, dst: &mut File, buf: &mut Buffer, ctl: &Control) -> Result<(blake3::Hash, u64), IoFail> {
    let mut hash = blake3::Hasher::new();
    let mut total = 0;
    loop {
        ctl.checkpoint()?;
        let n = read_some(src, buf.slice())?;
        if n == 0 {
            return Ok((hash.finalize(), total));
        }
        hash.update(&buf.slice()[..n]);
        dst.write_all(&buf.slice()[..n])?;
        total += n as u64;
        ctl.add_bytes(n as u64);
    }
}

/// Checksum of a file read directly from the disk.
pub fn hash_file(path: &Path, buf: &mut Buffer, ctl: &Control, count: bool) -> Result<blake3::Hash, IoFail> {
    let mut f = open_uncached(path)?;
    let mut hash = blake3::Hasher::new();
    loop {
        ctl.checkpoint()?;
        let n = read_some(&mut f, buf.slice())?;
        if n == 0 {
            return Ok(hash.finalize());
        }
        hash.update(&buf.slice()[..n]);
        if count {
            ctl.add_bytes(n as u64);
        }
    }
}

#[cfg(windows)]
fn open_uncached(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_FLAG_SEQUENTIAL_SCAN};
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_SEQUENTIAL_SCAN)
        .open(path)
        .or_else(|_| File::open(path))
}

#[cfg(unix)]
fn open_uncached(path: &Path) -> io::Result<File> {
    use std::os::fd::AsRawFd;
    let f = File::open(path)?;
    // Only a hint; if the system declines it, the read is a normal one.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe {
        libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
    }
    #[cfg(target_os = "macos")]
    unsafe {
        libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1);
    }
    Ok(f)
}

/// Gets the data onto the disk before the file receives its final name.
pub fn flush_data(f: &File) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[repr(C)]
        struct IoStatus {
            status: usize,
            info: usize,
        }
        #[link(name = "ntdll")]
        extern "system" {
            fn NtFlushBuffersFileEx(h: *mut core::ffi::c_void, flags: u32, p: *const core::ffi::c_void, len: u32, s: *mut IoStatus) -> i32;
        }
        const FILE_DATA_ONLY: u32 = 1;
        let mut s = IoStatus { status: 0, info: 0 };
        // The faster variant is NTFS only, other file systems use the regular flush.
        if unsafe { NtFlushBuffersFileEx(f.as_raw_handle() as _, FILE_DATA_ONLY, std::ptr::null(), 0, &mut s) } == 0 {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let flags = libc::SYNC_FILE_RANGE_WAIT_BEFORE | libc::SYNC_FILE_RANGE_WRITE | libc::SYNC_FILE_RANGE_WAIT_AFTER;
        if unsafe { libc::sync_file_range(f.as_raw_fd(), 0, 0, flags) } == 0 {
            return Ok(());
        }
    }
    f.sync_data()
}

/// Writes out whatever the system still holds in memory at the end of a run.
pub fn flush_volume(_root: &Path) {
    #[cfg(target_os = "linux")]
    if let Ok(f) = File::open(_root) {
        use std::os::fd::AsRawFd;
        unsafe { libc::syncfs(f.as_raw_fd()) };
    }
}

/// Copies attributes (Windows) or permissions (Linux, macOS).
pub fn copy_attributes(src: &Metadata, dst: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // read-only, hidden, system, archive
        const KEEP: u32 = 0x1 | 0x2 | 0x4 | 0x20;
        set_attributes(dst, src.file_attributes() & KEEP)
    }
    #[cfg(unix)]
    fs::set_permissions(dst, src.permissions())
}

#[cfg(windows)]
fn set_attributes(path: &Path, attrs: u32) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL};
    let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let attrs = if attrs == 0 { FILE_ATTRIBUTE_NORMAL } else { attrs };
    if unsafe { SetFileAttributesW(w.as_ptr(), attrs) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Windows refuses to delete or replace a read-only file.
pub fn make_writable(_path: &Path) {
    #[cfg(windows)]
    let _ = set_attributes(_path, 0);
}

/// Keeps the computer awake for as long as it lives.
pub struct KeepAwake;
impl KeepAwake {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::*;
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        KeepAwake
    }
}
impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::*;
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}
