#![allow(dead_code)]

use filetime::FileTime;
use mirror_core::control::Control;
use mirror_core::exec::{run, run_with, Options, Summary};
use mirror_core::plan::{prepare, prepare_with, Plan};
use mirror_core::sums::Sums;
use mirror_core::profile::{LastRun, Profile};
use std::fs;
use std::path::{Path, PathBuf};

pub const ALL: Options = Options { allow_mass_delete: true, allow_mass_overwrite: true, trust_source: false, delete_first: false };

pub struct Env {
    _tmp: tempfile::TempDir,
    pub src: PathBuf,
    pub dst: PathBuf,
    pub p: Profile,
}

impl Env {
    pub fn new() -> Env {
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
    pub fn plan(&self) -> Plan {
        prepare(&self.p, &Control::default()).unwrap_or_else(|e| panic!("{e:?}"))
    }
    pub fn exec(&self, plan: &Plan) -> Summary {
        // Whatever a test does, the source must come out untouched.
        let before = tree(&self.src);
        let s = run(plan, &self.p, ALL, &Control::default()).unwrap();
        assert!(before == tree(&self.src), "the source was modified");
        s
    }
    pub fn sync(&self) -> Summary {
        self.exec(&self.plan())
    }
    /// Like the program does it: what was read once is remembered.
    pub fn sync_with(&self, sums: &Sums, opt: Options) -> Summary {
        let before = tree(&self.src);
        let ctl = Control::default();
        let plan = prepare_with(&self.p, sums, &ctl).unwrap();
        let s = run_with(&plan, &self.p, opt, sums, None, &ctl).unwrap();
        assert!(before == tree(&self.src), "the source was modified");
        s
    }
    pub fn assert_mirror(&self) {
        assert_eq!(tree(&self.src), tree(&self.dst));
    }
}

pub fn put(root: &Path, rel: &str, data: &[u8], time: i64) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, data).unwrap();
    filetime::set_file_mtime(&p, FileTime::from_unix_time(time, 0)).unwrap();
}

pub type Tree = Vec<(String, Option<(Vec<u8>, i64)>)>;

pub fn tree(root: &Path) -> Tree {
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
    // The canonical form also reaches long paths and names ending with a dot on Windows.
    let root = &fs::canonicalize(root).unwrap();
    let mut v = Vec::new();
    walk(root, root, &mut v);
    v.sort();
    v
}

pub const T: i64 = 1_700_000_000;
