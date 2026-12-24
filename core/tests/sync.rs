use filetime::FileTime;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use mirror_core::control::Control;
use mirror_core::exec::{run, Options, Summary};
use mirror_core::plan::{prepare, Action, Plan, Why};
use mirror_core::profile::{Compare, LastRun, Profile, Store, Verify};
use mirror_core::volume::Binding;
use mirror_core::{Error, Problem};

struct Env {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    dst: PathBuf,
    p: Profile,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("source"), tmp.path().join("target with space"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        let p = Profile {
            source: src.to_str().unwrap().into(),
            target: dst.to_str().unwrap().into(),
            last_run: Some(LastRun::default()),
            ..Default::default()
        };
        Env { _tmp: tmp, src, dst, p }
    }
    fn plan(&self) -> Plan {
        prepare(&self.p, &Control::default()).unwrap_or_else(|e| panic!("{e:?}"))
    }
    fn exec(&self, plan: &Plan) -> Summary {
        run(plan, &self.p, Options { allow_mass_delete: true, delete_first: false }, &Control::default()).unwrap()
    }
    fn sync(&self) -> Summary {
        self.exec(&self.plan())
    }
    fn assert_mirror(&self) {
        assert_eq!(tree(&self.src), tree(&self.dst));
    }
}

fn put(root: &Path, rel: &str, data: &[u8], time: i64) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, data).unwrap();
    filetime::set_file_mtime(&p, FileTime::from_unix_time(time, 0)).unwrap();
}

type Tree = Vec<(String, Option<(Vec<u8>, i64)>)>;

fn tree(root: &Path) -> Tree {
    fn walk(root: &Path, dir: &Path, out: &mut Tree) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                out.push((rel, None));
                walk(root, &p, out);
            } else {
                let t = FileTime::from_last_modification_time(&fs::metadata(&p).unwrap()).unix_seconds();
                out.push((rel, Some((fs::read(&p).unwrap(), t))));
            }
        }
    }
    let mut v = Vec::new();
    walk(root, root, &mut v);
    v.sort();
    v
}

const T: i64 = 1_700_000_000;

#[test]
fn full_cycle_ends_as_mirror() {
    let e = Env::new();
    put(&e.src, "a.txt", b"new", T);
    put(&e.src, "Příliš žluťoučký/kůň úpěl.txt", b"diacritics", T);
    put(&e.src, "d/e/e/p.bin", &vec![7u8; 3_000_001], T + 5);
    put(&e.src, "empty", b"", T);
    fs::create_dir_all(e.src.join("empty folder/x")).unwrap();
    put(&e.dst, "a.txt", b"old and longer", T - 100);
    put(&e.dst, "extra/deep/x.txt", b"gone", T);
    let s = e.sync();
    assert_eq!((s.copied, s.overwritten, s.deleted, s.verified), (3, 1, 1, 4));
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    assert_eq!(s.remaining, Some(0));
    e.assert_mirror();
    // Nothing left to do the second time.
    let again = e.plan();
    assert!(again.items.is_empty());
    assert_eq!(again.stats.same_files, 4);
}

#[test]
fn many_files_in_parallel() {
    let mut e = Env::new();
    for i in 0..400 {
        put(&e.src, &format!("d{}/f{i}.dat", i % 13), format!("content {i}").repeat(i).as_bytes(), T + i as i64 * 10);
    }
    put(&e.src, "large.bin", &vec![3u8; 40 << 20], T);
    e.p.parallel = Some(8);
    let s = e.sync();
    assert_eq!((s.copied, s.verified, s.remaining), (401, 401, Some(0)));
    e.assert_mirror();
}

#[test]
fn preview_writes_nothing() {
    let e = Env::new();
    put(&e.src, "a", b"1", T);
    put(&e.dst, "b", b"2", T);
    let before = tree(&e.dst);
    e.plan();
    assert_eq!(tree(&e.dst), before);
}

#[test]
fn empty_source_never_wipes_target() {
    let e = Env::new();
    fs::create_dir(e.src.join("just a folder")).unwrap();
    put(&e.dst, "important.txt", b"x", T);
    assert!(matches!(prepare(&e.p, &Control::default()), Err(Error::EmptySource)));
}

