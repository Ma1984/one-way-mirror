//! Can a file ever come out damaged? These tests try hard to make it happen.
//!
//! The rule they check: under its final name the target holds either the complete previous
//! version of a file or the complete new one, never anything else.

mod common;

use common::*;
use mirror_core::control::Control;
use mirror_core::exec::{run, run_with, Options};
use mirror_core::plan::{prepare, prepare_with, Why};
use mirror_core::sums::Sums;
use mirror_core::profile::{Compare, Profile, Verify};
use mirror_core::Problem;
use std::collections::HashMap;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Small repeatable generator, so that a failure can be reproduced from its seed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 8) % n
    }
    fn bytes(&mut self, len: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(len + 8);
        while v.len() < len {
            v.extend(self.next().to_le_bytes());
        }
        v.truncate(len);
        v
    }
}

fn is_temp(name: &str) -> bool {
    name.rsplit('/').next().unwrap().starts_with(".owm-")
}

/// Every finished file in the target must be a complete old or a complete new version.
fn assert_whole(target: &Path, old: &Tree, new: &Tree, when: &str) {
    let map = |t: &Tree| t.iter().filter_map(|(p, f)| Some((p.clone(), f.clone()?.0))).collect::<HashMap<_, _>>();
    let (old, new) = (map(old), map(new));
    for (path, data) in map(&tree(target)) {
        if !is_temp(&path) {
            assert!(old.get(&path) == Some(&data) || new.get(&path) == Some(&data), "{when}: damaged {path}, {} bytes", data.len());
        }
    }
}

#[test]
fn every_size_around_block_boundaries_is_exact() {
    let mut e = Env::new();
    let mut rng = Rng(1);
    let mb = 1 << 20;
    for len in [0, 1, 2, 511, 512, 513, 4095, 4096, 4097, 65535, 65536, 65537, mb - 1, mb, mb + 1, mb + 4095, 2 * mb, 3 * mb + 7, 16 * mb - 1, 16 * mb, 16 * mb + 1] {
        put(&e.src, &format!("{len}.bin"), &rng.bytes(len), T + len as i64);
    }
    for verify in [Verify::None, Verify::Copied, Verify::All] {
        e.p.verify = verify;
        let s = e.sync();
        assert_eq!((s.issues.len(), s.remaining), (0, Some(0)));
        e.assert_mirror();
        fs::remove_dir_all(&e.dst).unwrap();
        fs::create_dir(&e.dst).unwrap();
    }
}

/// Random trees with random edits; the result is compared byte by byte by independent code.
#[test]
fn hundreds_of_random_changes_always_end_as_exact_copy() {
    for seed in 1..=8u64 {
        let mut e = Env::new();
        let mut rng = Rng(seed * 7919);
        put(&e.src, "always", b"here", T);
        for round in 0..12 {
            e.p.compare = if rng.below(3) == 0 { Compare::Content } else { Compare::SizeTime };
            e.p.parallel = Some(1 + rng.below(8) as usize);
            for _ in 0..rng.below(25) {
                // Both sides change, including files turning into folders and back.
                let root = if rng.below(4) == 0 { &e.dst } else { &e.src };
                let parts: Vec<String> = (0..1 + rng.below(3)).map(|_| format!("n{}", rng.below(6))).collect();
                let path = root.join(parts.join("/"));
                if path.is_dir() && rng.below(3) > 0 {
                    continue;
                }
                let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
                if rng.below(4) == 0 {
                    continue;
                }
                let mut up = path.parent().unwrap();
                while up != root {
                    if up.is_file() {
                        fs::remove_file(up).unwrap();
                    }
                    up = up.parent().unwrap();
                }
                let len = match rng.below(10) { 0 => 0, 1 => 1_500_000, n => n as usize * 977 };
                let data = rng.bytes(len);
                put(root, &parts.join("/"), &data, T + rng.below(1_000_000) as i64);
            }
            let s = e.sync();
            assert!(s.issues.is_empty(), "seed {seed} round {round}: {:?}", s.issues);
            assert_eq!(s.remaining, Some(0), "seed {seed} round {round}");
            // Comparing by content leaves the time of identical files alone.
            let names = |t: Tree| t.into_iter().map(|(p, f)| (p, f.map(|f| f.0))).collect::<Vec<_>>();
            assert!(names(tree(&e.src)) == names(tree(&e.dst)), "seed {seed} round {round}: folders differ");
        }
    }
}

