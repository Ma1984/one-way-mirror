use crate::volume::Binding;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Compare {
    #[default]
    SizeTime,
    Content,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verify {
    None,
    #[default]
    Copied,
    All,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastRun {
    /// Unix time in seconds.
    pub at: u64,
    /// "ok", "issues" or "incomplete"
    pub result: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub source: String,
    pub target: String,
    pub source_disk: Option<Binding>,
    pub target_disk: Option<Binding>,
    pub compare: Compare,
    pub verify: Verify,
    pub skip_system: bool,
    pub excludes: Vec<String>,
    /// Files copied at once; `None` = decided by the disks.
    pub parallel: Option<usize>,
    pub last_run: Option<LastRun>,
    /// When the content of all files was last checked, Unix time in seconds.
    pub checked: Option<u64>,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            id: String::new(),
            name: String::new(),
            source: String::new(),
            target: String::new(),
            source_disk: None,
            target_disk: None,
            compare: Compare::default(),
            verify: Verify::default(),
            skip_system: true,
            excludes: Vec::new(),
            parallel: None,
            last_run: None,
            checked: None,
        }
    }
}

/// All profiles in a single JSON file.
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Store { path: dir.join("profiles.json") }
    }

    pub fn load(&self) -> io::Result<Vec<Profile>> {
        match fs::read(&self.path) {
            Ok(data) => serde_json::from_slice(&data).map_err(io::Error::from),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, profiles: &[Profile]) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.new");
        let mut f = fs::File::create(&tmp)?;
        io::Write::write_all(&mut f, &serde_json::to_vec_pretty(profiles)?)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &self.path)
    }
}
