//! Core of One Way Mirror: compares two folders and makes the target an exact copy of the source.
//!
//! Flow: [`plan::prepare`] (read-only) → preview → [`exec::run`] (writes to the target).
//!
//! The core never produces user-facing sentences, only codes. The UI translates them.

pub mod control;
pub mod exec;
pub mod filter;
pub mod history;
pub mod io;
pub mod plan;
pub mod power;
pub mod profile;
pub mod scan;
pub mod sums;
pub mod volume;

use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Source,
    Target,
}

/// Why the file system refused an operation.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum Reason {
    InUse,
    Denied,
    NotFound,
    DiskFull,
    ReadOnlyDisk,
    FileTooLarge,
    NotEmpty,
    BadName,
    NotReady,
    Damaged,
    Other { text: String },
}

impl From<&std::io::Error> for Reason {
    fn from(e: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.raw_os_error() {
            Some(32 | 33) if cfg!(windows) => return Reason::InUse,
            Some(123) if cfg!(windows) => return Reason::BadName,
            Some(21) if cfg!(windows) => return Reason::NotReady,
            Some(23 | 1117 | 1392) if cfg!(windows) => return Reason::Damaged,
            Some(5) if cfg!(unix) => return Reason::Damaged,
            _ => {}
        }
        match e.kind() {
            K::PermissionDenied => Reason::Denied,
            K::ResourceBusy => Reason::InUse,
            K::NotFound => Reason::NotFound,
            K::StorageFull => Reason::DiskFull,
            K::ReadOnlyFilesystem => Reason::ReadOnlyDisk,
            K::FileTooLarge => Reason::FileTooLarge,
            K::DirectoryNotEmpty => Reason::NotEmpty,
            K::InvalidFilename => Reason::BadName,
            _ => Reason::Other { text: e.to_string() },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    /// The folder could not be listed; whatever the target has there is kept.
    Unreadable,
    LinkSkipped,
    SpecialSkipped,
    /// Differs from another name only by letter case and the target disk cannot hold both.
    CaseCollision,
    /// Over 4 GB on a FAT32 disk.
    TooBigForDisk,
    /// The target has a folder with excluded content where the source has a file.
    FolderInTheWay,
    RenameFailed,
    CreateFolderFailed,
    CopyFailed,
    /// Data read back from the disk differs from what was written. The copy was thrown away.
    VerifyFailed,
    ChangedWhileCopying,
    DeleteFailed,
    /// Not deleted: the target item is not the one shown in the preview.
    ChangedSincePreview,
    /// Not deleted, because a file of the same size and time could not be copied.
    KeptForSafety,
    /// Not deleted: the item has appeared in the source since the preview.
    BackInSource,
    CompareFailed,
    /// Same size and time but different content, and nobody knows which side is right.
    ContentDiffers,
    /// The copy went bad; the source is as it was when it was last read.
    TargetDamaged,
    /// The source has different content than when it was last read, although its size and time are the same.
    SourceDamaged,
}

/// A file or folder the program could not handle.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub path: String,
    pub side: Side,
    pub problem: Problem,
    pub reason: Option<Reason>,
}

impl Issue {
    pub fn new(path: &Path, problem: Problem) -> Self {
        Issue { path: path.to_string_lossy().into_owned(), side: Side::Source, problem, reason: None }
    }
    pub fn io(path: &Path, problem: Problem, e: &std::io::Error) -> Self {
        Issue { reason: Some(e.into()), ..Self::new(path, problem) }
    }
}

/// Why a comparison or a run could not start or finish.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum Error {
    Cancelled,
    NotSelected { side: Side },
    NotAbsolute { path: String },
    Missing { side: Side, path: String },
    NotAFolder { side: Side, path: String },
    CannotRead { side: Side, path: String, reason: Reason },
    /// A different disk is connected than the one the profile was made for.
    WrongDisk { side: Side, label: String },
    NotConnected { side: Side, label: String },
    SameFolder,
    TargetInsideSource,
    SourceInsideTarget,
    BadPattern { pattern: String },
    PatternMatchesAll { pattern: String },
    /// The source has no files but the target does.
    EmptySource,
    MassDeleteNotConfirmed,
    MassOverwriteNotConfirmed,
    EjectFailed {
        reason: Reason,
    },
    DiskChanged,
    NotEnoughSpace { missing: u64 },
    CannotCreateTarget { reason: Reason },
    DiskFull,
    ReadOnlyDisk,
    /// The disk went away during the run.
    Lost { side: Side },
}

impl From<control::Cancelled> for Error {
    fn from(_: control::Cancelled) -> Self {
        Error::Cancelled
    }
}