/// Runs in a separate process that the next test kills.
#[test]
fn crash_child() {
    let Ok(dir) = std::env::var("MIRROR_CRASH") else { return };
    let dir = Path::new(&dir);
    let p = Profile {
        source: dir.join("s").to_str().unwrap().into(),
        target: dir.join("t").to_str().unwrap().into(),
        parallel: Some(4),
        ..Default::default()
    };
    let plan = prepare(&p, &Control::default()).unwrap();
    fs::write(dir.join("started"), "").unwrap();
    run(&plan, &p, ALL, &Control::default()).unwrap();
}

#[test]
fn killing_the_program_never_leaves_a_damaged_file() {
    let d = tempfile::tempdir().unwrap();
    let (src, dst) = (d.path().join("s"), d.path().join("t"));
    let mut rng = Rng(42);
    let mut interrupted = 0;
    for round in 0..14u64 {
        for i in 0..60 {
            let len = if i % 12 == 0 { 6_000_000 } else { 30_000 + rng.below(60_000) as usize };
            put(&src, &format!("d{}/f{i}", i % 5), &rng.bytes(len), T + (round * 100 + i) as i64);
        }
        fs::create_dir_all(&dst).unwrap();
        put(&dst, &format!("extra{round}"), b"to be deleted", T);
        let (old, new) = (tree(&dst), tree(&src));

        let flag = d.path().join("started");
        let _ = fs::remove_file(&flag);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_child"])
            .env("MIRROR_CRASH", d.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let since = Instant::now();
        while !flag.exists() && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(3 + round * 6));
        // No clean-up, no warning: the same as ending the task in the task manager.
        let _ = child.kill();
        child.wait().unwrap();

        assert_whole(&dst, &old, &new, &format!("round {round}"));
        assert!(tree(&src) == new, "the source was modified");
        interrupted += (tree(&dst) != new) as u32;
    }
    println!("interrupted in the middle: {interrupted} of 14");
    assert!(interrupted >= 3, "the kills came too late to prove anything");

    // The next ordinary run repairs everything and removes leftovers.
    let p = Profile { source: src.to_str().unwrap().into(), target: dst.to_str().unwrap().into(), ..Default::default() };
    let s = run(&prepare(&p, &Control::default()).unwrap(), &p, ALL, &Control::default()).unwrap();
    assert_eq!((s.issues.len(), s.remaining), (0, Some(0)));
    assert!(tree(&src) == tree(&dst));
}

#[test]
fn stopping_at_any_moment_never_leaves_a_damaged_file() {
    let mut e = Env::new();
    e.p.parallel = Some(4);
    let mut rng = Rng(77);
    for round in 0..25u64 {
        for i in 0..20 {
            let len = 1000 + rng.below(1_500_000) as usize;
            put(&e.src, &format!("f{i}"), &rng.bytes(len), T + (round * 100 + i) as i64);
        }
        let (old, new) = (tree(&e.dst), tree(&e.src));
        let plan = e.plan();
        let ctl = Arc::new(Control::default());
        let c = ctl.clone();
        let stop = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_micros(round * 1500));
            c.cancel();
        });
        run(&plan, &e.p, ALL, &ctl).unwrap();
        stop.join().unwrap();
        assert_whole(&e.dst, &old, &new, &format!("round {round}"));
        assert!(tree(&e.dst).iter().all(|(p, _)| !is_temp(p)), "a temporary file was left behind");
    }
    e.sync();
    e.assert_mirror();
}

/// Whoever opens a file in the target during the run sees a complete version.
#[test]
fn readers_of_the_target_only_see_whole_files() {
    let mut e = Env::new();
    e.p.verify = Verify::None;
    let len = 2_000_000;
    put(&e.src, "f", &vec![0u8; len], T);
    e.sync();
    let done = Arc::new(AtomicBool::new(false));
    let (d, path) = (done.clone(), e.dst.join("f"));
    let reader = std::thread::spawn(move || {
        let mut seen = 0;
        while !d.load(Relaxed) {
            if let Ok(data) = fs::read(&path) {
                assert!(data.len() == len && data.iter().all(|b| *b == data[0]), "half-written file visible");
                seen += 1;
            }
        }
        seen
    });
    for v in 1..=30u8 {
        put(&e.src, "f", &vec![v; len], T + v as i64 * 10);
        e.sync();
    }
    done.store(true, Relaxed);
    assert!(reader.join().unwrap() > 0);
    e.sync();
    e.assert_mirror();
}

