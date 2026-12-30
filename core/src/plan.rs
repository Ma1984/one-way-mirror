//! Compares the source with the target. Nothing is written here.

use crate::control::{Control, Phase};
use crate::filter::Filter;
use crate::io::{hash_file, Buffer, IoFail};
use crate::power::KeepAwake;
use crate::profile::{Compare, Profile};
use crate::scan::{scan, Entry, Kind, Scan, ScanError};
use crate::sums::{Sums, Verdict, SAME_TIME_MS};
use crate::volume::{self, full_path, resolve, volume, Binding, Resolved, Volume};
use crate::{Error, Issue, Problem, Side};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Only the letter case of the name differs.
    Rename,
    /// The same file is elsewhere in the source now; the copy goes there without copying.
    Move,
    CreateDir,
    Copy,
    Overwrite,
    Delete,
    DeleteDir,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    New,
    Size,
    Time,
    /// The file in the target is newer than in the source.
    TargetNewer,
    Content,
    NameCase,
    NotInSource,
    /// The copy went bad; the source is as it was when it was last read.
    TargetDamaged,
    /// The source is not what it was when it was last read, although its size and time are.
    SourceDamaged,
    /// Same size and time but different content, and nobody knows which side is right.
    Unclear,
    /// The target has an item of a different kind in the way.
    OtherKind,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub action: Action,
    pub why: Why,
    pub rel: PathBuf,
    /// Previous name when renaming or moving.
    pub from: Option<PathBuf>,
    /// Size in the source, or in the target for deletions.
    pub size: u64,
    pub old_size: u64,
    /// Modification time; checked again right before a deletion.
    pub mtime: i64,
    /// The time of the copy in the target.
    pub old_mtime: i64,
    pub kind: Kind,
}

/// A file that already matches.
#[derive(Clone, Debug)]
pub struct Match {
    pub rel: PathBuf,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub source_files: u64,
    pub source_bytes: u64,
    pub target_files: u64,
    pub target_bytes: u64,
    pub new_files: u64,
    pub new_bytes: u64,
    pub changed_files: u64,
    pub changed_bytes: u64,
    pub target_newer: u64,
    pub renamed: u64,
    pub moved_files: u64,
    pub moved_bytes: u64,
    pub delete_files: u64,
    pub delete_bytes: u64,
    pub new_dirs: u64,
    pub delete_dirs: u64,
    pub same_files: u64,
}

pub struct Plan {
    pub source: PathBuf,
    pub target: PathBuf,
    pub source_disk: Option<Binding>,
    pub target_disk: Option<Binding>,
    pub source_volume: Volume,
    pub target_volume: Volume,
    pub workers: (usize, usize),
    pub items: Vec<Item>,
    /// Files whose content differs although nothing should have changed, and the source may be the bad side.
    /// They are overwritten only when the user says that the source is right.
    pub suspects: Vec<Item>,
    /// Files that already match; used by full verification.
    pub same: Vec<Match>,
    pub issues: Vec<Issue>,
    pub stats: Stats,
    /// An unusual amount would be deleted: needs explicit consent to run.
    pub mass_delete: bool,
    /// An unusual amount would be overwritten: something may have damaged the source.
    pub mass_overwrite: bool,
    /// Space needed on the target when copying first and deleting afterwards…
    pub space_needed: u64,
    /// …and when extra files are deleted first.
    pub space_needed_delete_first: u64,
}

fn locate(path: &str, disk: Option<&Binding>, side: Side) -> Result<PathBuf, Error> {
    if path.trim().is_empty() {
        return Err(Error::NotSelected { side });
    }
    if !Path::new(path).is_absolute() {
        return Err(Error::NotAbsolute { path: path.into() });
    }
    let label = || disk.map(|d| d.label.clone()).unwrap_or_default();
    let found = match resolve(Path::new(path), disk) {
        Resolved::Here(p) | Resolved::Moved(p) => p,
        Resolved::WrongDisk => return Err(Error::WrongDisk { side, label: label() }),
        Resolved::NotConnected => return Err(Error::NotConnected { side, label: label() }),
    };
    full_path(&found).map_err(|e| {
        let path = found.to_string_lossy().into_owned();
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::Missing { side, path }
        } else {
            Error::CannotRead { side, path, reason: (&e).into() }
        }
    })
}

/// Checks the profile's folders and builds the list of changes.
pub fn prepare(p: &Profile, ctl: &Control) -> Result<Plan, Error> {
    prepare_with(p, &Sums::default(), ctl)
}

