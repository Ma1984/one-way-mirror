//! Carries out the plan. The only place that changes the target; the source is never written to.

use crate::control::{Control, Phase};
use crate::filter::{Filter, TEMP_PREFIX, TEMP_SUFFIX};
use crate::history::Journal;
use crate::io::{copy_attributes, copy_hashed, flush_data, flush_volume, hash_file, make_writable, open_source, Buffer, IoFail};
use crate::plan::{compare, Action, Item, Match, Plan, Why};
use crate::power::KeepAwake;
use crate::profile::{Compare, Profile, Verify};
use crate::scan::{kind_of, mtime_ms, Kind};
use crate::sums::{stamp, Sums, Verdict, SAME_TIME_MS};
use crate::volume::{volume, Binding};
use crate::{Error, Issue, Problem, Side};
use filetime::FileTime;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Files from this size up are copied with less parallelism.
const LARGE: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Consent to delete a large part of the target.
    pub allow_mass_delete: bool,
    /// Consent to overwrite a large part of the target.
    pub allow_mass_overwrite: bool,
    /// Files whose source may be damaged are overwritten as well: the user knows that the source is right.
    pub trust_source: bool,
    /// Delete extra files before copying (when space is short).
    pub delete_first: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub copied: u64,
    pub overwritten: u64,
    pub moved: u64,
    pub deleted: u64,
    pub bytes: u64,
    pub verified: u64,
    /// The content of every file was read on both sides and it matches.
    pub all_checked: bool,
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
    sums: &'a Sums,
    journal: Option<&'a Journal>,
    ctl: &'a Control,
    issues: Mutex<Vec<Issue>>,
    /// Makes temporary names unique even next to leftovers of a crashed run.
    run_id: u128,
    counter: AtomicU64,
    copied: AtomicU64,
    overwritten: AtomicU64,
    moved: AtomicU64,
    deleted: AtomicU64,
    bytes: AtomicU64,
    verified: AtomicU64,
}

pub fn run(plan: &Plan, p: &Profile, opt: Options, ctl: &Control) -> Result<Summary, Error> {
    run_with(plan, p, opt, &Sums::default(), None, ctl)
}