/// A program keeps writing to a source file. A mixed copy may exist for a moment only if the source
/// itself looked like that; once the writer stops, the next run must notice and fix it.
#[test]
fn file_changing_during_the_copy_is_never_mistaken_for_finished() {
    // A small file can be copied and changed again within one tick of the file system clock.
    std::thread::scope(|s| {
        for len in [3_000, 300_000, 3_000_000] {
            s.spawn(move || live_file(len));
        }
    });
}

fn live_file(len: usize) {
    let e = Env::new();
    put(&e.src, "live", &vec![0u8; len], T);
    for round in 0..12 {
        let done = Arc::new(AtomicBool::new(false));
        let (d, path) = (done.clone(), e.src.join("live"));
        let writer = std::thread::spawn(move || {
            let mut v = round as u8;
            while !d.load(Relaxed) {
                v = v.wrapping_add(1);
                // On Windows the copy blocks the writer, which is the point.
                let Ok(mut f) = fs::OpenOptions::new().write(true).open(&path) else { continue };
                for part in 0..30 {
                    f.seek(SeekFrom::Start(part * len as u64 / 30)).unwrap();
                    f.write_all(&vec![v; len / 30]).unwrap();
                }
            }
        });
        for _ in 0..3 {
            let plan = e.plan();
            run(&plan, &e.p, ALL, &Control::default()).unwrap();
        }
        done.store(true, Relaxed);
        writer.join().unwrap();
        e.sync();
        assert!(fs::read(e.src.join("live")).unwrap() == fs::read(e.dst.join("live")).unwrap(), "{len} bytes, round {round}: stale copy taken for current");
    }
}

/// An edit that keeps the size and comes right after the copy, although close times count as the same.
#[test]
fn quick_edit_of_the_same_size_is_noticed() {
    let e = Env::new();
    fs::write(e.src.join("f"), b"AAAA").unwrap();
    e.sync();
    assert_eq!(fs::read(e.dst.join("f")).unwrap(), b"AAAA");
    fs::write(e.src.join("f"), b"BBBB").unwrap();
    e.sync();
    assert_eq!(fs::read(e.dst.join("f")).unwrap(), b"BBBB");
}

#[test]
fn very_long_paths_and_odd_names() {
    let e = Env::new();
    let deep = vec!["x".repeat(120); 5].join("/");
    // Straight fs calls need the verbatim form on Windows for such names.
    let src = fs::canonicalize(&e.src).unwrap();
    let mut dir = src.clone();
    deep.split('/').for_each(|p| dir.push(p));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("deep.txt"), b"deep").unwrap();
    for name in ["ends with dot.", "ends with space ", "emoji 📷 é.jpg", "#100% & 'quoted'.txt", "-rf"] {
        fs::write(src.join(name), name).unwrap();
    }
    let s = e.sync();
    assert_eq!((s.issues.len(), s.remaining, s.copied), (0, Some(0), 6), "{:?}", s.issues);
    assert!(tree(&src) == tree(&fs::canonicalize(&e.dst).unwrap()));
}