/// `sums`: what is known from earlier runs; content that is read on the way is added.
pub fn prepare_with(p: &Profile, sums: &Sums, ctl: &Control) -> Result<Plan, Error> {
    let awake = KeepAwake::new();
    ctl.awake.store(awake.active(), Relaxed);
    let source = locate(&p.source, p.source_disk.as_ref(), Side::Source)?;
    let target = locate(&p.target, p.target_disk.as_ref(), Side::Target)?;
    if !source.exists() {
        return Err(Error::Missing { side: Side::Source, path: p.source.clone() });
    }
    for (side, dir) in [(Side::Source, &source), (Side::Target, &target)] {
        if dir.exists() && !dir.is_dir() {
            return Err(Error::NotAFolder { side, path: dir.to_string_lossy().into_owned() });
        }
    }
    check_overlap(&source, &target)?;
    let filter = Filter::new(p.skip_system, &p.excludes)?;
    compare(&source, &target, p.compare, &filter, p.parallel, p.last_run.is_none(), sums, ctl)
}

fn check_overlap(a: &Path, b: &Path) -> Result<(), Error> {
    let norm = |p: &Path| if cfg!(any(windows, target_os = "macos")) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p.to_path_buf() };
    let (a, b) = (norm(a), norm(b));
    if a == b {
        Err(Error::SameFolder)
    } else if b.starts_with(&a) {
        Err(Error::TargetInsideSource)
    } else if a.starts_with(&b) {
        Err(Error::SourceInsideTarget)
    } else {
        Ok(())
    }
}

/// Key used to pair a file in the source with one in the target.
fn key(rel: &Path, fold: bool) -> PathBuf {
    if fold { PathBuf::from(rel.to_string_lossy().to_lowercase()) } else { rel.to_path_buf() }
}

fn with_parents(paths: impl Iterator<Item = PathBuf>) -> HashSet<PathBuf> {
    let mut out = HashSet::new();
    for p in paths {
        for a in p.ancestors() {
            if !out.insert(a.to_path_buf()) {
                break;
            }
        }
    }
    out
}

fn scan_side(root: &Path, filter: &Filter, ctl: &Control, side: Side) -> Result<Scan, Error> {
    scan(root, filter, ctl).map_err(|e| match e {
        ScanError::Cancelled => Error::Cancelled,
        ScanError::Root(e) => Error::CannotRead { side, path: root.to_string_lossy().into_owned(), reason: (&e).into() },
    })
}