/// `sums`: what is known from earlier runs, updated on the way. `journal`: gets everything that is done.
pub fn run_with(plan: &Plan, p: &Profile, opt: Options, sums: &Sums, journal: Option<&Journal>, ctl: &Control) -> Result<Summary, Error> {
    if plan.mass_delete && !opt.allow_mass_delete {
        return Err(Error::MassDeleteNotConfirmed);
    }
    if plan.mass_overwrite && !opt.allow_mass_overwrite {
        return Err(Error::MassOverwriteNotConfirmed);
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
    let awake = KeepAwake::new();
    ctl.awake.store(awake.active(), Relaxed);
    let r = Run {
        plan,
        verify: p.verify != Verify::None,
        sums,
        journal,
        ctl,
        issues: Mutex::new(plan.issues.clone()),
        run_id: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(),
        counter: AtomicU64::new(0),
        copied: Default::default(),
        overwritten: Default::default(),
        moved: Default::default(),
        deleted: Default::default(),
        bytes: Default::default(),
        verified: Default::default(),
    };
    let result = r.all(p, opt);
    flush_volume(&plan.target);

    let mut s = Summary {
        copied: r.copied.load(Relaxed),
        overwritten: r.overwritten.load(Relaxed),
        moved: r.moved.load(Relaxed),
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
    let read = p.verify == Verify::All || (p.compare == Compare::Content && p.verify != Verify::None);
    s.all_checked = read && s.remaining == Some(0) && s.issues.is_empty();
    s.seconds = started.elapsed().as_secs();
    Ok(s)
}

impl Run<'_> {
    fn issue(&self, issue: Issue) {
        self.issues.lock().unwrap().push(issue);
    }

    fn log(&self, action: Action, rel: &Path, from: Option<&Path>, size: u64) {
        if let Some(j) = self.journal {
            j.done(action, rel, from, size);
        }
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
            } else {
                self.log(i.action, &i.rel, i.from.as_deref(), 0);
            }
        }
        self.delete(of(&|i| is_delete(i) && i.why == Why::OtherKind))?;
        let extra = of(&|i| is_delete(i) && i.why != Why::OtherKind);
        if opt.delete_first {
            // Folders wait: files that are only moved may still be inside.
            self.delete(extra.iter().copied().filter(|i| i.action == Action::Delete).collect())?;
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
                Err(_) => {}
                Ok(()) => self.log(i.action, &i.rel, None, 0),
            }
        }

        // A move that is no longer possible becomes a copy and a deletion.
        let mut instead = Vec::new();
        for i in of(&|i| i.action == Action::Move) {
            ctl.checkpoint()?;
            ctl.current(&i.rel);
            match self.move_one(i) {
                Ok(()) => {
                    self.moved.fetch_add(1, Relaxed);
                    let from = i.from.as_deref().unwrap_or(&i.rel);
                    self.sums.moved(from, &i.rel, i.size, i.mtime);
                    self.log(i.action, &i.rel, Some(from), i.size);
                }
                Err(e) => {
                    self.fatal(&e)?;
                    instead.push(i);
                }
            }
        }
        let copies: Vec<Item> = instead.iter().map(|i| Item { action: Action::Copy, from: None, ..(*i).clone() }).collect();
        let leftovers: Vec<Item> = instead
            .iter()
            .map(|i| Item { action: Action::Delete, why: Why::NotInSource, rel: i.from.clone().unwrap_or_default(), from: None, mtime: i.old_mtime, ..(*i).clone() })
            .collect();

        let mut files = of(&|i| matches!(i.action, Action::Copy | Action::Overwrite));
        files.extend(&copies);
        if opt.trust_source {
            files.extend(&plan.suspects);
        } else {
            for i in &plan.suspects {
                self.sums.doubt(&i.rel, i.size, i.mtime);
                self.issue(Issue::new(&i.rel, if i.why == Why::SourceDamaged { Problem::SourceDamaged } else { Problem::ContentDiffers }));
            }
        }
        ctl.begin(Phase::Copy, files.len() as u64, files.iter().map(|i| i.size).sum());
        let (small, large): (Vec<_>, Vec<_>) = files.into_iter().partition(|i| i.size < LARGE);
        self.parallel(&small, plan.workers.0, |i, b| self.copy(i, b))?;
        self.parallel(&large, plan.workers.1, |i, b| self.copy(i, b))?;

        let mut extra: Vec<&Item> = extra.into_iter().filter(|i| !opt.delete_first || i.action == Action::DeleteDir).collect();
        extra.extend(&leftovers);
        self.delete(extra)?;
        for i in dirs.iter().rev() {
            let _ = filetime::set_file_mtime(plan.target.join(&i.rel), FileTime::from_unix_time(i.mtime.div_euclid(1000), i.mtime.rem_euclid(1000) as u32 * 1_000_000));
        }

        if p.verify == Verify::All {
            // When comparing by content these files have already been read in full.
            let same: Vec<_> = if p.compare == Compare::Content { vec![] } else { plan.same.iter().collect() };
            // Moved files were not read back by copying.
            let moved: Vec<_> = of(&|i| i.action == Action::Move).into_iter().filter(|i| !instead.iter().any(|x| x.rel == i.rel)).map(|i| Match { rel: i.rel.clone(), size: i.size, mtime: i.mtime }).collect();
            let same: Vec<&Match> = same.into_iter().chain(&moved).collect();
            ctl.begin(Phase::Verify, same.len() as u64, same.iter().map(|s| s.size * 2).sum());
            self.parallel(&same, plan.workers.1, |m, b| self.check_same(m, b))?;
            if p.compare == Compare::Content {
                self.verified.fetch_add(plan.same.len() as u64, Relaxed);
            }
        }

        // Compare the whole tree once more: is the target really an exact copy?
        let filter = Filter::new(p.skip_system, &p.excludes)?;
        let after = compare(&plan.source, &plan.target, Compare::SizeTime, &filter, None, false, &Sums::default(), ctl)?;
        self.sums.keep_only(after.same.iter().map(|m| m.rel.as_path()).chain(after.items.iter().map(|i| i.rel.as_path())));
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
        path.with_file_name(format!("{TEMP_PREFIX}{:x}-{n}{TEMP_SUFFIX}", self.run_id))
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

    /// Checks again that both sides are as in the preview; nothing may stand in the new place.
    fn move_one(&self, i: &Item) -> io::Result<()> {
        let from = i.from.as_ref().ok_or(ErrorKind::InvalidInput)?;
        let (old, new) = (self.plan.target.join(from), self.plan.target.join(&i.rel));
        let as_before = |p: &Path, time| fs::symlink_metadata(p).map(|m| kind_of(&m) == Kind::File && m.len() == i.size && mtime_ms(&m) == time);
        let gone = |p: &Path| matches!(fs::symlink_metadata(p), Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory));
        if !as_before(&old, i.old_mtime)? || !as_before(&self.plan.source.join(&i.rel), i.mtime)? || !gone(&self.plan.source.join(from)) || !gone(&new) {
            return Err(ErrorKind::InvalidData.into());
        }
        fs::rename(&old, &new)
    }

    fn copy(&self, i: &Item, buf: &mut Buffer) -> Result<(), Error> {
        self.ctl.checkpoint()?;
        self.ctl.current(&i.rel);
        for attempt in 0..2 {
            let dst = self.plan.target.join(&i.rel);
            let tmp = self.temp_name(&dst);
            // A file that is not what it was must not replace a copy that may still be good.
            let trusted = matches!(i.why, Why::SourceDamaged | Why::Unclear);
            let known = self.sums.get(&i.rel, i.size, i.mtime).and_then(|k| k.hash).filter(|_| !trusted);
            let guard = known.filter(|_| i.action == Action::Overwrite).map(|k| (k, i.size, i.mtime));
            let res = self.copy_once(&self.plan.source.join(&i.rel), &tmp, &dst, guard, buf);
            if !matches!(res, Ok(Outcome::Done(..))) {
                let _ = fs::remove_file(&tmp);
            }
            match res {
                Ok(Outcome::Done(n, mtime, hash)) => {
                    if known.is_some_and(|k| k != hash) && (n, mtime) == (i.size, i.mtime) {
                        self.issue(Issue::new(&i.rel, Problem::SourceDamaged));
                    }
                    self.sums.put(&i.rel, n, mtime, hash);
                    self.log(i.action, &i.rel, None, n);
                    let c = if i.action == Action::Copy { &self.copied } else { &self.overwritten };
                    c.fetch_add(1, Relaxed);
                    self.bytes.fetch_add(n, Relaxed);
                    self.verified.fetch_add(self.verify as u64, Relaxed);
                }
                Ok(Outcome::Corrupt) if attempt == 0 => continue,
                Ok(Outcome::Corrupt) => self.issue(Issue::new(&i.rel, Problem::VerifyFailed)),
                Ok(Outcome::Suspicious) => {
                    self.sums.doubt(&i.rel, i.size, i.mtime);
                    self.issue(Issue::new(&i.rel, Problem::SourceDamaged));
                }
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
    fn copy_once(&self, src: &Path, tmp: &Path, dst: &Path, guard: Option<(blake3::Hash, u64, i64)>, buf: &mut Buffer) -> Result<Outcome, IoFail> {
        let mut input = open_source(src)?;
        let before = input.metadata()?;
        let mut out = File::options().write(true).create_new(true).open(tmp)?;
        let (hash, len) = copy_hashed(&mut input, &mut out, buf, self.ctl)?;
        let time = FileTime::from_last_modification_time(&before);
        let unchanged = || -> io::Result<bool> {
            let now = fs::metadata(src)?;
            Ok(before.len() == len && now.len() == len && FileTime::from_last_modification_time(&now) == time)
        };
        if !unchanged()? {
            return Ok(Outcome::Changed);
        }
        // A file changed a moment ago could change again without the comparison noticing its new time.
        // Without this wait, a write right after the copy could leave the target stale for good.
        let step = SAME_TIME_MS + self.plan.source_volume.time_step_ms().max(20);
        let age = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64 - mtime_ms(&before);
        // The time of a file from the future changes with any write.
        if (-step..step).contains(&age()) {
            while age() < step {
                self.ctl.checkpoint()?;
                if !unchanged()? {
                    return Ok(Outcome::Changed);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if hash_file(src, buf, self.ctl, false)? != hash || !unchanged()? {
                return Ok(Outcome::Changed);
            }
        }
        // A file edited since the preview has another size or time and is simply newer.
        if guard.is_some_and(|(h, size, mtime)| h != hash && (size, mtime) == (len, mtime_ms(&before))) {
            return Ok(Outcome::Suspicious);
        }
        flush_data(&out)?;
        drop(out);
        #[cfg(test)]
        tests::damage(tmp);
        if self.verify && hash_file(tmp, buf, self.ctl, false)? != hash {
            return Ok(Outcome::Corrupt);
        }
        filetime::set_file_mtime(tmp, time)?;
        if let Err(e) = fs::rename(tmp, dst) {
            if e.kind() != ErrorKind::PermissionDenied {
                return Err(e.into());
            }
            make_writable(dst);
            fs::rename(tmp, dst)?;
        }
        // Some disks cannot store permissions; the content is fine regardless.
        let _ = copy_attributes(&before, dst);
        Ok(Outcome::Done(len, mtime_ms(&before), hash))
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
                    self.log(i.action, &i.rel, None, i.size);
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

    fn check_same(&self, m: &Match, buf: &mut Buffer) -> Result<(), Error> {
        let rel = m.rel.as_path();
        self.ctl.current(rel);
        let source = self.plan.source.join(rel);
        let mut both = || -> Result<_, IoFail> {
            let a = hash_file(&source, buf, self.ctl, true)?;
            Ok((a, hash_file(&self.plan.target.join(rel), buf, self.ctl, true)?))
        };
        let read = both();
        // A file that was edited meanwhile says nothing about damage; the final check finds it.
        let edited = stamp(&source).ok() != Some((m.size, m.mtime));
        match read {
            Ok(_) if edited => self.issue(Issue::new(rel, Problem::ChangedWhileCopying)),
            Ok((a, b)) => {
                let verdict = self.sums.judge(rel, m.size, m.mtime, a, b);
                match verdict {
                    Verdict::Same => {
                        self.sums.put(rel, m.size, m.mtime, a);
                        self.verified.fetch_add(1, Relaxed);
                    }
                    Verdict::TargetDamaged => self.issue(Issue { side: Side::Target, ..Issue::new(rel, Problem::TargetDamaged) }),
                    Verdict::SourceDamaged => self.issue(Issue::new(rel, Problem::SourceDamaged)),
                    Verdict::Unclear => self.issue(Issue::new(rel, Problem::ContentDiffers)),
                }
                if verdict != Verdict::Same {
                    self.sums.doubt(rel, m.size, m.mtime);
                }
            }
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
    /// Size, time and checksum of the source.
    Done(u64, i64, blake3::Hash),
    Changed,
    /// The source is not what it was when it was last read.
    Suspicious,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::prepare;

    /// How many of the following writes the simulated bad disk damages.
    static DAMAGE: AtomicUsize = AtomicUsize::new(0);

    pub fn damage(tmp: &Path) {
        if DAMAGE.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
            let mut data = fs::read(tmp).unwrap();
            let middle = data.len() / 2;
            data[middle] ^= 1;
            fs::write(tmp, data).unwrap();
        }
    }

    #[test]
    fn single_flipped_bit_never_reaches_the_target() {
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("s"), d.path().join("t"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        fs::write(src.join("f"), vec![5u8; 3_000_000]).unwrap();
        fs::write(dst.join("f"), b"previous version").unwrap();
        let p = Profile { source: src.to_str().unwrap().into(), target: dst.to_str().unwrap().into(), ..Default::default() };
        let sync = || run(&prepare(&p, &Control::default()).unwrap(), &p, Options::default(), &Control::default()).unwrap();

        // The disk damages every write: the previous version stays and the user is told.
        DAMAGE.store(2, Relaxed);
        let s = sync();
        assert_eq!((s.overwritten, s.issues.len(), s.remaining), (0, 1, Some(1)));
        assert_eq!(s.issues[0].problem, Problem::VerifyFailed);
        assert_eq!(fs::read(dst.join("f")).unwrap(), b"previous version");
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 1);

        // It damages one write: the second attempt succeeds.
        DAMAGE.store(1, Relaxed);
        let s = sync();
        assert_eq!((s.overwritten, s.issues.len(), s.remaining), (1, 0, Some(0)));
        assert_eq!(fs::read(dst.join("f")).unwrap(), vec![5u8; 3_000_000]);
    }
}