/// Needs a small empty disk: MIRROR_SMALL=/mnt/small (about 20 MB)
#[test]
fn full_disk_keeps_previous_versions() {
    let Ok(disk) = std::env::var("MIRROR_SMALL") else { return };
    let mut e = Env::new();
    e.dst = Path::new(&disk).join("t");
    let _ = fs::remove_dir_all(&e.dst);
    let _ = fs::remove_file(Path::new(&disk).join("filler"));
    fs::create_dir_all(&e.dst).unwrap();
    e.p.target = e.dst.to_str().unwrap().into();
    let mut rng = Rng(9);
    for i in 0..4 {
        put(&e.dst, &format!("f{i}"), &rng.bytes(1_000_000), T);
        put(&e.src, &format!("f{i}"), &rng.bytes(2_000_000), T + 50);
    }
    put(&e.dst, "extra", b"must survive an unfinished run", T);
    let (old, new) = (tree(&e.dst), tree(&e.src));
    let plan = e.plan();
    // Another program fills the disk after the run has checked the space.
    let filler = Path::new(&disk).join("filler");
    let ctl = Arc::new(Control::default());
    ctl.set_paused(true);
    let c = ctl.clone();
    let f2 = filler.clone();
    let fill = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let mut f = fs::File::create(f2).unwrap();
        while f.write_all(&[0u8; 65536]).is_ok() {}
        let size = f.metadata().unwrap().len();
        f.set_len(size.saturating_sub(1_200_000)).unwrap();
        c.set_paused(false);
    });
    let s = run(&plan, &e.p, ALL, &ctl).unwrap();
    fill.join().unwrap();
    assert_eq!(s.stopped, Some(mirror_core::Error::DiskFull), "{:?}", s.issues);
    assert_whole(&e.dst, &old, &new, "full disk");
    assert!(e.dst.join("extra").exists(), "deleted although copying had failed");
    assert!(tree(&e.dst).iter().all(|(p, _)| !is_temp(p)));
    fs::remove_file(filler).unwrap();
    e.sync();
    e.assert_mirror();
}

/// Over 4 GB, where 32-bit sizes overflow. Slow, run with: cargo test -- --ignored
#[test]
#[ignore]
fn file_over_4_gb_is_exact() {
    let e = Env::new();
    let len = (4u64 << 30) + 12_345;
    let mut f = fs::File::create(e.src.join("big")).unwrap();
    f.set_len(len).unwrap();
    for at in [0, (1 << 31) - 3, (1 << 32) - 3, len - 7] {
        f.seek(SeekFrom::Start(at)).unwrap();
        f.write_all(b"marker!").unwrap();
    }
    drop(f);
    let plan = e.plan();
    let s = run(&plan, &e.p, ALL, &Control::default()).unwrap();
    assert_eq!((s.copied, s.verified, s.issues.len(), s.remaining), (1, 1, 0, Some(0)));
    // Independent comparison, without the program's own checksum.
    use std::io::Read;
    let (mut a, mut b) = (fs::File::open(e.src.join("big")).unwrap(), fs::File::open(e.dst.join("big")).unwrap());
    assert_eq!(b.metadata().unwrap().len(), len);
    let (mut x, mut y) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    let mut left = len;
    while left > 0 {
        let n = left.min(1 << 20) as usize;
        a.read_exact(&mut x[..n]).unwrap();
        b.read_exact(&mut y[..n]).unwrap();
        assert!(x[..n] == y[..n], "differs {left} bytes before the end");
        left -= n as u64;
    }
}

#[cfg(windows)]
#[test]
fn file_open_for_writing_is_reported_and_old_copy_kept() {
    let e = Env::new();
    put(&e.src, "doc", b"new version", T + 50);
    put(&e.dst, "doc", b"old", T);
    let plan = e.plan();
    let _open = fs::OpenOptions::new().append(true).open(e.src.join("doc")).unwrap();
    let s = run(&plan, &e.p, ALL, &Control::default()).unwrap();
    assert_eq!(s.issues.len(), 1);
    assert_eq!((s.issues[0].problem, s.issues[0].reason.clone()), (Problem::CopyFailed, Some(mirror_core::Reason::InUse)));
    assert_eq!(fs::read(e.dst.join("doc")).unwrap(), b"old");
}

/// Full verification finds a copy that went bad on the disk later.
#[test]
fn silent_damage_in_the_target_is_found() {
    let mut e = Env::new();
    let data = Rng(5).bytes(5_000_000);
    put(&e.src, "f", &data, T);
    e.sync();
    let mut bad = data.clone();
    bad[4_321_000] ^= 0x10;
    put(&e.dst, "f", &bad, T);
    e.p.verify = Verify::All;
    let s = e.sync();
    assert_eq!(s.issues.len(), 1);
    assert_eq!(s.issues[0].problem, Problem::ContentDiffers);
    // Nobody knows which side is right, so nothing is overwritten without being asked.
    e.p.compare = Compare::Content;
    let plan = e.plan();
    assert_eq!((plan.items.len(), plan.suspects.len(), plan.suspects[0].why), (0, 1, Why::Unclear));
    e.exec(&plan);
    assert_eq!(fs::read(e.dst.join("f")).unwrap(), bad);
    run(&plan, &e.p, Options { trust_source: true, ..ALL }, &Control::default()).unwrap();
    e.assert_mirror();
}

