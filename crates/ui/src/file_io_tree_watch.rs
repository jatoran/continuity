//! Watches opened folder trees so the sidebar follows changes made elsewhere.
//!
//! Each opened root gets one recursive OS watch. Entries created, removed, or
//! renamed under it are reduced to the directories whose listing changed and
//! reported once per [`COALESCE_WINDOW`], so a bulk copy or a build costs a
//! few listings instead of one per file. Content-only writes change no
//! listing and are ignored here.
//!
//! Thread ownership: file-I/O worker thread only.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::file_io::FileIoEvent;
use crate::file_io_primitives::normalize_path;

/// Changes landing within this span are reported together.
const COALESCE_WINDOW: Duration = Duration::from_millis(150);
/// Worker sleep when nothing is waiting to be reported.
const IDLE_WAIT: Duration = Duration::from_secs(3600);

/// Opened roots, who shows them, and the changes not yet reported.
#[derive(Default)]
pub(crate) struct TreeWatches {
    subscribers: HashMap<PathBuf, Vec<Sender<FileIoEvent>>>,
    changed: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    flush_at: Option<Instant>,
}

impl TreeWatches {
    /// Report changes under `root` to `reply`. Repeat calls are cheap no-ops.
    pub(crate) fn watch_tree(
        &mut self,
        watcher: Option<&mut RecommendedWatcher>,
        watched_dirs: &mut HashSet<PathBuf>,
        root: &Path,
        reply: &Sender<FileIoEvent>,
    ) {
        if let Some(subscribers) = self.subscribers.get_mut(root) {
            if !subscribers.iter().any(|known| known.same_channel(reply)) {
                subscribers.push(reply.clone());
            }
            return;
        }
        let Some(watcher) = watcher else {
            return;
        };
        // An open file directly in the root may already have a shallow watch
        // on it; the recursive one replaces it.
        let _ = watcher.unwatch(root);
        if let Err(error) = watcher.watch(root, RecursiveMode::Recursive) {
            crate::paint_trace::log_event(
                "event:tree_watch_failed",
                &format!("root={} error={error}", root.display()),
            );
            return;
        }
        watched_dirs.insert(normalize_path(root));
        self.subscribers
            .insert(root.to_path_buf(), vec![reply.clone()]);
    }

    /// Record which listings `event` made stale.
    pub(crate) fn note_event(&mut self, event: &notify::Result<Event>) {
        let Ok(event) = event else {
            return;
        };
        let changes_a_listing = matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        );
        if event.need_rescan() {
            for root in self.subscribers.keys() {
                self.changed
                    .entry(root.clone())
                    .or_default()
                    .insert(PathBuf::new());
            }
        } else if changes_a_listing {
            for path in &event.paths {
                for root in self.subscribers.keys() {
                    let Some(parent) = path
                        .strip_prefix(root)
                        .ok()
                        .and_then(|relative| relative.parent())
                    else {
                        continue;
                    };
                    self.changed
                        .entry(root.clone())
                        .or_default()
                        .insert(parent.to_path_buf());
                }
            }
        }
        if !self.changed.is_empty() && self.flush_at.is_none() {
            self.flush_at = Some(Instant::now() + COALESCE_WINDOW);
        }
    }

    /// How long the worker may sleep before [`Self::flush_if_due`] has work.
    pub(crate) fn wait_duration(&self) -> Duration {
        self.flush_at.map_or(IDLE_WAIT, |deadline| {
            deadline.saturating_duration_since(Instant::now())
        })
    }

    /// Send the collected changes once their coalescing window has passed.
    pub(crate) fn flush_if_due(&mut self) {
        if self
            .flush_at
            .is_none_or(|deadline| Instant::now() < deadline)
        {
            return;
        }
        self.flush_at = None;
        for (root, directories) in std::mem::take(&mut self.changed) {
            // A directory deleted along with its contents has no listing;
            // its parent is in the set as well.
            let relatives: Vec<_> = directories
                .into_iter()
                .filter(|relative| relative.as_os_str().is_empty() || root.join(relative).is_dir())
                .collect();
            if let Some(subscribers) = self.subscribers.get_mut(&root) {
                subscribers.retain(|subscriber| {
                    subscriber
                        .send(FileIoEvent::TreeDirectoriesChanged {
                            root: root.clone(),
                            relatives: relatives.clone(),
                        })
                        .is_ok()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::{unbounded, Receiver};

    use crate::file_io::FileIoService;

    /// Directories reported changed until `wanted` shows up.
    fn wait_for(events: &Receiver<FileIoEvent>, wanted: &Path) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Ok(event) = events.recv_deadline(deadline) {
            if let FileIoEvent::TreeDirectoriesChanged { relatives, .. } = event {
                if relatives.iter().any(|relative| relative == wanted) {
                    return true;
                }
            }
        }
        false
    }

    /// Drives the real worker and OS watcher, as Explorer deletes would.
    #[test]
    fn changes_made_outside_the_app_are_reported() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path().canonicalize().expect("canonical root");
        std::fs::create_dir(root.join("notes")).expect("folder");
        std::fs::write(root.join("gone.md"), "x").expect("root note");
        std::fs::write(root.join("notes").join("nested.md"), "x").expect("nested note");
        let service = FileIoService::spawn();
        let (reply, events) = unbounded();
        assert!(service
            .client()
            .list_directory(root.clone(), PathBuf::new(), None, reply));
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(10)),
            Ok(FileIoEvent::DirectoryListed { .. })
        ));

        std::fs::remove_file(root.join("gone.md")).expect("delete root note");
        assert!(wait_for(&events, Path::new("")));
        std::fs::remove_file(root.join("notes").join("nested.md")).expect("delete nested note");
        assert!(wait_for(&events, Path::new("notes")));
        std::fs::write(root.join("notes").join("new.md"), "x").expect("create nested note");
        assert!(wait_for(&events, Path::new("notes")));
    }

    #[test]
    fn content_writes_do_not_refresh_the_tree() {
        let root = PathBuf::from(r"C:\Vault");
        let (reply, _events) = unbounded();
        let mut watches = TreeWatches::default();
        watches.subscribers.insert(root.clone(), vec![reply]);
        let event = |kind| Ok(Event::new(kind).add_path(root.join("notes").join("a.md")));
        watches.note_event(&event(EventKind::Modify(ModifyKind::Any)));
        assert!(watches.changed.is_empty());
        watches.note_event(&event(EventKind::Remove(notify::event::RemoveKind::Any)));
        assert!(watches.changed[&root].contains(Path::new("notes")));
    }
}
