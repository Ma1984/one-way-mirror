//! Checksums of files as they were when they were last read. They tell which side is damaged
//! when two files differ although nothing was supposed to change.

use crate::scan::mtime_ms;
use blake3::Hash;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Times this close count as the same. FAT stores even seconds only, and some cloud services
/// drop the fractions of a second when they synchronize a file, on one side but not on the other.
pub const SAME_TIME_MS: i64 = 2000;

#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub size: u64,
    /// Modification time in the source, in milliseconds.
    pub mtime: i64,
    /// `None`: the two sides differed and nobody knows which one is right.
    pub hash: Option<Hash>,
    /// The two sides were found to differ; the next comparison has to look at the content.
    pub doubt: bool,
}

/// What a difference between files of the same size and time means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Same,
    /// The source is as it was, so the copy went bad.
    TargetDamaged,
    /// The source is not what it was, although its size and time are.
    SourceDamaged,
    Unclear,
}

/// Shared by the threads of a run.
#[derive(Default)]
pub struct Sums(Mutex<HashMap<String, Known>>);

/// Names that are not valid text are not remembered.
fn key(rel: &Path) -> Option<String> {
    rel.to_str().map(|s| if cfg!(windows) { s.replace('\\', "/") } else { s.to_string() })
}

impl Sums {
    /// A missing or damaged file only means that less is known.
    pub fn load(path: &Path) -> Sums {
        let mut map = HashMap::new();
        if let Ok(f) = fs::File::open(path) {
            for line in io::BufReader::new(f).split(b'\n').map_while(Result::ok) {
                let Ok((rel, size, mtime, hash, doubt)) = serde_json::from_slice::<(String, u64, i64, Option<String>, bool)>(&line) else { continue };
                let hash = match hash.map(Hash::from_hex) {
                    Some(Err(_)) => continue,
                    h => h.and_then(Result::ok),
                };
                map.insert(rel, Known { size, mtime, hash, doubt });
            }
        }
        Sums(Mutex::new(map))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("new");
        let mut f = io::BufWriter::new(fs::File::create(&tmp)?);
        for (rel, k) in self.0.lock().unwrap().iter() {
            serde_json::to_writer(&mut f, &(rel, k.size, k.mtime, k.hash.map(|h| h.to_hex().to_string()), k.doubt))?;
            f.write_all(b"\n")?;
        }
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        fs::rename(&tmp, path)
    }

    /// What is known about exactly this version of a source file.
    pub fn get(&self, rel: &Path, size: u64, mtime: i64) -> Option<Known> {
        let map = self.0.lock().unwrap();
        map.get(&key(rel)?).filter(|k| k.size == size && (k.mtime - mtime).abs() <= SAME_TIME_MS).cloned()
    }

    pub fn put(&self, rel: &Path, size: u64, mtime: i64, hash: Hash) {
        if let Some(k) = key(rel) {
            self.0.lock().unwrap().insert(k, Known { size, mtime, hash: Some(hash), doubt: false });
        }
    }

    /// The sides differ: the next comparison looks at this file again. The checksum stays.
    pub fn doubt(&self, rel: &Path, size: u64, mtime: i64) {
        let hash = self.get(rel, size, mtime).and_then(|k| k.hash);
        if let Some(k) = key(rel) {
            self.0.lock().unwrap().insert(k, Known { size, mtime, hash, doubt: true });
        }
    }

    pub fn moved(&self, from: &Path, to: &Path, size: u64, mtime: i64) {
        let (Some(from), Some(to)) = (key(from), key(to)) else { return };
        let mut map = self.0.lock().unwrap();
        let old = map.remove(&from).filter(|k| k.size == size);
        if let (Some(old), false) = (old, map.get(&to).is_some_and(|k| k.size == size && (k.mtime - mtime).abs() <= SAME_TIME_MS)) {
            map.insert(to, Known { mtime, ..old });
        }
    }

    pub fn keep_only<'a>(&self, files: impl Iterator<Item = &'a Path>) {
        let wanted: HashSet<String> = files.filter_map(key).collect();
        self.0.lock().unwrap().retain(|k, _| wanted.contains(k));
    }

    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn judge(&self, rel: &Path, size: u64, mtime: i64, source: Hash, target: Hash) -> Verdict {
        if source == target {
            return Verdict::Same;
        }
        match self.get(rel, size, mtime).and_then(|k| k.hash) {
            Some(h) if h == source => Verdict::TargetDamaged,
            Some(_) => Verdict::SourceDamaged,
            None => Verdict::Unclear,
        }
    }
}

/// Size and time of a file, the way they are remembered.
pub fn stamp(path: &Path) -> io::Result<(u64, i64)> {
    fs::metadata(path).map(|m| (m.len(), mtime_ms(&m)))
}

pub fn file_name(dir: &Path, profile: &str) -> PathBuf {
    dir.join("checksums").join(format!("{profile}.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_judges() {
        let d = tempfile::tempdir().unwrap();
        let file = file_name(d.path(), "p");
        let (a, b, rel) = (blake3::hash(b"a"), blake3::hash(b"b"), Path::new("x/ř \"1\"\n.jpg"));
        let s = Sums::load(&file);
        assert_eq!(s.judge(rel, 1, 5, a, b), Verdict::Unclear);
        s.put(rel, 1, 5, a);
        s.doubt(Path::new("y"), 2, 6);
        s.save(&file).unwrap();
        // A line cut short by a crash does not spoil the others.
        fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(b"[\"z\",1,").unwrap();
        let s = Sums::load(&file);
        assert_eq!(s.len(), 2);
        assert_eq!((s.judge(rel, 1, 5, a, a), s.judge(rel, 1, 5, a, b), s.judge(rel, 1, 5, b, a)), (Verdict::Same, Verdict::TargetDamaged, Verdict::SourceDamaged));
        // A new version of the file is not compared with the old one.
        assert_eq!(s.judge(rel, 1, 2006, b, a), Verdict::Unclear);
        // Only the fraction of a second got lost.
        assert_eq!(s.judge(rel, 1, 905, b, a), Verdict::SourceDamaged);
        assert!(s.get(Path::new("y"), 2, 6).is_some_and(|k| k.doubt && k.hash.is_none()));
        s.moved(rel, Path::new("new"), 1, 7);
        assert_eq!(s.get(Path::new("new"), 1, 7).unwrap().hash, Some(a));
        s.keep_only([Path::new("new")].into_iter());
        assert_eq!(s.len(), 1);
    }
}
