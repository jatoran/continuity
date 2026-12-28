//! Download, verify, and stage the install of a newer release.
//!
//! Every install kind ends the same way: a `.cmd` script in the temp
//! directory that waits for this process to exit, performs the install,
//! and relaunches the executable at its current path. The script starts
//! before the windows are asked to close and outlives this process, so the
//! app never has to outlive its own replacement. Each step is appended to
//! `apply-update.log` beside the script.
//!
//! The script needs a console, hidden or not: started with
//! `DETACHED_PROCESS` it has none, and `cmd` never gets past the
//! `tasklist | find` pipe, so the installer silently never runs.
//!
//! - **MSI**: `msiexec /i <msi> /passive /norestart`. The package is
//!   per-machine, so Windows Installer raises the UAC consent itself;
//!   `MajorUpgrade` replaces the installed files and keeps shortcuts and
//!   file associations. winget installs the same MSI and tracks the
//!   Add/Remove Programs entry, so a later `winget upgrade` still agrees.
//! - **Portable / standalone**: the standalone zip's `continuity.exe` is
//!   extracted with PowerShell's `Expand-Archive`, then the script renames
//!   the running executable to `.old`, moves the new one into place, and
//!   deletes the old copy once the new one has started. `data\` is never
//!   touched.
//!
//! Thread ownership: called on an update worker thread; blocks on the
//! downloads and the archive extraction.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::github::{fetch_asset, ReleaseInfo};
use super::{checksum, InstallKind, UpdateError};

/// `CREATE_NO_WINDOW` — the helper script must not flash a console.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Named by full path: the inherited `PATH` may put another `find` first.
const SYSTEM32: &str = "%SystemRoot%\\System32";

/// Fetch the right asset for `kind`, verify it, and launch the staged
/// installer script. Returns once the script is running; the caller then
/// closes every window.
pub(crate) fn download_and_stage(
    kind: InstallKind,
    exe_path: &Path,
    release: &ReleaseInfo,
) -> Result<(), UpdateError> {
    let staging = staging_dir(&release.version)?;
    let sums_url = release
        .sums_url
        .as_deref()
        .ok_or_else(|| UpdateError::Release("release has no SHA256SUMS.txt".into()))?;
    let sums = String::from_utf8_lossy(&fetch_asset(sums_url)?).into_owned();
    let script = match kind {
        InstallKind::Msi => {
            let name = format!("continuity-{}-setup.msi", release.version);
            let msi = fetch_verified(release.msi_url.as_deref(), &name, &sums, &staging)?;
            msi_script(exe_path, &msi, &log_path(&release.version))
        }
        InstallKind::Portable | InstallKind::Standalone => {
            let name = format!("continuity-{}-standalone.zip", release.version);
            let zip = fetch_verified(
                release.standalone_zip_url.as_deref(),
                &name,
                &sums,
                &staging,
            )?;
            let extracted = staging.join("extracted");
            expand_archive(&zip, &extracted)?;
            let new_exe = find_file(&extracted, "continuity.exe").ok_or_else(|| {
                UpdateError::Release(format!("{name} does not contain continuity.exe"))
            })?;
            swap_script(exe_path, &new_exe, &log_path(&release.version))
        }
    };
    let script_path = staging.join("apply-update.cmd");
    fs::write(&script_path, script)?;
    launch_script(&script_path)?;
    Ok(())
}

/// Start the update script in its own hidden console. It keeps running after
/// this process exits.
fn launch_script(script_path: &Path) -> std::io::Result<()> {
    Command::new("cmd.exe")
        .arg("/c")
        .arg(script_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
}

fn staging_path(version: &str) -> PathBuf {
    std::env::temp_dir().join(format!("continuity-update-{version}"))
}

/// Where the script for `version` records what it did.
pub(crate) fn log_path(version: &str) -> PathBuf {
    staging_path(version).join("apply-update.log")
}

fn staging_dir(version: &str) -> Result<PathBuf, UpdateError> {
    let dir = staging_path(version);
    if dir.exists() {
        // A previous attempt's leftovers must not be trusted or reused.
        let _ = fs::remove_dir_all(&dir);
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn fetch_verified(
    url: Option<&str>,
    name: &str,
    sums: &str,
    staging: &Path,
) -> Result<PathBuf, UpdateError> {
    let url = url.ok_or_else(|| UpdateError::Release(format!("release has no {name}")))?;
    let bytes = fetch_asset(url)?;
    checksum::verify(sums, name, &bytes)?;
    let path = staging.join(name);
    fs::write(&path, bytes)?;
    Ok(path)
}

fn expand_archive(zip: &Path, destination: &Path) -> Result<(), UpdateError> {
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
        ])
        .arg(format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            zip.display(),
            destination.display()
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    if !status.success() {
        return Err(UpdateError::Release(format!(
            "could not extract {} (Expand-Archive exit {status})",
            zip.display()
        )));
    }
    Ok(())
}

fn find_file(root: &Path, file_name: &str) -> Option<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(file_name))
            {
                return Some(path);
            }
        }
    }
    None
}

