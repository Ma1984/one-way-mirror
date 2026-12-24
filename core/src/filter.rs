use globset::{GlobBuilder, GlobMatcher};
use crate::Error;
use std::path::Path;

/// System and helper files a profile can skip with a single switch.
pub const SYSTEM_PATTERNS: &[&str] = &[
    "Thumbs.db", "ehthumbs.db", "ehthumbs_vista.db", "desktop.ini", "~$*",
    "$RECYCLE.BIN", "RECYCLER", "System Volume Information",
    "pagefile.sys", "hiberfil.sys", "swapfile.sys",
    ".DS_Store", ".Spotlight-V100", ".Trashes", ".fseventsd", ".TemporaryItems",
    ".Trash-*", "lost+found",
];

/// In the root of a disk these folders belong to the system and are never touched.
const ALWAYS_AT_ROOT: &[&str] = &[
    "$recycle.bin", "recycler", "system volume information", "lost+found",
    ".spotlight-v100", ".trashes", ".fseventsd",
];

pub const TEMP_PREFIX: &str = ".owm-";
pub const TEMP_SUFFIX: &str = ".partial";

/// An unfinished file left behind by an interrupted run.
pub fn is_temp(name: &str) -> bool {
    name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX)
}

struct Rule {
    matcher: GlobMatcher,
    whole_path: bool,
    dir_only: bool,
}

pub struct Filter {
    rules: Vec<Rule>,
}

impl Filter {
    /// A pattern without a slash matches a name anywhere, with a slash the path from the root.
    /// A trailing slash limits the pattern to folders.
    pub fn new(system: bool, custom: &[String]) -> Result<Self, Error> {
        let mut rules = Vec::new();
        let preset = SYSTEM_PATTERNS.iter().filter(|_| system).map(|s| s.to_string());
        for raw in preset.chain(custom.iter().cloned()) {
            let p = raw.trim().replace('\\', "/");
            if p.is_empty() {
                continue;
            }
            let dir_only = p.ends_with('/');
            let body = p.trim_end_matches('/');
            let whole_path = body.contains('/');
            let body = body.trim_start_matches('/');
            if body.is_empty() || body.chars().all(|c| c == '*' || c == '/') {
                return Err(Error::PatternMatchesAll { pattern: raw.trim().into() });
            }
            let matcher = GlobBuilder::new(body)
                .case_insensitive(true)
                .literal_separator(true)
                .backslash_escape(false)
                .build()
                .map_err(|_| Error::BadPattern { pattern: raw.trim().into() })?
                .compile_matcher();
            rules.push(Rule { matcher, whole_path, dir_only });
        }
        Ok(Filter { rules })
    }

    pub fn ignores(&self, rel: &Path, is_dir: bool) -> bool {
        let Some(name) = rel.file_name() else { return false };
        let name_str = name.to_string_lossy();
        if is_temp(&name_str) {
            return false;
        }
        if rel.parent() == Some(Path::new(""))
            && ALWAYS_AT_ROOT.contains(&name_str.to_lowercase().as_str())
        {
            return true;
        }
        self.rules.iter().any(|r| {
            (is_dir || !r.dir_only)
                && if r.whole_path { r.matcher.is_match(rel) } else { r.matcher.is_match(name) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let f = Filter::new(true, &["*.tmp".into(), "cache/".into(), "a/b".into(), "photo [1].jpg".into()]).unwrap();
        assert!(f.ignores(Path::new("x/THUMBS.DB"), false));
        assert!(f.ignores(Path::new("x/y.TMP"), false));
        assert!(f.ignores(Path::new("x/cache"), true));
        assert!(!f.ignores(Path::new("x/cache"), false));
        assert!(f.ignores(Path::new("a/b"), false));
        assert!(!f.ignores(Path::new("x/a/b"), false));
        assert!(!f.ignores(Path::new("normal.txt"), false));
    }

    #[test]
    fn system_folders_in_root_are_never_touched() {
        let f = Filter::new(false, &[]).unwrap();
        assert!(f.ignores(Path::new("System Volume Information"), true));
        assert!(f.ignores(Path::new("$RECYCLE.BIN"), true));
        assert!(!f.ignores(Path::new("x/Thumbs.db"), false));
    }

    #[test]
    fn leftovers_are_not_hidden_and_match_all_is_refused() {
        let f = Filter::new(false, &["*.partial".into()]).unwrap();
        assert!(!f.ignores(Path::new("d/.owm-1-2.partial"), false));
        assert!(Filter::new(false, &["*".into()]).is_err());
        assert!(Filter::new(false, &["a[".into()]).is_err());
    }
}