#[test]
fn missing_source_is_an_error() {
    let e = Env::new();
    put(&e.dst, "important.txt", b"x", T);
    fs::remove_dir(&e.src).unwrap();
    assert!(prepare(&e.p, &Control::default()).is_err());
}

#[test]
fn source_lost_after_preview_deletes_nothing() {
    let e = Env::new();
    put(&e.src, "a", b"1", T);
    put(&e.dst, "a", b"1", T);
    put(&e.dst, "b", b"2", T);
    let plan = e.plan();
    fs::rename(&e.src, e.src.with_file_name("unplugged")).unwrap();
    // The run either refuses to start or stops right away.
    if let Ok(s) = run(&plan, &e.p, Options { allow_mass_delete: true, delete_first: true }, &Control::default()) {
        assert!(s.stopped.is_some());
        assert_eq!(s.deleted, 0);
    }
    assert!(e.dst.join("a").exists() && e.dst.join("b").exists());
}

#[test]
fn changes_after_preview_are_respected() {
    let e = Env::new();
    put(&e.src, "stays", b"1", T);
    put(&e.dst, "came back", b"1", T);
    put(&e.dst, "changed", b"1", T);
    let plan = e.plan();
    put(&e.src, "came back", b"1", T);
    put(&e.dst, "changed", b"work in progress", T + 50);
    let s = e.exec(&plan);
    assert_eq!(s.deleted, 0);
    assert_eq!(s.issues.len(), 2);
    assert!(e.dst.join("came back").exists());
    assert_eq!(fs::read(e.dst.join("changed")).unwrap(), b"work in progress");
    assert_eq!(s.remaining, Some(1));
}

#[test]
fn mass_delete_needs_consent() {
    let mut e = Env::new();
    put(&e.src, "f0", b"x", T);
    for i in 0..20 {
        put(&e.dst, &format!("f{i}"), b"x", T);
    }
    let plan = e.plan();
    assert!(plan.mass_delete);
    assert!(run(&plan, &e.p, Options::default(), &Control::default()).is_err());
    assert_eq!(tree(&e.dst).len(), 20);
    // On a profile's first run a single deletion is enough.
    for i in 2..20 {
        put(&e.src, &format!("f{i}"), b"x", T);
    }
    assert!(!e.plan().mass_delete);
    e.p.last_run = None;
    assert!(e.plan().mass_delete);
}

#[test]
fn file_and_folder_swap_places() {
    let e = Env::new();
    put(&e.src, "x/inside.txt", b"1", T);
    put(&e.src, "y", b"now a file", T);
    put(&e.dst, "x", b"was a file", T);
    put(&e.dst, "y/a/b.txt", b"was a folder", T);
    let s = e.sync();
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    assert_eq!(s.remaining, Some(0));
    e.assert_mirror();
}

#[test]
fn excluded_files_are_left_alone_on_both_sides() {
    let mut e = Env::new();
    e.p.excludes = vec!["*.tmp".into(), "cache/".into()];
    put(&e.src, "a.txt", b"1", T);
    put(&e.src, "b.tmp", b"1", T);
    put(&e.src, "Thumbs.db", b"1", T);
    put(&e.src, "cache/z", b"1", T);
    put(&e.dst, "old/c.tmp", b"stays", T);
    put(&e.dst, "old/d.txt", b"gone", T);
    put(&e.dst, "System Volume Information/x", b"system", T);
    let s = e.sync();
    assert_eq!((s.copied, s.deleted, s.remaining), (1, 1, Some(0)));
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    let names: Vec<_> = tree(&e.dst).into_iter().map(|x| x.0).collect();
    assert_eq!(names, ["System Volume Information", "System Volume Information/x", "a.txt", "old", "old/c.tmp"]);
}

#[test]
fn leftovers_of_interrupted_run_are_cleaned() {
    let mut e = Env::new();
    e.p.excludes = vec![".*".into()];
    put(&e.src, "a", b"1", T);
    put(&e.dst, ".owm-99-1.partial", b"half", T);
    e.sync();
    e.assert_mirror();
}

