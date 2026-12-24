use crate::control::{Cancelled, Control};
use crate::filter::Filter;
use crate::{Issue, Problem};
use filetime::FileTime;
use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// Symbolic link or junction. Never followed.
    Link,
    Other,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub rel: PathBuf,
    pub kind: Kind,
    pub size: u64,
    /// Modification time in milliseconds.
    pub mtime: i64,
}

pub fn kind_of(m: &Metadata) -> Kind {
    let t = m.file_type();
    if t.is_symlink() {
        Kind::Link
    } else if t.is_dir() {
        Kind::Dir
    } else if t.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}

pub fn mtime_ms(m: &Metadata) -> i64 {
    let t = FileTime::from_last_modification_time(m);
    t.unix_seconds() * 1000 + t.nanoseconds() as i64 / 1_000_000
}

#[derive(Default)]
pub struct Scan {
    /// A parent always comes before its content.
    pub entries: Vec<Entry>,
    /// Places that could not be read: we do not know what is in them.
    pub unreadable: Vec<PathBuf>,
    /// Folders that contain excluded items, at any depth.
    pub holds_ignored: HashSet<PathBuf>,
    pub issues: Vec<Issue>,
}

pub enum ScanError {
    Cancelled,
    Root(std::io::Error),
}
impl From<Cancelled> for ScanError {
    fn from(_: Cancelled) -> Self {
        ScanError::Cancelled
    }
}

pub fn scan(root: &Path, filter: &Filter, ctl: &Control) -> Result<Scan, ScanError> {
    let mut out = Scan::default();
    let mut stack = vec![PathBuf::new()];
    while let Some(dir) = stack.pop() {
        ctl.checkpoint()?;
        ctl.current(&dir);
        let list = match fs::read_dir(root.join(&dir)) {
            Ok(l) => l,
            Err(e) if dir.as_os_str().is_empty() => return Err(ScanError::Root(e)),
            Err(e) => {
                out.issues.push(Issue::io(&dir, Problem::Unreadable, &e));
                out.unreadable.push(dir);
                continue;
            }
        };
        for item in list {
            let item = match item {
                Ok(i) => i,
                Err(e) => {
                    out.issues.push(Issue::io(&dir, Problem::Unreadable, &e));
                    out.unreadable.push(dir.clone());
                    break;
                }
            };
            let rel = dir.join(item.file_name());
            let meta = match item.metadata() {
                Ok(m) => m,
                Err(e) => {
                    out.issues.push(Issue::io(&rel, Problem::Unreadable, &e));
                    out.unreadable.push(rel);
                    continue;
                }
            };
            let kind = kind_of(&meta);
            if filter.ignores(&rel, kind == Kind::Dir) {
                for a in rel.ancestors().skip(1) {
                    if !out.holds_ignored.insert(a.to_path_buf()) {
                        break;
                    }
                }
                continue;
            }
            if kind == Kind::Dir {
                stack.push(rel.clone());
            } else {
                ctl.file_done();
            }
            let size = if kind == Kind::File { meta.len() } else { 0 };
            out.entries.push(Entry { rel, kind, size, mtime: mtime_ms(&meta) });
        }
    }
    // Otherwise a disconnected disk would look like an empty folder.
    fs::read_dir(root).map_err(ScanError::Root)?;
    Ok(out)
}
