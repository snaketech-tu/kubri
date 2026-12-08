//! Ends a provider's process together with Kubri, also when Kubri is killed or crashes and so
//! cannot stop it: otherwise the address would stay published with nothing behind it, and
//! another program that later listens on the same local port would be reachable there.
//!
//! On Windows the process joins a job object that ends its processes when the last handle to
//! it closes, which the system does when Kubri ends. Elsewhere a small shell waits on a pipe
//! from Kubri; the system closes the pipe when Kubri ends, and the shell then ends the process.

use tokio::process::Child;

/// Ties a process to Kubri for as long as this lives.
pub(crate) struct Tether {
    #[cfg(unix)]
    watch: Option<unix::Watch>,
}

impl Tether {
    /// Ties `child` to Kubri. Failing to only means the process outlives a crash, so it is
    /// logged, not refused.
    pub fn tie(child: &Child) -> Self {
        #[cfg(windows)]
        windows::tie(child);
        Self {
            #[cfg(unix)]
            watch: unix::watch(child),
        }
    }

    /// Lets go of the process, which has ended. Its ID may be reused from now on.
    pub fn release(&mut self) {
        #[cfg(unix)]
        if let Some(mut watch) = self.watch.take() {
            watch.stop();
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::path::Path;
    use std::process::Stdio;

    use tokio::process::{Child, ChildStdin};

    /// Waits for its standard input to close, then ends the process `$1`. Nothing is ever
    /// written to the pipe, so `read` returns only once Kubri's end of it closes.
    const SCRIPT: &str = r#"read -r _; kill "$1" 2>/dev/null"#;

    pub(super) struct Watch {
        pub(super) shell: Child,
        /// Kubri's end of the pipe: closed when Kubri ends.
        pub(super) _pipe: ChildStdin,
    }

    impl Watch {
        pub fn stop(&mut self) {
            let _ = self.shell.start_kill();
        }
    }

    pub(super) fn watch(child: &Child) -> Option<Watch> {
        let pid = child.id()?;
        let spawned = tokio::process::Command::new(Path::new("/bin/sh"))
            .arg("-c")
            .arg(SCRIPT)
            .arg("kubri-tether")
            .arg(pid.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        match spawned {
            Ok(mut shell) => {
                let pipe = shell.stdin.take()?;
                Some(Watch { shell, _pipe: pipe })
            }
            Err(err) => {
                tracing::warn!(%err, "cannot tie the provider's process to Kubri");
                None
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::OnceLock;

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    /// The job, open until Kubri ends.
    struct Job(HANDLE);

    // SAFETY: a job handle may be used from any thread.
    unsafe impl Send for Job {}
    // SAFETY: as above; the handle is never changed after it is made.
    unsafe impl Sync for Job {}

    fn job() -> Option<&'static Job> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| {
            // SAFETY: a nameless job with default security; the handle is checked below.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return None;
            }
            // SAFETY: the structure is plain data, for which all zeros is valid.
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).ok()?;
            // SAFETY: `limits` is the structure the class names, with its size.
            let set = unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size,
                )
            };
            if set == 0 {
                // SAFETY: the handle was made above and is not used again.
                unsafe { CloseHandle(handle) };
                return None;
            }
            Some(Job(handle))
        })
        .as_ref()
    }

    pub(super) fn tie(child: &Child) {
        let (Some(job), Some(process)) = (job(), child.raw_handle()) else {
            tracing::warn!("cannot tie the provider's process to Kubri");
            return;
        };
        // SAFETY: both handles are open: the job for as long as Kubri runs, the process while
        // `child` lives.
        if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
            tracing::warn!(
                err = %std::io::Error::last_os_error(),
                "cannot tie the provider's process to Kubri"
            );
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::process::Stdio;
    use std::time::Duration;

    use super::*;

    fn sleeper() -> Child {
        tokio::process::Command::new("sleep")
            .arg("600")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn the_process_ends_when_kubri_does() {
        let mut child = sleeper();
        let mut tether = Tether::tie(&child);
        let watch = tether.watch.take().unwrap();
        // As when Kubri ends without stopping anything: its end of the pipe closes, and the
        // shell stays.
        let unix::Watch { shell, _pipe: pipe } = watch;
        drop(pipe);
        let status = tokio::time::timeout(Duration::from_secs(10), child.wait())
            .await
            .expect("the process ends")
            .unwrap();
        assert!(!status.success());
        drop(shell);
    }

    #[tokio::test]
    async fn the_process_stays_while_kubri_runs_and_is_released() {
        let mut child = sleeper();
        let mut tether = Tether::tie(&child);
        let ended = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
        assert!(ended.is_err(), "the process runs on");
        tether.release();
        assert!(tether.watch.is_none());
        child.kill().await.unwrap();
    }
}