#[test]
fn time_and_content_comparison() {
    let mut e = Env::new();
    put(&e.src, "same time", b"AAAA", T);
    put(&e.dst, "same time", b"BBBB", T);
    put(&e.src, "fat", b"1", T);
    put(&e.dst, "fat", b"1", T + 2);
    put(&e.src, "newer in target", b"1", T);
    put(&e.dst, "newer in target", b"2", T + 60);
    let p = e.plan();
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.items[0].why, Why::TargetNewer);

    // Both full verification and content comparison reveal the hidden difference.
    e.p.verify = Verify::All;
    let s = e.sync();
    assert_eq!(s.issues.len(), 1);
    assert_eq!(s.issues[0].path, "same time");
    assert_eq!(s.issues[0].problem, Problem::ContentDiffers);
    e.p.compare = Compare::Content;
    let s = e.sync();
    assert_eq!((s.overwritten, s.remaining), (1, Some(0)));
    assert_eq!(fs::read(e.dst.join("same time")).unwrap(), b"AAAA");
}

#[test]
fn overlapping_folders_are_refused() {
    let mut e = Env::new();
    put(&e.src, "in/a", b"1", T);
    let src = e.p.source.clone();
    for (s, t) in [
        (src.clone(), src.clone()),
        (src.clone(), e.src.join("in").to_str().unwrap().to_string()),
        (src.clone(), e.src.join("new").to_str().unwrap().to_string()),
        (e.src.join("in").to_str().unwrap().to_string(), src.clone()),
    ] {
        e.p.source = s;
        e.p.target = t;
        assert!(prepare(&e.p, &Control::default()).is_err());
    }
}

#[test]
fn target_folder_is_created_but_not_its_parents() {
    let mut e = Env::new();
    put(&e.src, "a", b"1", T);
    e.p.target = e.dst.join("new").to_str().unwrap().into();
    let s = e.sync();
    assert_eq!(s.remaining, Some(0));
    assert_eq!(fs::read(e.dst.join("new/a")).unwrap(), b"1");
    e.p.target = e.dst.join("missing/deeper").to_str().unwrap().into();
    assert!(prepare(&e.p, &Control::default()).is_err());
}

#[test]
fn wrong_disk_is_refused() {
    let mut e = Env::new();
    put(&e.src, "a", b"1", T);
    e.p.target_disk = Some(Binding { id: "other".into(), label: "Backup".into(), rel: "x".into() });
    assert!(matches!(prepare(&e.p, &Control::default()), Err(Error::WrongDisk { .. })));
}

#[test]
fn cancel_leaves_no_partial_files() {
    let e = Env::new();
    put(&e.src, "large", &vec![1u8; 300 << 20], T);
    put(&e.dst, "extra", b"1", T);
    let plan = e.plan();
    let ctl = Arc::new(Control::default());
    let c = ctl.clone();
    let t = std::thread::spawn(move || {
        while c.progress().bytes_done < 5 << 20 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        c.cancel();
    });
    let s = run(&plan, &e.p, Options::default(), &ctl).unwrap();
    t.join().unwrap();
    assert!(s.cancelled && s.remaining.is_none());
    assert_eq!(tree(&e.dst).len(), 1);
}

#[test]
fn readonly_files_are_replaced_and_deleted() {
    let e = Env::new();
    put(&e.src, "a", b"new content", T);
    put(&e.dst, "a", b"1", T);
    put(&e.dst, "b", b"1", T);
    for f in ["a", "b"] {
        let mut m = fs::metadata(e.dst.join(f)).unwrap().permissions();
        m.set_readonly(true);
        fs::set_permissions(e.dst.join(f), m).unwrap();
    }
    let s = e.sync();
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    e.assert_mirror();
}

