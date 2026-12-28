//! Buffer metadata that is not part of the rope text.
//!
//! The editor core thread owns this metadata alongside the buffer rope.

use std::path::PathBuf;

/// Association between a buffer and an imported/exported filesystem path.
///
/// **Thread ownership**: stored on [`crate::Buffer`] and mutated only by the
/// editor core thread. Other threads receive cloned snapshots of this value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileAssociation {
    /// Path this buffer saves back to.
    pub path: PathBuf,
    /// Last observed file modification time, in Unix milliseconds.
    pub mtime_ms: i64,
    /// FNV-1a hash of the last imported/saved raw file bytes.
    pub hash: u64,
    /// FNV-1a hash of the decoded text content last imported/saved.
    pub content_hash: u64,
}

impl FileAssociation {
    /// Build a file association from path + observed metadata.
    ///
    /// The path names a file, so trailing separators are dropped: Windows
    /// rejects `note.md\` on every write. Associations persisted with one by
    /// an earlier rename bug are repaired here as they load.
    #[must_use]
    pub fn new(path: PathBuf, mtime_ms: i64, hash: u64) -> Self {
        Self {
            path: without_trailing_separator(path),
            mtime_ms,
            hash,
            content_hash: hash,
        }
    }

    /// Return this file association with an explicit decoded-content hash.
    #[must_use]
    pub fn with_content_hash(mut self, content_hash: u64) -> Self {
        self.content_hash = content_hash;
        self
    }
}

fn without_trailing_separator(path: PathBuf) -> PathBuf {
    let has_trailing_separator = path
        .as_os_str()
        .as_encoded_bytes()
        .last()
        .is_some_and(|byte| std::path::is_separator(char::from(*byte)));
    if has_trailing_separator {
        path.components().collect()
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `Path` equality ignores trailing separators, so these compare strings.
    #[test]
    fn trailing_separator_is_dropped() {
        let separator = std::path::MAIN_SEPARATOR;
        let expected = PathBuf::from("notes").join("today.md");
        let stored = PathBuf::from(format!("{}{separator}", expected.display()));
        let file = FileAssociation::new(stored, 0, 0);
        assert_eq!(file.path.as_os_str(), expected.as_os_str());
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_path_keeps_its_prefix() {
        let file = FileAssociation::new(PathBuf::from("\\\\?\\D:\\Vault\\Tasks.md\\"), 0, 0);
        assert_eq!(file.path.as_os_str(), r"\\?\D:\Vault\Tasks.md");
    }
}
