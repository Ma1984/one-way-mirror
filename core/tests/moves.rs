//! Files that only changed their place are moved in the target instead of being copied again.

mod common;

use common::*;
use mirror_core::control::Control;
use mirror_core::exec::{run, Options};
use mirror_core::history::{self, Journal};
use mirror_core::plan::Action;
use mirror_core::sums::Sums;
use mirror_core::{Error, Problem};
use std::fs;

fn actions(e: &Env) -> Vec<(Action, String)> {
    let mut v: Vec<_> = e.plan().items.iter().map(|i| (i.action, i.rel.to_string_lossy().replace('\\', "/"))).collect();
    v.sort_by_key(|i| i.1.clone());
    v
}

#[test]
fn renamed_folder_is_moved_without_copying() {
    let mut e = Env::new();
    for i in 0..50 {
        put(&e.src, &format!("2024/trip/IMG_{i}.jpg"), format!("photo {i}").as_bytes(), T + i);
    }
    put(&e.src, "2024/note", b"stays", T);
    e.sync();
    fs::rename(e.src.join("2024/trip"), e.src.join("2024/Holiday in the mountains")).unwrap();
    // Works on the very first run of a profile as well, and is no reason for a warning.
    e.p.last_run = None;
    let plan = e.plan();
    assert_eq!((plan.stats.moved_files, plan.stats.new_files, plan.stats.delete_files, plan.mass_delete), (50, 0, 0, false));
    assert!(plan.space_needed < 10_000);
    let s = e.exec(&plan);
    assert_eq!((s.moved, s.copied, s.deleted, s.bytes, s.remaining), (50, 0, 0, 0, Some(0)));
    e.assert_mirror();
}

#[test]
fn renamed_file_is_moved_only_when_the_content_agrees() {
    let e = Env::new();
    put(&e.dst, "a", b"same", T);
    put(&e.dst, "b", b"diff", T + 100);
    put(&e.src, "sub/A2", b"same", T);
    put(&e.src, "sub/B2", b"DIFF", T + 100);
    let s = e.sync();
    assert_eq!((s.moved, s.copied, s.deleted), (1, 1, 1));
    e.assert_mirror();
}

#[test]
fn one_copy_is_never_used_twice() {
    let e = Env::new();
    put(&e.dst, "old", b"same", T);
    for n in ["x", "y", "z/old"] {
        put(&e.src, n, b"same", T);
    }
    let s = e.sync();
    assert_eq!((s.moved, s.copied), (1, 2));
    e.assert_mirror();
}

#[test]
fn empty_files_and_other_times_are_not_moves() {
    let e = Env::new();
    put(&e.dst, "empty", b"", T);
    put(&e.dst, "dated", b"text", T);
    put(&e.src, "new empty", b"", T);
    put(&e.src, "d/dated", b"text", T + 3600);
    assert!(actions(&e).iter().all(|a| a.0 != Action::Move));
    e.sync();
    e.assert_mirror();
}

/// Whatever happens between the preview and the run, the move turns into something safe.
#[test]
fn moves_check_everything_again() {
    let setup = || {
        let e = Env::new();
        put(&e.dst, "a/f", b"photo", T);
        put(&e.src, "b/f", b"photo", T);
        let plan = e.plan();
        assert_eq!(plan.stats.moved_files, 1);
        (e, plan)
    };
    // The copy was changed: it stays, the source is copied.
    let (e, plan) = setup();
    put(&e.dst, "a/f", b"other", T + 7);
    let s = e.exec(&plan);
    assert_eq!((s.moved, s.copied, s.deleted), (0, 1, 0));
    // The file, and its folder that is not empty because of it.
    assert_eq!(s.issues.iter().map(|i| i.problem).collect::<Vec<_>>(), [Problem::ChangedSincePreview, Problem::DeleteFailed]);
    assert_eq!(fs::read(e.dst.join("a/f")).unwrap(), b"other");
    assert_eq!(fs::read(e.dst.join("b/f")).unwrap(), b"photo");
    // The old place is in the source again: both files are wanted.
    let (e, plan) = setup();
    put(&e.src, "a/f", b"photo", T);
    e.exec(&plan);
    e.assert_mirror();
    // The source changed: its new version is copied.
    let (e, plan) = setup();
    put(&e.src, "b/f", b"edited", T + 9);
    e.exec(&plan);
    e.assert_mirror();
    // The copy disappeared.
    let (e, plan) = setup();
    fs::remove_file(e.dst.join("a/f")).unwrap();
    let s = e.exec(&plan);
    assert_eq!((s.copied, s.remaining), (1, Some(0)));
    e.assert_mirror();
}