/// Wait for this process to exit, then run the MSI and relaunch.
fn msi_script(exe_path: &Path, msi: &Path, log: &Path) -> String {
    format!(
        "@echo off\r\n{wait}\r\n>>\"{log}\" echo %date% %time% installing\r\n\
         {SYSTEM32}\\msiexec.exe /i \"{msi}\" /passive /norestart /l*v \"{log}.msi.txt\"\r\n\
         >>\"{log}\" echo %date% %time% msiexec exit code %errorlevel%\r\n\
         if exist \"{exe}\" start \"\" \"{exe}\"\r\n",
        wait = wait_for_exit_lines(std::process::id(), log),
        log = log.display(),
        msi = msi.display(),
        exe = exe_path.display(),
    )
}

/// Wait for this process to exit, swap the executable, relaunch, tidy.
fn swap_script(exe_path: &Path, new_exe: &Path, log: &Path) -> String {
    let old = format!("{}.old", exe_path.display());
    format!(
        "@echo off\r\n{wait}\r\nif exist \"{old}\" del /f /q \"{old}\"\r\n\
         move /y \"{exe}\" \"{old}\" >>\"{log}\" 2>&1\r\n\
         move /y \"{new}\" \"{exe}\" >>\"{log}\" 2>&1\r\n\
         if not exist \"{exe}\" move /y \"{old}\" \"{exe}\" >>\"{log}\" 2>&1\r\n\
         start \"\" \"{exe}\"\r\n{SYSTEM32}\\ping.exe -n 4 127.0.0.1 >nul\r\n\
         del /f /q \"{old}\" >nul 2>&1\r\n",
        wait = wait_for_exit_lines(std::process::id(), log),
        log = log.display(),
        exe = exe_path.display(),
        new = new_exe.display(),
    )
}

/// Batch loop that returns once process `pid` is gone. `ping` is the
/// one-second delay because `timeout` refuses to run without a real stdin.
fn wait_for_exit_lines(pid: u32, log: &Path) -> String {
    let log = log.display();
    format!(
        ">>\"{log}\" echo %date% %time% waiting for process {pid}\r\n:wait\r\n\
         {SYSTEM32}\\tasklist.exe /FI \"PID eq {pid}\" /NH 2>nul | \
         {SYSTEM32}\\find.exe \" {pid} \" >nul\r\n\
         if not errorlevel 1 ({SYSTEM32}\\ping.exe -n 2 127.0.0.1 >nul & goto wait)"
    )
}

#[cfg(test)]
mod tests {
    use super::{find_file, launch_script, msi_script, swap_script, wait_for_exit_lines};
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// Runs the real wait loop the way an update does. A launch mode that
    /// `cmd` cannot run it in never writes the marker.
    #[test]
    fn launched_script_waits_for_the_process_then_continues() {
        let dir = tempfile::tempdir().expect("tempdir");
        let marker = dir.path().join("installed.txt");
        let log = dir.path().join("apply-update.log");
        let mut app = Command::new("ping.exe")
            .args(["-n", "3", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .expect("stand-in for the running app");
        let script = dir.path().join("apply-update.cmd");
        let wait = wait_for_exit_lines(app.id(), &log);
        std::fs::write(
            &script,
            format!(
                "@echo off\r\n{wait}\r\n>\"{}\" echo done\r\n",
                marker.display()
            ),
        )
        .expect("write script");
        launch_script(&script).expect("launch");

        std::thread::sleep(Duration::from_millis(700));
        assert!(!marker.exists(), "must wait while the app is running");
        app.wait().expect("app exits");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(marker.exists(), "script never got past the wait loop");
        assert!(log.exists());
    }

    #[test]
    fn scripts_wait_for_this_process_then_install_and_relaunch() {
        let exe = Path::new("C:\\Program Files\\Continuity\\continuity.exe");
        let log = Path::new("C:\\tmp\\apply-update.log");
        let msi = msi_script(exe, Path::new("C:\\tmp\\continuity-0.4.12-setup.msi"), log);
        assert!(msi.contains(&format!("PID eq {}", std::process::id())));
        assert!(msi.contains(
            "msiexec.exe /i \"C:\\tmp\\continuity-0.4.12-setup.msi\" /passive /norestart"
        ));
        assert!(msi.contains("start \"\" \"C:\\Program Files\\Continuity\\continuity.exe\""));

        let swap = swap_script(
            Path::new("D:\\apps\\continuity.exe"),
            Path::new("C:\\tmp\\new\\continuity.exe"),
            log,
        );
        assert!(
            swap.contains("move /y \"D:\\apps\\continuity.exe\" \"D:\\apps\\continuity.exe.old\"")
        );
        assert!(
            swap.contains("move /y \"C:\\tmp\\new\\continuity.exe\" \"D:\\apps\\continuity.exe\"")
        );
        assert!(swap.contains("start \"\" \"D:\\apps\\continuity.exe\""));
    }

    #[test]
    fn finds_the_executable_anywhere_under_the_extraction_root() {
        let root = tempfile::tempdir().expect("tempdir");
        let nested = root.path().join("continuity-0.4.12-standalone");
        std::fs::create_dir_all(&nested).expect("nested");
        std::fs::write(nested.join("Continuity.exe"), b"x").expect("exe");
        let found = find_file(root.path(), "continuity.exe").expect("found");
        assert!(found.ends_with("Continuity.exe"));
        assert!(find_file(root.path(), "missing.exe").is_none());
    }
}