/// `first_run`: the target has never been synchronized, so any deletion is suspicious.
#[allow(clippy::too_many_arguments)]
pub fn compare(
    source: &Path,
    target: &Path,
    how: Compare,
    filter: &Filter,
    parallel: Option<usize>,
    first_run: bool,
    sums: &Sums,
    ctl: &Control,
) -> Result<Plan, Error> {
    ctl.begin(Phase::Scan, 0, 0);
    let (sv, tv) = (volume(source).unwrap_or_default(), volume(target).unwrap_or_default());
    let src = scan_side(source, filter, ctl, Side::Source)?;
    let dst = if target.exists() { scan_side(target, filter, ctl, Side::Target)? } else { Scan::default() };

    let mut st = Stats::default();
    for e in src.entries.iter().filter(|e| e.kind == Kind::File) {
        st.source_files += 1;
        st.source_bytes += e.size;
    }
    for e in dst.entries.iter().filter(|e| e.kind != Kind::Dir) {
        st.target_files += 1;
        st.target_bytes += e.size;
    }
    if st.source_files == 0 && st.target_files > 0 {
        return Err(Error::EmptySource);
    }

    let fold = tv.ignores_case();
    let tolerance = SAME_TIME_MS;
    let mut issues = src.issues;
    issues.extend(dst.issues.into_iter().map(|i| Issue { side: Side::Target, ..i }));

    let by_key: HashMap<PathBuf, usize> = dst.entries.iter().enumerate().map(|(i, e)| (key(&e.rel, fold), i)).collect();
    let mut matched = vec![false; dst.entries.len()];
    // Whatever we cannot read or transfer from the source is left alone in the target.
    let mut protected: HashSet<PathBuf> = src.unreadable.iter().map(|p| key(p, fold)).collect();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut skipped_dirs: HashSet<PathBuf> = HashSet::new();
    let mut wanted: Vec<(&Entry, Option<usize>)> = Vec::new();

    for e in &src.entries {
        let k = key(&e.rel, fold);
        if e.rel.parent().is_some_and(|p| skipped_dirs.contains(p)) {
            if e.kind == Kind::Dir {
                skipped_dirs.insert(e.rel.clone());
            }
            protected.insert(k);
            continue;
        }
        if matches!(e.kind, Kind::Link | Kind::Other) {
            let what = if e.kind == Kind::Link { Problem::LinkSkipped } else { Problem::SpecialSkipped };
            issues.push(Issue::new(&e.rel, what));
            protected.insert(k);
            continue;
        }
        if fold && !seen.insert(k.clone()) {
            issues.push(Issue::new(&e.rel, Problem::CaseCollision));
            if e.kind == Kind::Dir {
                skipped_dirs.insert(e.rel.clone());
            }
            continue;
        }
        if e.kind == Kind::File && tv.max_file().is_some_and(|m| e.size > m) {
            issues.push(Issue::new(&e.rel, Problem::TooBigForDisk));
            protected.insert(k);
            continue;
        }
        let hit = by_key.get(&k).copied();
        if let Some(i) = hit {
            matched[i] = true;
        }
        wanted.push((e, hit));
    }

    // Target folders that must stay because they hold something we do not touch.
    let keep = with_parents(
        protected.iter().cloned()
            .chain(dst.holds_ignored.iter().map(|p| key(p, fold)))
            .chain(dst.unreadable.iter().map(|p| key(p, fold))),
    );
    let is_protected = |k: &Path| k.ancestors().any(|a| protected.contains(a));

    let mut items: Vec<Item> = Vec::new();
    let mut same = Vec::new();
    let mut suspects: Vec<Item> = Vec::new();
    let matches = |e: &Entry| Match { rel: e.rel.clone(), size: e.size, mtime: e.mtime };
    let mut to_hash: Vec<(&Entry, &Entry)> = Vec::new();
    let mut blocked: HashSet<PathBuf> = HashSet::new();
    let mut replaced_dirs: HashSet<PathBuf> = HashSet::new();
    let del = |e: &Entry, why| Item {
        action: if e.kind == Kind::Dir { Action::DeleteDir } else { Action::Delete },
        why, rel: e.rel.clone(), from: None, size: e.size, old_size: e.size, mtime: e.mtime, old_mtime: e.mtime, kind: e.kind,
    };
    let put = |e: &Entry, action, why, old: Option<&Entry>| Item {
        action, why, rel: e.rel.clone(), from: None, size: e.size, old_size: old.map_or(0, |o| o.size), mtime: e.mtime, old_mtime: old.map_or(0, |o| o.mtime), kind: e.kind,
    };

    for (s, hit) in &wanted {
        if s.rel.parent().is_some_and(|p| blocked.contains(p)) {
            if s.kind == Kind::Dir {
                blocked.insert(s.rel.clone());
            }
            continue;
        }
        let create = if s.kind == Kind::Dir { Action::CreateDir } else { Action::Copy };
        let Some(d) = hit.map(|i| &dst.entries[i]) else {
            items.push(put(s, create, Why::New, None));
            continue;
        };
        if s.kind != d.kind {
            if d.kind == Kind::Dir {
                if keep.contains(&key(&d.rel, fold)) {
                    issues.push(Issue::new(&s.rel, Problem::FolderInTheWay));
                    continue;
                }
                replaced_dirs.insert(d.rel.clone());
            }
            items.push(del(d, Why::OtherKind));
            items.push(put(s, create, Why::New, None));
            continue;
        }
        if s.rel.file_name() != d.rel.file_name() {
            let from = s.rel.with_file_name(d.rel.file_name().unwrap_or_default());
            items.push(Item { from: Some(from), ..put(s, Action::Rename, Why::NameCase, Some(d)) });
        }
        if s.kind == Kind::Dir {
            continue;
        }
        if sums.get(&s.rel, s.size, s.mtime).is_some_and(|k| k.doubt) {
            // The last run found something wrong with this file; only its content can clear it.
            to_hash.push((s, d));
        } else if s.size != d.size {
            items.push(put(s, Action::Overwrite, if d.mtime > s.mtime + tolerance { Why::TargetNewer } else { Why::Size }, Some(d)));
        } else if how == Compare::Content {
            to_hash.push((s, d));
        } else if (s.mtime - d.mtime).abs() > tolerance {
            items.push(put(s, Action::Overwrite, if d.mtime > s.mtime { Why::TargetNewer } else { Why::Time }, Some(d)));
        } else {
            same.push(matches(s));
        }
    }

    if !to_hash.is_empty() {
        ctl.begin(Phase::Compare, to_hash.len() as u64, to_hash.iter().map(|(s, d)| s.size + d.size).sum());
        let mut buf = Buffer::default();
        for (s, d) in to_hash {
            ctl.current(&s.rel);
            let a = hash_file(&source.join(&s.rel), &mut buf, ctl, true);
            let a = match a {
                Ok(h) => h,
                Err(IoFail::Cancelled) => return Err(Error::Cancelled),
                Err(IoFail::Io(e)) => {
                    issues.push(Issue::io(&s.rel, Problem::CompareFailed, &e));
                    continue;
                }
            };
            match hash_file(&target.join(&d.rel), &mut buf, ctl, true) {
                Ok(b) => {
                    let same_time = s.size == d.size && (s.mtime - d.mtime).abs() <= tolerance;
                    match sums.judge(&s.rel, s.size, s.mtime, a, b) {
                        Verdict::Same => {
                            sums.put(&s.rel, s.size, s.mtime, a);
                            if how == Compare::Content || same_time {
                                same.push(matches(s));
                            } else {
                                items.push(put(s, Action::Overwrite, Why::Time, Some(d)));
                            }
                        }
                        // Somebody changed the copy, or it went bad: the source is right either way.
                        Verdict::TargetDamaged => items.push(put(s, Action::Overwrite, if same_time { Why::TargetDamaged } else { Why::Content }, Some(d))),
                        Verdict::SourceDamaged => suspects.push(put(s, Action::Overwrite, Why::SourceDamaged, Some(d))),
                        Verdict::Unclear if same_time => suspects.push(put(s, Action::Overwrite, Why::Unclear, Some(d))),
                        Verdict::Unclear => items.push(put(s, Action::Overwrite, Why::Content, Some(d))),
                    }
                }
                // An unreadable copy in the target is a reason to replace it.
                Err(IoFail::Io(_)) => items.push(put(s, Action::Overwrite, Why::Content, Some(d))),
                Err(IoFail::Cancelled) => return Err(Error::Cancelled),
            }
            ctl.file_done();
        }
    }

    for (d, _) in dst.entries.iter().zip(&matched).filter(|(_, m)| !**m) {
        let k = key(&d.rel, fold);
        if is_protected(&k) || (d.kind == Kind::Dir && keep.contains(&k)) {
            continue;
        }
        let conflict = d.rel.ancestors().skip(1).any(|a| replaced_dirs.contains(a));
        items.push(del(d, if conflict { Why::OtherKind } else { Why::NotInSource }));
    }

    find_moves(&mut items, source, target, how, tolerance, sums, ctl)?;

    // Readable preview, and parents still come before their content.
    items.sort_by(|a, b| a.rel.cmp(&b.rel));

    let mut need: i128 = 0;
    let mut freed: i128 = 0;
    let mut largest_swap = 0u64;
    for i in &items {
        match i.action {
            Action::Copy => {
                st.new_files += 1;
                st.new_bytes += i.size;
                need += i.size as i128;
            }
            Action::Overwrite => {
                st.changed_files += 1;
                st.changed_bytes += i.size;
                st.target_newer += (i.why == Why::TargetNewer) as u64;
                need += i.size as i128 - i.old_size as i128;
                largest_swap = largest_swap.max(i.old_size);
            }
            Action::Delete => {
                st.delete_files += 1;
                st.delete_bytes += i.size;
                freed += i.size as i128;
            }
            Action::Move => {
                st.moved_files += 1;
                st.moved_bytes += i.size;
            }
            Action::Rename => st.renamed += 1,
            Action::CreateDir => st.new_dirs += 1,
            Action::DeleteDir => st.delete_dirs += 1,
        }
    }
    st.same_files = same.len() as u64;

    let pool = match parallel {
        Some(n) => (n.clamp(1, 32), n.clamp(1, 32)),
        None => volume::workers(sv.media, tv.media),
    };
    // The old version goes away only once the new one is complete, so both exist for a while.
    let need = need.max(0) + largest_swap as i128 * pool.1 as i128;
    let (df, tf) = (st.delete_files, st.target_files);
    let changed = items.iter().filter(|i| i.action == Action::Overwrite && i.why != Why::TargetDamaged);
    let (cf, cb) = changed.fold((0, 0), |(n, b), i| (n + 1, b + i.old_size));
    Ok(Plan {
        source_disk: Binding::of(source),
        target_disk: Binding::of(target),
        source: source.to_path_buf(),
        target: target.to_path_buf(),
        source_volume: sv,
        target_volume: tv,
        workers: pool,
        same,
        suspects,
        issues,
        mass_delete: df > 0 && (first_run || (df >= 10 && df * 4 >= tf) || (st.delete_bytes > 1 << 30 && st.delete_bytes * 4 >= st.target_bytes)),
        // Repairing damaged copies is not suspicious.
        mass_overwrite: (cf >= 10 && cf * 4 >= tf) || (cb > 1 << 30 && cb * 4 >= st.target_bytes),
        space_needed: need as u64,
        space_needed_delete_first: (need - freed).max(0) as u64,
        stats: st,
        items,
    })
}