#[test]
fn deleting_first_does_not_lose_moved_files() {
    let e = Env::new();
    put(&e.dst, "old/deep/f", b"photo", T);
    put(&e.dst, "old/junk", b"junk", T);
    put(&e.src, "new/deep/f", b"photo", T);
    let s = run(&e.plan(), &e.p, Options { delete_first: true, ..ALL }, &Control::default()).unwrap();
    assert_eq!((s.moved, s.copied, s.deleted, s.issues.len()), (1, 0, 1, 0));
    e.assert_mirror();
}

#[test]
fn mass_overwrite_needs_consent() {
    let e = Env::new();
    for i in 0..40 {
        put(&e.src, &format!("f{i}"), b"good photo", T);
    }
    e.sync();
    for i in 0..9 {
        put(&e.src, &format!("f{i}"), b"edited", T + 60);
    }
    assert!(!e.plan().mass_overwrite);
    for i in 0..40 {
        put(&e.src, &format!("f{i}"), b"encrypted by a virus", T + 90);
    }
    let plan = e.plan();
    assert!(plan.mass_overwrite && !plan.mass_delete);
    let r = run(&plan, &e.p, Options { allow_mass_overwrite: false, ..ALL }, &Control::default());
    assert!(matches!(r, Err(Error::MassOverwriteNotConfirmed)));
    assert_eq!(fs::read(e.dst.join("f0")).unwrap(), b"good photo");
    e.exec(&plan);
    e.assert_mirror();
}

#[test]
fn history_tells_what_was_done() {
    let e = Env::new();
    let data = tempfile::tempdir().unwrap();
    put(&e.dst, "gone", b"12345", T);
    put(&e.dst, "a/moved", b"photo", T);
    put(&e.dst, "changed", b"1", T);
    put(&e.src, "b/moved", b"photo", T);
    put(&e.src, "changed", b"22", T);
    put(&e.src, "quote \u{159}; x", b"333", T);
    let plan = e.plan();
    let j = Journal::start(data.path(), "abc", &plan.source, &plan.target).unwrap();
    let s = mirror_core::exec::run_with(&plan, &e.p, ALL, &Sums::default(), Some(&j), &Control::default()).unwrap();
    // Until the run is finished it counts as interrupted.
    assert_eq!(history::list(data.path(), "abc")[0].result, "interrupted");
    j.finish(&s, history::result(s.remaining, &s.issues));

    let runs = history::list(data.path(), "abc");
    let r = &runs[0];
    assert_eq!((runs.len(), r.result.as_str(), r.copied, r.moved, r.overwritten, r.deleted), (1, "ok", 1, 1, 1, 1));
    let lines = history::lines(data.path(), "abc", &r.id);
    let find = |a: &str| lines.iter().find(|l| l.action.as_deref() == Some(a)).unwrap();
    assert_eq!((find("delete").path.as_str(), find("delete").size), ("gone", 5));
    assert_eq!(find("move").from.as_ref().unwrap().replace('\\', "/"), "a/moved");
    assert!(history::lines(data.path(), "abc", "../../x").is_empty());

    let file = data.path().join("list.csv");
    history::export(&lines, ["What", "File", "From", "Bytes"], |l| l.action.clone().unwrap_or_default(), &file).unwrap();
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("\"copy\";\"quote \u{159}; x\";\"\";3\r\n"), "{text}");
    history::forget(data.path(), "../abc");
    assert_eq!(history::list(data.path(), "abc").len(), 1);
    history::forget(data.path(), "abc");
    assert!(history::list(data.path(), "abc").is_empty());
}

/// Many files of the same size and time, as from a burst of small exports: each is read only once.
#[test]
fn thousands_of_lookalikes_find_their_place() {
    let e = Env::new();
    for i in 0..3000 {
        put(&e.dst, &format!("d{}/a{i}", i % 10), format!("{i:06}").as_bytes(), T);
        put(&e.src, &format!("e{}/b{}", i % 7, 5000 - i), format!("{i:06}").as_bytes(), T);
    }
    let started = std::time::Instant::now();
    let plan = e.plan();
    assert_eq!((plan.stats.moved_files, plan.stats.new_files, plan.stats.delete_files), (3000, 0, 0));
    assert!(started.elapsed().as_secs() < 20);
    e.exec(&plan);
    e.assert_mirror();
}
