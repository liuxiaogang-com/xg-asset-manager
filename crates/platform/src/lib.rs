//! Desktop file transfers and opening files with their registered application.

use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

#[cfg(windows)]
#[path = "windows.rs"]
mod native;

pub use native::Watch;

fn existing(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    absolute
        .metadata()
        .with_context(|| absolute.display().to_string())?;
    Ok(absolute)
}

fn selection(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    ensure!(!paths.is_empty(), "No files selected");
    paths.iter().map(|path| existing(path)).collect()
}

/// Call once at primary drag start on the main UI thread.
pub fn drag_files(paths: &[PathBuf]) -> Result<()> {
    native::drag_files(&selection(paths)?)
}

pub fn copy_files(paths: &[PathBuf]) -> Result<()> {
    native::copy_files(&selection(paths)?)
}

/// Read file references on an explicit paste request, ignoring clipboard text.
pub fn pasted_files() -> Result<Vec<PathBuf>> {
    native::pasted_files()
}

pub fn reveal(path: &Path) -> Result<()> {
    native::reveal(&existing(path)?)
}

pub fn open(path: &Path) -> Result<()> {
    native::launch(existing(path)?.as_os_str())
}

pub fn open_url(url: &str) -> Result<()> {
    let url = url::Url::parse(url.trim())?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.has_host(),
        "Only HTTP or HTTPS links can be opened"
    );
    native::launch(url.as_str().as_ref())
}

#[cfg(not(windows))]
mod native {
    use super::*;
    use std::{ffi::OsStr, process::Command};

    pub struct Watch;

    impl Watch {
        pub fn start(_: &Path) -> Result<Self> {
            anyhow::bail!("Directory watching is only available on Windows")
        }

        pub fn changed(&mut self) -> Result<bool> {
            anyhow::bail!("Directory watching is only available on Windows")
        }
    }

    fn invoke(command: &mut Command) -> Result<()> {
        let result = command.output()?;
        ensure!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
        Ok(())
    }

    pub(super) fn launch(value: &OsStr) -> Result<()> {
        let opener = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        invoke(Command::new(opener).arg(value))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn reveal(path: &Path) -> Result<()> {
        invoke(Command::new("/usr/bin/open").arg("-R").arg(path))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn reveal(path: &Path) -> Result<()> {
        launch(path.parent().unwrap_or(path).as_os_str())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn copy_files(paths: &[PathBuf]) -> Result<()> {
        // Paths are argv entries, never interpolated into AppleScript source.
        let script = "on run argv
            set files to {}
            repeat with filePath in argv
                set end of files to (POSIX file (contents of filePath) as alias)
            end repeat
            set the clipboard to files
        end run";
        invoke(
            Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg(script)
                .args(paths),
        )
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn copy_files(_: &[PathBuf]) -> Result<()> {
        anyhow::bail!("Use the file manager to copy these files")
    }

    pub(super) fn pasted_files() -> Result<Vec<PathBuf>> {
        anyhow::bail!("Use the file picker to import files on this platform")
    }

    pub(super) fn drag_files(_: &[PathBuf]) -> Result<()> {
        anyhow::bail!("Drag from the file manager on this platform")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_http_links_and_empty_transfers() {
        assert!(open_url("file:///C:/test.exe").is_err());
        assert!(open_url("javascript:alert(1)").is_err());
        assert!(copy_files(&[]).is_err());
        assert!(drag_files(&[]).is_err());
    }
}