/// Turns a new file and a deleted one into a move when they are the same file.
/// With the same name, size and time say it as well as they do for files that stayed in place.
/// With another name the content has to agree. Every file is read at most once.
fn find_moves(items: &mut Vec<Item>, source: &Path, target: &Path, how: Compare, tolerance: i64, sums: &Sums, ctl: &Control) -> Result<(), Error> {
    let name = |i: &Item| i.rel.file_name().unwrap_or_default().to_os_string();
    // Deleted files by name, those not read yet, and those already read by content.
    let (mut named, mut unread, mut read) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (n, i) in items.iter().enumerate() {
        if i.action == Action::Delete && i.why == Why::NotInSource && i.kind == Kind::File && i.size > 0 {
            named.insert((name(i), i.size, i.mtime, n));
            unread.insert((i.size, i.mtime, n));
        }
    }
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut unsure = Vec::new();
    for (n, i) in items.iter().enumerate().filter(|(_, i)| i.action == Action::Copy && i.size > 0) {
        let (from, to) = (i.mtime - tolerance, i.mtime + tolerance);
        let hits: Vec<_> = named.range((name(i), i.size, from, 0)..=(name(i), i.size, to, usize::MAX)).take(2).cloned().collect();
        if let ([k], Compare::SizeTime) = (hits.as_slice(), how) {
            named.remove(k);
            unread.remove(&(k.1, k.2, k.3));
            pairs.push((n, k.3));
        } else {
            unsure.push(n);
        }
    }
    unsure.retain(|n| {
        let i = &items[*n];
        unread.range((i.size, i.mtime - tolerance, 0)..=(i.size, i.mtime + tolerance, usize::MAX)).next().is_some()
    });
    if !unsure.is_empty() {
        ctl.begin(Phase::Compare, unsure.len() as u64, unsure.iter().map(|n| items[*n].size * 2).sum());
        let mut buf = Buffer::default();
        let mut hash = |p: PathBuf| match hash_file(&p, &mut buf, ctl, true) {
            Ok(h) => Ok(Some(h)),
            // Copying will tell what is wrong with it.
            Err(IoFail::Io(_)) => Ok(None),
            Err(IoFail::Cancelled) => Err(Error::Cancelled),
        };
        for n in unsure {
            let i = &items[n];
            ctl.current(&i.rel);
            let (from, to) = (i.mtime - tolerance, i.mtime + tolerance);
            // Files that kept their name first.
            let mut first: Vec<_> = named.range((name(i), i.size, from, 0)..=(name(i), i.size, to, usize::MAX)).take(50).map(|k| (k.1, k.2, k.3)).collect();
            first.retain(|k| unread.contains(k));
            let mut first = first.into_iter();
            if let Some(a) = hash(source.join(&i.rel))? {
                let bytes = *a.as_bytes();
                let found = loop {
                    let hits = read.range((i.size, bytes, from, 0)..=(i.size, bytes, to, usize::MAX));
                    let next = first.next();
                    if next.is_none() {
                        let hits: Vec<_> = hits.take(50).copied().collect();
                        let same_name = hits.iter().find(|k: &&(u64, [u8; 32], i64, usize)| items[k.3].rel.file_name() == i.rel.file_name());
                        if let Some(k) = same_name.or(hits.first()) {
                            break Some(*k);
                        }
                    }
                    let Some(k) = next.or_else(|| unread.range((i.size, from, 0)..=(i.size, to, usize::MAX)).next().copied()) else { break None };
                    unread.remove(&k);
                    if let Some(h) = hash(target.join(&items[k.2].rel))? {
                        read.insert((k.0, *h.as_bytes(), k.1, k.2));
                    }
                };
                if let Some(k) = found {
                    read.remove(&k);
                    named.remove(&(name(&items[k.3]), k.0, k.2, k.3));
                    pairs.push((n, k.3));
                    sums.put(&i.rel, i.size, i.mtime, a);
                }
            }
            ctl.file_done();
        }
    }
    let mut drop = HashSet::new();
    for (new, old) in pairs {
        let (from, old_mtime) = (items[old].rel.clone(), items[old].mtime);
        drop.insert(old);
        let i = &mut items[new];
        (i.action, i.why, i.from, i.old_size, i.old_mtime) = (Action::Move, Why::New, Some(from), i.size, old_mtime);
    }
    let mut n = 0;
    items.retain(|_| {
        n += 1;
        !drop.contains(&(n - 1))
    });
    Ok(())
}
