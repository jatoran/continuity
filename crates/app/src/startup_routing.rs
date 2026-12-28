//! Decides which startup route opens each command-line path, exactly once.
//!
//! A cold launch has two routes: the initial spawn requests built in
//! `main`, and the single-instance hub that batches multi-file Explorer
//! launches. Files go through the hub so a multi-selection lands in one
//! window. A launch without files goes through the spawn requests only;
//! sending it down both opened every vault and folder twice.
//!
//! Thread ownership: main thread, before any window thread spawns.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use continuity_core::EditorHandle;

use crate::registry::SpawnRequest;
use crate::runtime_paths::StartupPaths;

/// The paths this process hands to its own hub at startup. Empty means the
/// initial spawn requests open them.
pub(crate) fn paths_for_own_hub(startup: &StartupPaths) -> StartupPaths {
    if startup.files.is_empty() {
        StartupPaths::default()
    } else {
        startup.clone()
    }
}

/// Give each vault in `vaults` one window among the initial `requests`.
///
/// A window being restored on that vault is brought forward instead of
/// opening it again, and a blank first window is reused.
pub(crate) fn attach_startup_open_vaults(
    requests: &mut Vec<SpawnRequest>,
    editor: &Arc<EditorHandle>,
    vaults: &[PathBuf],
) {
    for root in vaults {
        let restored = requests
            .iter()
            .position(|request| is_same_folder(restored_folder_root(request).as_deref(), root));
        if let Some(index) = restored {
            for (position, request) in requests.iter_mut().enumerate() {
                request.activate_on_restore = position == index;
            }
            continue;
        }
        let is_first_blank = matches!(
            requests.as_slice(),
            [only] if only.restored.is_none() && only.startup_folder_roots.is_empty()
        );
        if is_first_blank {
            requests[0].open_tutorial_on_init = false;
            requests[0].startup_folder_roots.push(root.clone());
            continue;
        }
        if requests.iter().any(|request| {
            request
                .startup_folder_roots
                .iter()
                .any(|open| is_same_folder(open.to_str(), root))
        }) {
            continue;
        }
        requests.push(SpawnRequest {
            initial_buffer_id: editor.open_buffer(""),
            restored: None,
            activate_on_restore: false,
            explicit_origin: None,
            cascade_from: None,
            recovery_notices: Vec::new(),
            open_tutorial_on_init: false,
            startup_open_buffer_ids: Vec::new(),
            startup_folder_roots: vec![root.clone()],
            startup_reconciles: Vec::new(),
        });
    }
}

/// Folder the window behind `request` had open when it was saved.
fn restored_folder_root(request: &SpawnRequest) -> Option<String> {
    let (_, restored) = request.restored.as_ref()?;
    let json: serde_json::Value = serde_json::from_str(&restored.pane_tree_json).ok()?;
    json.get("workspace")?
        .get("folder_root")?
        .as_str()
        .map(str::to_string)
}

fn is_same_folder(left: Option<&str>, right: &Path) -> bool {
    fn comparable(path: &str) -> String {
        path.strip_prefix(r"\\?\")
            .unwrap_or(path)
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }
    left.is_some_and(|left| comparable(left) == comparable(&right.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuity_core::SystemClock;
    use continuity_persist::PersistHandle;
    use continuity_ui::RestoredState;

    fn with_editor(run: impl FnOnce(&Arc<EditorHandle>)) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let persist = PersistHandle::spawn(&directory.path().join("routing.db")).expect("persist");
        run(&Arc::new(EditorHandle::spawn(
            persist.client(),
            Arc::new(SystemClock),
        )));
    }

    fn request(editor: &Arc<EditorHandle>, folder_root: Option<&str>) -> SpawnRequest {
        SpawnRequest {
            initial_buffer_id: editor.open_buffer(""),
            restored: folder_root.map(|root| {
                (
                    continuity_buffer::WindowId::new(),
                    RestoredState {
                        pane_tree_json: serde_json::json!({ "workspace": { "folder_root": root } })
                            .to_string(),
                        virtual_desktop_guid: None,
                        placement_blob: None,
                    },
                )
            }),
            activate_on_restore: false,
            explicit_origin: None,
            cascade_from: None,
            recovery_notices: Vec::new(),
            open_tutorial_on_init: true,
            startup_open_buffer_ids: Vec::new(),
            startup_folder_roots: Vec::new(),
            startup_reconciles: Vec::new(),
        }
    }

    #[test]
    fn vault_and_folder_launches_skip_the_hub() {
        let vault_only = StartupPaths {
            vaults: vec![PathBuf::from(r"D:\Vault")],
            folders: vec![PathBuf::from(r"D:\Folder")],
            ..StartupPaths::default()
        };
        assert!(paths_for_own_hub(&vault_only).is_empty());
        let with_file = StartupPaths {
            files: vec![PathBuf::from(r"D:\a.md")],
            ..vault_only
        };
        let routed = paths_for_own_hub(&with_file);
        assert_eq!((routed.files.len(), routed.vaults.len()), (1, 1));
    }

    #[test]
    fn cold_vault_launch_reuses_the_blank_window() {
        with_editor(|editor| {
            let mut requests = vec![request(editor, None)];
            let root = PathBuf::from(r"D:\Vault");
            attach_startup_open_vaults(&mut requests, editor, std::slice::from_ref(&root));
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].startup_folder_roots, [root]);
            assert!(!requests[0].open_tutorial_on_init);
        });
    }

    #[test]
    fn vault_already_being_restored_is_not_opened_again() {
        with_editor(|editor| {
            let mut requests = vec![
                request(editor, Some(r"D:\Other")),
                request(editor, Some(r"\\?\D:\Vault")),
            ];
            attach_startup_open_vaults(&mut requests, editor, &[PathBuf::from(r"d:\vault\")]);
            assert_eq!(requests.len(), 2);
            assert!(requests[1].activate_on_restore);
            assert!(requests
                .iter()
                .all(|request| request.startup_folder_roots.is_empty()));
        });
    }

    #[test]
    fn each_vault_gets_its_own_window() {
        with_editor(|editor| {
            let mut requests = vec![request(editor, None)];
            let vaults = [PathBuf::from(r"D:\One"), PathBuf::from(r"D:\Two")];
            attach_startup_open_vaults(&mut requests, editor, &vaults);
            assert_eq!(requests.len(), 2);
            assert_eq!(requests[1].startup_folder_roots, [vaults[1].clone()]);
        });
    }
}