/// The program remembers checksums, so it can tell which side went bad.
#[test]
fn damaged_source_never_replaces_a_good_copy() {
    for compare in [Compare::SizeTime, Compare::Content] {
        let mut e = Env::new();
        let sums = Sums::default();
        let good = Rng(9).bytes(400_000);
        put(&e.src, "photo", &good, T);
        put(&e.src, "other", b"fine", T);
        e.sync_with(&sums, ALL);
        let mut bad = good.clone();
        bad[200_000] ^= 1;
        put(&e.src, "photo", &bad, T);

        (e.p.compare, e.p.verify) = (compare, Verify::All);
        // The first run finds it, the next ones keep saying it.
        for _ in 0..3 {
            let s = e.sync_with(&sums, ALL);
            assert_eq!(s.issues.iter().map(|i| i.problem).collect::<Vec<_>>(), [Problem::SourceDamaged]);
            assert!(!s.all_checked);
            assert_eq!(fs::read(e.dst.join("photo")).unwrap(), good);
        }
        // Not even when the copy looks outdated.
        put(&e.dst, "photo", &good, T - 1000);
        assert_eq!(e.sync_with(&sums, ALL).issues[0].problem, Problem::SourceDamaged);
        assert_eq!(fs::read(e.dst.join("photo")).unwrap(), good);
        // Putting the good version back settles it.
        put(&e.src, "photo", &good, T);
        let s = e.sync_with(&sums, ALL);
        assert_eq!((s.issues.len(), s.remaining, s.all_checked), (0, Some(0), true));
        // So does the user saying that the source is right.
        put(&e.src, "photo", &bad, T);
        e.sync_with(&sums, ALL);
        e.sync_with(&sums, Options { trust_source: true, ..ALL });
        assert_eq!(fs::read(e.dst.join("photo")).unwrap(), bad);
        assert!(e.sync_with(&sums, ALL).all_checked);
    }
}

/// The damage is noticed even when it only comes to light while copying.
#[test]
fn damage_found_while_copying_keeps_the_old_copy() {
    let e = Env::new();
    let sums = Sums::default();
    put(&e.src, "f", b"good", T);
    e.sync_with(&sums, ALL);
    put(&e.src, "f", b"baad", T);
    put(&e.dst, "f", b"touched by somebody", T + 5);
    let s = e.sync_with(&sums, ALL);
    assert_eq!((s.issues[0].problem, s.overwritten), (Problem::SourceDamaged, 0));
    assert_eq!(fs::read(e.dst.join("f")).unwrap(), b"touched by somebody");
    // An ordinary edit has another time and is copied as always.
    put(&e.src, "f", b"edit", T + 9);
    let s = e.sync_with(&sums, ALL);
    assert_eq!((s.issues.len(), s.overwritten, s.remaining), (0, 1, Some(0)));
    e.assert_mirror();
}

/// An edit between the preview and the copy is not damage.
#[test]
fn edit_after_the_preview_is_not_taken_for_damage() {
    let e = Env::new();
    let sums = Sums::default();
    put(&e.src, "f", b"one", T);
    e.sync_with(&sums, ALL);
    put(&e.dst, "f", b"longer", T);
    let ctl = Control::default();
    let plan = prepare_with(&e.p, &sums, &ctl).unwrap();
    put(&e.src, "f", b"two", T + 50);
    let s = run_with(&plan, &e.p, ALL, &sums, None, &ctl).unwrap();
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    e.assert_mirror();
}

#[test]
fn damaged_copy_is_repaired_from_the_source() {
    let mut e = Env::new();
    let sums = Sums::default();
    let good = Rng(11).bytes(300_000);
    for i in 0..30 {
        put(&e.src, &format!("f{i}"), &good, T + i);
    }
    e.sync_with(&sums, ALL);
    for i in 0..30 {
        put(&e.dst, &format!("f{i}"), &Rng(100 + i as u64).bytes(300_000), T + i);
    }
    e.p.verify = Verify::All;
    let s = e.sync_with(&sums, ALL);
    assert_eq!((s.issues.len(), s.issues[0].problem), (30, Problem::TargetDamaged));
    // Repairing needs no consent although it overwrites everything.
    let s = e.sync_with(&sums, Options { allow_mass_overwrite: false, ..ALL });
    assert_eq!((s.overwritten, s.issues.len(), s.all_checked), (30, 0, true));
    e.assert_mirror();
}