#[test]
fn profiles_survive_restart() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(&d.path().join("new"));
    assert!(store.load().unwrap().is_empty());
    let p = Profile { name: "Photos".into(), parallel: Some(3), ..Default::default() };
    store.save(std::slice::from_ref(&p)).unwrap();
    store.save(&[p.clone(), p]).unwrap();
    let l = store.load().unwrap();
    assert_eq!((l.len(), l[0].name.as_str(), l[0].parallel), (2, "Photos", Some(3)));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn case_only_rename_keeps_the_file() {
    let e = Env::new();
    put(&e.src, "photo/image.jpg", b"new", T);
    put(&e.dst, "PHOTO/Image.JPG", b"1", T);
    let p = e.plan();
    assert_eq!(p.items.iter().filter(|i| i.action == Action::Rename).count(), 2);
    assert_eq!(p.stats.delete_files, 0);
    let s = e.exec(&p);
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    e.assert_mirror();
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[cfg(target_os = "linux")]
    #[test]
    fn case_matters_on_linux_disks() {
        let e = Env::new();
        put(&e.src, "a", b"1", T);
        put(&e.dst, "A", b"1", T);
        assert_eq!(e.plan().items.iter().filter(|i| i.action == Action::Delete).count(), 1);
        e.sync();
        e.assert_mirror();
    }

    #[test]
    fn links_are_never_followed() {
        let e = Env::new();
        let outside = e.src.with_file_name("elsewhere");
        put(&outside, "foreign.txt", b"hands off", T);
        put(&e.src, "a", b"1", T);
        put(&e.src, "folder/b", b"1", T);
        symlink(&outside, e.src.join("link")).unwrap();
        put(&e.dst, "link/earlier", b"stays", T);
        symlink(&outside, e.dst.join("extra")).unwrap();
        // A link in the target where the source has a real folder: must not be written through.
        symlink(&outside, e.dst.join("folder")).unwrap();
        let s = e.sync();
        assert_eq!(s.issues.len(), 1);
        assert_eq!(s.remaining, Some(0));
        assert_eq!(tree(&outside).len(), 1);
        assert!(e.dst.join("link/earlier").exists());
        assert!(e.dst.join("extra").symlink_metadata().is_err());
        assert!(!e.dst.join("folder").symlink_metadata().unwrap().is_symlink());
    }

    /// An unreadable source folder must not look like a deleted one. (Root bypasses permissions, so the test proves nothing there.)
    #[test]
    fn unreadable_source_folder_protects_target() {
        let e = Env::new();
        put(&e.src, "a", b"1", T);
        put(&e.src, "secret/x", b"1", T);
        put(&e.dst, "secret/x", b"1", T);
        put(&e.dst, "secret/y", b"1", T);
        fs::set_permissions(e.src.join("secret"), fs::Permissions::from_mode(0o0)).unwrap();
        let root = fs::read_dir(e.src.join("secret")).is_ok();
        let s = e.sync();
        fs::set_permissions(e.src.join("secret"), fs::Permissions::from_mode(0o755)).unwrap();
        if root {
            eprintln!("SKIPPED: running as root");
            return;
        }
        assert_eq!(s.deleted, 0);
        assert_eq!(s.issues.len(), 1);
        assert!(e.dst.join("secret/y").exists());
    }

    /// Only runs with a FAT disk mounted: MIRROR_FAT=/mnt/fat
    #[test]
    fn fat_disk() {
        let Ok(fat) = std::env::var("MIRROR_FAT") else { return };
        let mut e = Env::new();
        let dst = Path::new(&fat).join("t");
        fs::create_dir_all(&dst).unwrap();
        e.dst = dst.clone();
        e.p.target = dst.to_str().unwrap().into();
        put(&e.src, "photo/image.jpg", b"new", T + 1);
        put(&e.src, "twice.txt", b"1", T);
        put(&e.src, "Twice.txt", b"2", T);
        put(&e.dst, "PHOTO/Image.JPG", b"1", T);
        let big = fs::File::create(e.src.join("huge.bin")).unwrap();
        big.set_len(5 << 30).unwrap();
        let p = e.plan();
        assert_eq!(p.stats.delete_files, 0);
        assert_eq!(p.issues.len(), 2, "{:?}", p.issues);
        let s = e.exec(&p);
        assert_eq!((s.issues.len(), s.remaining), (2, Some(0)), "{:?}", s.issues);
        assert_eq!(fs::read(dst.join("photo/image.jpg")).unwrap(), b"new");
        let names: Vec<_> = fs::read_dir(&dst).unwrap().map(|x| x.unwrap().file_name()).collect();
        assert!(names.contains(&"photo".into()), "{names:?}");
        assert!(e.plan().items.is_empty());
    }
}
