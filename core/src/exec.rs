//! Carries out the plan. The only place that changes the target; the source is never written to.

use crate::control::{Control, Phase};
use crate::filter::{Filter, TEMP_PREFIX, TEMP_SUFFIX};
use crate::io::{copy_attributes, copy_hashed, flush_data, flush_volume, hash_file, make_writable, Buffer, IoFail, KeepAwake};
use crate::plan::{compare, Action, Item, Plan, Why};
use crate::profile::{Compare, Profile, Verify};
use crate::scan::{kind_of, mtime_ms, Kind};
use crate::volume::{volume, Binding};
use crate::{Error, Issue, Problem, Side};
use filetime::FileTime;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

/// Files from this size up are copied with less parallelism.
const LARGE: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Consent to delete a large part of the target.
    pub allow_mass_delete: bool,
    /// Delete extra files before copying (when space is short).
    pub delete_first: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub copied: u64,
    pub overwritten: u64,
    pub deleted: u64,
    pub bytes: u64,
    pub verified: u64,
    pub issues: Vec<Issue>,
    /// Total number of issues; the UI may receive a shortened list.
    pub issue_count: usize,
    pub cancelled: bool,
    /// Why the run ended early.
    pub stopped: Option<Error>,
    /// Differences found by the final check; `None` if it did not take place.
    pub remaining: Option<u64>,
    pub seconds: u64,
}

struct Run<'a> {
    plan: &'a Plan,
    verify: bool,
    ctl: &'a Control,
    issues: Mutex<Vec<Issue>>,
    counter: AtomicU64,
    copied: AtomicU64,
    overwritten: AtomicU64,
    deleted: AtomicU64,
    bytes: AtomicU64,
    verified: AtomicU64,
}

pub fn run(plan: &Plan, p: &Profile, opt: Options, ctl: &Control) -> Result<Summary, Error> {
    if plan.mass_delete && !opt.allow_mass_delete {
        return Err(Error::MassDeleteNotConfirmed);
    }
    // The user may have swapped the disk since the comparison.
    if Binding::of(&plan.source) != plan.source_disk || Binding::of(&plan.target) != plan.target_disk {
        return Err(Error::DiskChanged);
    }
    let need = if opt.delete_first { plan.space_needed_delete_first } else { plan.space_needed };
    if let Some(v) = volume(&plan.target).filter(|v| v.total > 0 && need > v.free) {
        return Err(Error::NotEnoughSpace { missing: need - v.free });
    }

    let started = Instant::now();
    let _awake = KeepAwake::new();
    let r = Run {
        plan,
        verify: p.verify != Verify::None,
        ctl,
        issues: Mutex::new(plan.issues.clone()),
        counter: AtomicU64::new(0),
        copied: Default::default(),
        overwritten: Default::default(),
        deleted: Default::default(),
        bytes: Default::default(),
        verified: Default::default(),
    };
    let result = r.all(p, opt);
    flush_volume(&plan.target);

    let mut s = Summary {
        copied: r.copied.load(Relaxed),
        overwritten: r.overwritten.load(Relaxed),
        deleted: r.deleted.load(Relaxed),
        bytes: r.bytes.load(Relaxed),
        verified: r.verified.load(Relaxed),
        ..Default::default()
    };
    match result {
        Ok(n) => s.remaining = Some(n),
        Err(Error::Cancelled) => s.cancelled = true,
        Err(e) => s.stopped = Some(e),
    }
    s.issues = r.issues.into_inner().unwrap();
    s.issue_count = s.issues.len();
    s.seconds = started.elapsed().as_secs();
    Ok(s)
}

