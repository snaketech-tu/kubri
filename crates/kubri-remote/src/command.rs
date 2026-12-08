//! Running a provider's command-line tool.

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

/// The first of `candidates` that is a file: a name is looked up on the `PATH` (with `.exe`
/// on Windows), a full path is taken as it is. An app started from a launcher often gets a
/// short `PATH`, so callers add the places the tool's installers use.
pub(crate) fn find(candidates: &[PathBuf]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    candidates.iter().find_map(|candidate| {
        if candidate.is_absolute() {
            return candidate.is_file().then(|| candidate.clone());
        }
        let name = if cfg!(windows) {
            candidate.with_extension("exe")
        } else {
            candidate.clone()
        };
        // An empty or relative entry would find the tool in whatever folder Kubri started in.
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&name))
            .find(|p| p.is_file())
    })
}

/// A command for `program` that opens no console window on Windows, reads nothing and ends
/// when it is dropped. Arguments go to it one by one, never through a shell.
pub(crate) fn quiet(program: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.stdin(Stdio::null()).kill_on_drop(true);
    command
}

/// Runs `program args` and returns what it printed, giving up after `timeout`.
pub(crate) async fn output(program: &Path, args: &[&str], timeout: Duration) -> std::io::Result<Output> {
    let child = quiet(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(output) => output,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("{} did not answer in time", program.display()),
        )),
    }
}