/// Files wander around both trees, change and get damaged; nothing may get lost or mixed up.
#[test]
fn random_moves_always_end_as_exact_copy() {
    for seed in 1..=10u64 {
        let mut e = Env::new();
        let mut rng = Rng(seed * 104_729);
        let sums = Sums::default();
        // Many files share their size, time and even content.
        for i in 0..40 {
            put(&e.src, &format!("d{}/f{i}", i % 4), &Rng(1 + rng.below(12)).bytes(5000), T + rng.below(3) as i64);
        }
        for round in 0..10 {
            for _ in 0..rng.below(12) {
                let root = if rng.below(5) == 0 { &e.dst } else { &e.src };
                let files: Vec<String> = tree(root).into_iter().filter(|(_, f)| f.is_some()).map(|(p, _)| p).collect();
                let Some(from) = files.get(rng.below(files.len().max(1) as u64) as usize) else { continue };
                let name = if rng.below(2) == 0 { from.rsplit('/').next().unwrap().into() } else { format!("g{}", rng.below(30)) };
                let to = root.join(format!("d{}/e{}", rng.below(5), rng.below(3))).join(name);
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::rename(root.join(from), to).unwrap();
            }
            if rng.below(4) == 0 {
                // A whole folder gets another name.
                let _ = fs::rename(e.src.join(format!("d{}", rng.below(5))), e.src.join(format!("n{seed}-{round}")));
            }
            e.p.verify = if rng.below(2) == 0 { Verify::All } else { Verify::None };
            e.p.compare = if rng.below(3) == 0 { Compare::Content } else { Compare::SizeTime };
            let before = tree(&e.src);
            e.sync_with(&sums, Options { trust_source: true, delete_first: rng.below(2) == 0, ..ALL });
            // Files swapped between names keep their size and time, so only their content tells them apart.
            if e.p.compare == Compare::SizeTime {
                e.p.compare = Compare::Content;
                e.sync_with(&Sums::default(), Options { trust_source: true, ..ALL });
            }
            let content = |t: Tree| t.into_iter().map(|(p, f)| (p, f.map(|f| f.0))).collect::<Vec<_>>();
            assert!(content(before) == content(tree(&e.dst)), "seed {seed} round {round}");
        }
    }
}

/// The source disk can no longer read a renamed file: its old copy is the last good one.
#[cfg(unix)]
#[test]
fn old_copy_survives_when_the_renamed_file_cannot_be_copied() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    put(&e.src, "old name", b"photo", T);
    put(&e.src, "other", b"something else", T);
    e.sync();
    fs::rename(e.src.join("old name"), e.src.join("new name")).unwrap();
    fs::remove_file(e.src.join("other")).unwrap();
    fs::set_permissions(e.src.join("new name"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(e.src.join("new name")).is_ok() {
        return; // the administrator can read everything
    }
    let s = run(&e.plan(), &e.p, ALL, &Control::default()).unwrap();
    assert_eq!(s.issues.iter().map(|i| i.problem).collect::<Vec<_>>(), [Problem::CopyFailed, Problem::KeptForSafety]);
    assert_eq!(s.deleted, 1);
    assert_eq!(fs::read(e.dst.join("old name")).unwrap(), b"photo");
    fs::set_permissions(e.src.join("new name"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(e.sync().issues.len(), 0);
    e.assert_mirror();
}

/// The same on every system: the file is held open by another program.
#[cfg(windows)]
#[test]
fn old_copy_survives_when_the_renamed_file_is_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let e = Env::new();
    put(&e.src, "old name", b"photo", T);
    e.sync();
    fs::rename(e.src.join("old name"), e.src.join("new name")).unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(e.src.join("new name")).unwrap();
    let s = run(&e.plan(), &e.p, ALL, &Control::default()).unwrap();
    assert_eq!(s.issues.iter().map(|i| i.problem).collect::<Vec<_>>(), [Problem::CopyFailed, Problem::KeptForSafety]);
    assert_eq!(fs::read(e.dst.join("old name")).unwrap(), b"photo");
    drop(held);
    e.sync();
    e.assert_mirror();
}
