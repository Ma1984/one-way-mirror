//! What each run did. Kept with the data of the program, never in the target.

use crate::plan::Action;
use crate::volume::shown;
use crate::Issue;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Older runs are forgotten.
const KEEP: usize = 200;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub id: String,
    /// Unix time in seconds.
    pub at: u64,
    pub source: String,
    pub target: String,
    /// "ok", "issues", "incomplete" or "interrupted" when the program ended in the middle.
    pub result: String,
    pub copied: u64,
    pub moved: u64,
    pub overwritten: u64,
    pub deleted: u64,
    pub verified: u64,
    pub bytes: u64,
    pub seconds: u64,
    pub issue_count: usize,
}

/// One line of the log: something that was done, or a problem.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub action: Option<String>,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub from: Option<String>,
    #[serde(default)]
    pub size: u64,
    /// `Issue` as the UI knows it.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub issue: Option<serde_json::Value>,
}

/// Written while the run goes on, so that a crash leaves a trace of what was done.
pub struct Journal {
    dir: PathBuf,
    log: Mutex<BufWriter<File>>,
    pub record: Record,
}

fn folder(data: &Path, profile: &str) -> PathBuf {
    data.join("history").join(profile)
}

fn write(path: &Path, r: &Record) -> io::Result<()> {
    let tmp = path.with_extension("new");
    fs::write(&tmp, serde_json::to_vec(r)?)?;
    fs::rename(&tmp, path)
}

impl Journal {
    pub fn start(data: &Path, profile: &str, source: &Path, target: &Path) -> io::Result<Journal> {
        let dir = folder(data, profile);
        fs::create_dir_all(&dir)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let record = Record { id: now.as_millis().to_string(), at: now.as_secs(), source: shown(source), target: shown(target), result: "interrupted".into(), ..Default::default() };
        for old in list(data, profile).into_iter().skip(KEEP - 1) {
            let _ = fs::remove_file(dir.join(old.id.clone() + ".json"));
            let _ = fs::remove_file(dir.join(old.id + ".log"));
        }
        let log = Mutex::new(BufWriter::new(File::create(dir.join(format!("{}.log", record.id)))?));
        write(&dir.join(format!("{}.json", record.id)), &record)?;
        Ok(Journal { dir, log, record })
    }

    fn line(&self, l: &Line) {
        // A full system disk must not stop a backup.
        let mut f = self.log.lock().unwrap();
        let _ = serde_json::to_writer(&mut *f, l).map_err(io::Error::from).and_then(|_| f.write_all(b"\n")).and_then(|_| f.flush());
    }

    pub fn done(&self, action: Action, path: &Path, from: Option<&Path>, size: u64) {
        let action = serde_json::to_value(action).ok().and_then(|v| v.as_str().map(String::from));
        self.line(&Line { action, path: path.to_string_lossy().into(), from: from.map(|f| f.to_string_lossy().into()), size, issue: None });
    }

    pub fn finish(self, s: &crate::exec::Summary, result: &str) {
        for i in &s.issues {
            self.line(&Line { action: None, path: i.path.clone(), from: None, size: 0, issue: serde_json::to_value(i).ok() });
        }
        let r = Record {
            result: result.into(), copied: s.copied, moved: s.moved, overwritten: s.overwritten, deleted: s.deleted, verified: s.verified,
            bytes: s.bytes, seconds: s.seconds, issue_count: s.issues.len(), ..self.record.clone()
        };
        let _ = write(&self.dir.join(format!("{}.json", r.id)), &r);
    }

    /// The run was refused before it did anything.
    pub fn discard(self) {
        for ext in ["json", "log"] {
            let _ = fs::remove_file(self.dir.join(format!("{}.{ext}", self.record.id)));
        }
    }
}

/// All runs of a profile, the latest first.
pub fn list(data: &Path, profile: &str) -> Vec<Record> {
    let mut all: Vec<Record> = fs::read_dir(folder(data, profile))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok())
        .collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.id.parse::<u128>().unwrap_or_default()));
    all
}

/// `run` comes from the UI and must not lead anywhere else.
pub fn lines(data: &Path, profile: &str, run: &str) -> Vec<Line> {
    if run.is_empty() || !run.bytes().all(|b| b.is_ascii_digit()) {
        return vec![];
    }
    let Ok(f) = File::open(folder(data, profile).join(format!("{run}.log"))) else { return vec![] };
    BufReader::new(f).split(b'\n').map_while(Result::ok).filter_map(|l| serde_json::from_slice(&l).ok()).collect()
}

pub fn forget(data: &Path, profile: &str) {
    if !profile.is_empty() && profile.bytes().all(|b| b.is_ascii_alphanumeric()) {
        let _ = fs::remove_dir_all(folder(data, profile));
        let _ = fs::remove_file(crate::sums::file_name(data, profile));
    }
}

/// A table for a spreadsheet. `text` turns a line into its first column; the core has no sentences.
pub fn export(lines: &[Line], head: [&str; 4], text: impl Fn(&Line) -> String, to: &Path) -> io::Result<()> {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut f = BufWriter::new(File::create(to)?);
    // The mark at the beginning makes Excel read accents right.
    f.write_all("\u{feff}".as_bytes())?;
    writeln!(f, "{}\r", head.map(quote).join(";"))?;
    for l in lines {
        writeln!(f, "{};{};{};{}\r", quote(&text(l)), quote(&l.path), quote(l.from.as_deref().unwrap_or_default()), l.size)?;
    }
    f.flush()
}

/// How a run ended, in one word.
pub fn result(remaining: Option<u64>, issues: &[Issue]) -> &'static str {
    match (remaining, issues.is_empty()) {
        (Some(0), true) => "ok",
        (Some(_), _) => "issues",
        (None, _) => "incomplete",
    }
}
