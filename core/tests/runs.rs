//! Renamed files, consent to overwrite and the history of runs.

mod common;

use common::*;
use mirror_core::control::Control;
use mirror_core::exec::{run, Options};
use mirror_core::history::{self, Journal};
use mirror_core::sums::Sums;
use mirror_core::Error;
use std::fs;

/// Nothing is guessed: a renamed file is a new one, and the old copy goes only after it is safe.
#[test]
fn renamed_files_are_copied_and_then_deleted() {
    let e = Env::new();
    for i in 0..50 {
        put(&e.src, &format!("2024/trip/IMG_{i}.jpg"), format!("photo {i}").as_bytes(), T + i);
    }
    e.sync();
    fs::rename(e.src.join("2024/trip"), e.src.join("2024/Holiday in the mountains")).unwrap();
    let s = e.sync();
    assert_eq!((s.copied, s.deleted, s.verified, s.remaining), (50, 50, 50, Some(0)));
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
    assert_eq!((runs.len(), r.result.as_str(), r.copied, r.overwritten, r.deleted), (1, "ok", 2, 1, 2));
    let lines = history::lines(data.path(), "abc", &r.id);
    let find = |a: &str| lines.iter().find(|l| l.action.as_deref() == Some(a)).unwrap();
    assert_eq!((find("overwrite").path.as_str(), find("overwrite").size), ("changed", 2));
    assert!(lines.iter().any(|l| l.action.as_deref() == Some("delete") && l.path == "gone" && l.size == 5));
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