impl Run<'_> {
    fn issue(&self, issue: Issue) {
        self.issues.lock().unwrap().push(issue);
    }

    fn all(&self, p: &Profile, opt: Options) -> Result<u64, Error> {
        let (ctl, plan) = (self.ctl, self.plan);
        let of = |f: &dyn Fn(&Item) -> bool| plan.items.iter().filter(|i| f(i)).collect::<Vec<_>>();
        let is_delete = |i: &Item| matches!(i.action, Action::Delete | Action::DeleteDir);

        ctl.begin(Phase::Prepare, 0, 0);
        if !plan.target.exists() {
            fs::create_dir(&plan.target).map_err(|e| Error::CannotCreateTarget { reason: (&e).into() })?;
        }
        for i in of(&|i| i.action == Action::Rename) {
            ctl.checkpoint()?;
            let from = plan.target.join(i.from.as_ref().unwrap_or(&i.rel));
            if let Err(e) = self.rename_case(&from, &plan.target.join(&i.rel)) {
                self.issue(Issue::io(&i.rel, Problem::RenameFailed, &e));
            }
        }
        self.delete(of(&|i| is_delete(i) && i.why == Why::OtherKind))?;
        let extra = of(&|i| is_delete(i) && i.why != Why::OtherKind);
        if opt.delete_first {
            self.delete(extra.clone())?;
        }

        let mut dirs = of(&|i| i.action == Action::CreateDir);
        dirs.sort_by_key(|i| i.rel.components().count());
        for i in &dirs {
            ctl.checkpoint()?;
            match fs::create_dir(plan.target.join(&i.rel)) {
                Err(e) if e.kind() != ErrorKind::AlreadyExists => {
                    self.fatal(&e)?;
                    self.issue(Issue::io(&i.rel, Problem::CreateFolderFailed, &e));
                }
                _ => {}
            }
        }

        let files = of(&|i| matches!(i.action, Action::Copy | Action::Overwrite));
        ctl.begin(Phase::Copy, files.len() as u64, files.iter().map(|i| i.size).sum());
        let (small, large): (Vec<_>, Vec<_>) = files.into_iter().partition(|i| i.size < LARGE);
        self.parallel(&small, plan.workers.0, |i, b| self.copy(i, b))?;
        self.parallel(&large, plan.workers.1, |i, b| self.copy(i, b))?;

        if !opt.delete_first {
            self.delete(extra)?;
        }
        for i in dirs.iter().rev() {
            let _ = filetime::set_file_mtime(plan.target.join(&i.rel), FileTime::from_unix_time(i.mtime.div_euclid(1000), i.mtime.rem_euclid(1000) as u32 * 1_000_000));
        }

        if p.verify == Verify::All {
            // When comparing by content these files have already been read in full.
            let same: Vec<_> = if p.compare == Compare::Content { vec![] } else { plan.same.iter().collect() };
            ctl.begin(Phase::Verify, same.len() as u64, same.iter().map(|s| s.1 * 2).sum());
            self.parallel(&same, plan.workers.1, |(rel, _), b| self.check_same(rel, b))?;
            if p.compare == Compare::Content {
                self.verified.fetch_add(plan.same.len() as u64, Relaxed);
            }
        }

        // Compare the whole tree once more: is the target really an exact copy?
        let filter = Filter::new(p.skip_system, &p.excludes)?;
        let after = compare(&plan.source, &plan.target, Compare::SizeTime, &filter, None, false, ctl)?;
        // Same content with a different time is not a difference when comparing by content.
        let time_only = |i: &Item| p.compare == Compare::Content && i.action == Action::Overwrite && i.size == i.old_size;
        Ok(after.items.iter().filter(|i| !time_only(i)).count() as u64)
    }

    /// Linux silently ignores a rename on FAT that changes only letter case, so it takes two steps.
    fn rename_case(&self, from: &Path, to: &Path) -> io::Result<()> {
        let tmp = self.temp_name(to);
        fs::rename(from, &tmp)?;
        fs::rename(&tmp, to).inspect_err(|_| {
            let _ = fs::rename(&tmp, from);
        })
    }

    fn temp_name(&self, path: &Path) -> PathBuf {
        let n = self.counter.fetch_add(1, Relaxed);
        path.with_file_name(format!("{TEMP_PREFIX}{}-{n}{TEMP_SUFFIX}", std::process::id()))
    }

    /// Disk full or disconnected: there is no point in going on.
    fn fatal(&self, e: &io::Error) -> Result<(), Error> {
        if e.kind() == ErrorKind::StorageFull {
            return Err(Error::DiskFull);
        }
        if e.kind() == ErrorKind::ReadOnlyFilesystem {
            return Err(Error::ReadOnlyDisk);
        }
        for (root, side) in [(&self.plan.source, Side::Source), (&self.plan.target, Side::Target)] {
            if fs::read_dir(root).is_err() {
                return Err(Error::Lost { side });
            }
        }
        Ok(())
    }

    fn parallel<T: Sync>(&self, items: &[T], workers: usize, job: impl Fn(&T, &mut Buffer) -> Result<(), Error> + Sync) -> Result<(), Error> {
        let (next, halt, stop) = (AtomicUsize::new(0), AtomicBool::new(false), Mutex::new(None));
        std::thread::scope(|s| {
            for _ in 0..workers.min(items.len()) {
                s.spawn(|| {
                    let mut buf = Buffer::default();
                    while !halt.load(Relaxed) {
                        let Some(item) = items.get(next.fetch_add(1, Relaxed)) else { break };
                        if let Err(e) = job(item, &mut buf) {
                            halt.store(true, Relaxed);
                            stop.lock().unwrap().get_or_insert(e);
                        }
                    }
                });
            }
        });
        stop.into_inner().unwrap().map_or(Ok(()), Err)
    }

    fn copy(&self, i: &Item, buf: &mut Buffer) -> Result<(), Error> {
        self.ctl.checkpoint()?;
        self.ctl.current(&i.rel);
        for attempt in 0..2 {
            let dst = self.plan.target.join(&i.rel);
            let tmp = self.temp_name(&dst);
            let res = self.copy_once(&self.plan.source.join(&i.rel), &tmp, &dst, buf);
            if !matches!(res, Ok(Outcome::Done(_))) {
                let _ = fs::remove_file(&tmp);
            }
            match res {
                Ok(Outcome::Done(n)) => {
                    let c = if i.action == Action::Copy { &self.copied } else { &self.overwritten };
                    c.fetch_add(1, Relaxed);
                    self.bytes.fetch_add(n, Relaxed);
                    self.verified.fetch_add(self.verify as u64, Relaxed);
                }
                Ok(Outcome::Corrupt) if attempt == 0 => continue,
                Ok(Outcome::Corrupt) => self.issue(Issue::new(&i.rel, Problem::VerifyFailed)),
                Ok(Outcome::Changed) => self.issue(Issue::new(&i.rel, Problem::ChangedWhileCopying)),
                Err(IoFail::Cancelled) => return Err(Error::Cancelled),
                Err(IoFail::Io(e)) => {
                    self.fatal(&e)?;
                    self.issue(Issue::io(&i.rel, Problem::CopyFailed, &e));
                }
            }
            break;
        }
        self.ctl.file_done();
        Ok(())
    }

    /// Copies under a temporary name; only a complete and verified file gets the final one.
    fn copy_once(&self, src: &Path, tmp: &Path, dst: &Path, buf: &mut Buffer) -> Result<Outcome, IoFail> {
        let mut input = File::open(src)?;
        let before = input.metadata()?;
        let mut out = File::options().write(true).create_new(true).open(tmp)?;
        let (hash, len) = copy_hashed(&mut input, &mut out, buf, self.ctl)?;
        let after = fs::metadata(src)?;
        if len != before.len() || after.len() != len || mtime_ms(&after) != mtime_ms(&before) {
            return Ok(Outcome::Changed);
        }
        flush_data(&out)?;
        drop(out);
        if self.verify && hash_file(tmp, buf, self.ctl, false)? != hash {
            return Ok(Outcome::Corrupt);
        }
        filetime::set_file_mtime(tmp, FileTime::from_last_modification_time(&before))?;
        if let Err(e) = fs::rename(tmp, dst) {
            if e.kind() != ErrorKind::PermissionDenied {
                return Err(e.into());
            }
            make_writable(dst);
            fs::rename(tmp, dst)?;
        }
        // Some disks cannot store permissions; the content is fine regardless.
        let _ = copy_attributes(&before, dst);
        Ok(Outcome::Done(len))
    }

    fn delete(&self, mut items: Vec<&Item>) -> Result<(), Error> {
        if items.is_empty() {
            return Ok(());
        }
        // Files first, then folders from the deepest up.
        items.sort_by_key(|i| (i.action == Action::DeleteDir, std::cmp::Reverse(i.rel.components().count())));
        self.ctl.begin(Phase::Delete, items.len() as u64, 0);
        for i in items {
            self.ctl.checkpoint()?;
            self.ctl.current(&i.rel);
            match self.delete_one(i) {
                Ok(()) => {
                    self.deleted.fetch_add((i.action == Action::Delete) as u64, Relaxed);
                }
                Err(Refused::Why(p)) => self.issue(Issue { side: Side::Target, ..Issue::new(&i.rel, p) }),
                Err(Refused::Io(e)) => {
                    self.fatal(&e)?;
                    self.issue(Issue { side: Side::Target, ..Issue::io(&i.rel, Problem::DeleteFailed, &e) });
                }
            }
            self.ctl.file_done();
        }
        Ok(())
    }

    /// Right before deleting, checks again that this is the item from the preview
    /// and that it really is not in the source.
    fn delete_one(&self, i: &Item) -> Result<(), Refused> {
        let path: PathBuf = self.plan.target.join(&i.rel);
        let now = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if kind_of(&now) != i.kind || (i.kind == Kind::File && (now.len() != i.size || mtime_ms(&now) != i.mtime)) {
            return Err(Refused::Why(Problem::ChangedSincePreview));
        }
        match fs::symlink_metadata(self.plan.source.join(&i.rel)) {
            Ok(m) if i.why == Why::OtherKind && kind_of(&m) != i.kind => {}
            Ok(_) => return Err(Refused::Why(Problem::BackInSource)),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                // A disconnected disk reports "not found" as well.
                fs::read_dir(&self.plan.source)?;
            }
            Err(e) => return Err(e.into()),
        }
        remove(&path, i.kind).or_else(|e| {
            if e.kind() != ErrorKind::PermissionDenied {
                return Err(e);
            }
            make_writable(&path);
            remove(&path, i.kind)
        })?;
        Ok(())
    }

    fn check_same(&self, rel: &Path, buf: &mut Buffer) -> Result<(), Error> {
        self.ctl.current(rel);
        let mut both = || -> Result<bool, IoFail> {
            let a = hash_file(&self.plan.source.join(rel), buf, self.ctl, true)?;
            Ok(a == hash_file(&self.plan.target.join(rel), buf, self.ctl, true)?)
        };
        match both() {
            Ok(true) => {
                self.verified.fetch_add(1, Relaxed);
            }
            Ok(false) => self.issue(Issue::new(rel, Problem::ContentDiffers)),
            Err(IoFail::Cancelled) => return Err(Error::Cancelled),
            Err(IoFail::Io(e)) => {
                self.fatal(&e)?;
                self.issue(Issue::io(rel, Problem::CompareFailed, &e));
            }
        }
        self.ctl.file_done();
        Ok(())
    }
}

/// Only ever removes empty folders, so it cannot take anything that was not in the preview.
fn remove(path: &Path, kind: Kind) -> io::Result<()> {
    match kind {
        Kind::Dir => fs::remove_dir(path),
        // On Windows a link to a folder is removed like a folder; what it points to stays.
        Kind::Link => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
        _ => fs::remove_file(path),
    }
}

enum Outcome {
    Done(u64),
    Changed,
    Corrupt,
}

enum Refused {
    Why(Problem),
    Io(io::Error),
}
impl From<io::Error> for Refused {
    fn from(e: io::Error) -> Self {
        Refused::Io(e)
    }
}
