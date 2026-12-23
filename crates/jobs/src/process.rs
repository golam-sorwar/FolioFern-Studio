//! Starts workers with a clean environment and platform limits, and ends whole process trees.
use std::{
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub struct Worker {
    pub child: Child,
    #[cfg(windows)]
    _job: windows::Job,
}

/// Denies networking to the worker and everything it starts.
#[cfg(target_os = "macos")]
const PROFILE: &str = "(version 1)(allow default)(deny network*)(allow network* (local unix-socket))";

/// The worker program and the folders it finds recognition models and other components in.
#[derive(Debug, Clone)]
pub struct Program {
    pub exe: PathBuf,
    pub languages: Option<PathBuf>,
    pub components: Option<PathBuf>,
}
impl From<PathBuf> for Program {
    fn from(exe: PathBuf) -> Self {
        Self {
            exe,
            languages: None,
            components: None,
        }
    }
}

pub fn start(program: &Program, mode: &str, scratch: &Path) -> io::Result<Worker> {
    let exe = &program.exe;
    #[cfg(target_os = "macos")]
    let mut c = {
        let mut c = Command::new("/usr/bin/sandbox-exec");
        c.args(["-p", PROFILE]).arg(exe);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut c = Command::new(exe);
    c.arg(mode)
        .current_dir(scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear();
    c.env("TMPDIR", scratch)
        .env("TMP", scratch)
        .env("TEMP", scratch)
        .env("HOME", scratch)
        .env("LANG", "C.UTF-8")
        .env("FF_FONTS", own_fonts());
    if let Some(l) = &program.languages {
        c.env("FF_LANGUAGES", l);
    }
    if let Some(p) = &program.components {
        c.env("FF_COMPONENTS", p);
    }
    // Where somebody keeps the settings of their scanners.
    if let Some(d) = std::env::var_os("SANE_CONFIG_DIR").filter(|_| mode == "scan") {
        c.env("SANE_CONFIG_DIR", d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for k in ["SystemRoot", "SystemDrive", "windir"] {
            if let Some(v) = std::env::var_os(k) {
                c.env(k, v);
            }
        }
        c.creation_flags(0x0800_0000 | 0x0000_4000); // no console window, below-normal priority
    }
    let child = c.spawn()?;
    // Work in the queue steps back for the window and whatever else somebody uses.
    #[cfg(unix)]
    if mode == "job" {
        // SAFETY: a plain call about a process of this one. When it fails, the worker keeps its usual turn.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS as _, child.id() as _, 5);
        }
    }
    #[cfg(windows)]
    let _job = windows::Job::hold(&child)?;
    Ok(Worker {
        child,
        #[cfg(windows)]
        _job,
    })
}

/// Fonts the person added to the application, for every worker started from now on.
pub static ADDED_FONTS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The person's own font folders, which a worker's private home would hide.
fn own_fonts() -> std::ffi::OsString {
    let under =
        |k: &str, p: &[&str]| std::env::var_os(k).map(|h| p.iter().fold(std::path::PathBuf::from(h), |a, b| a.join(b)));
    let dirs = if cfg!(target_os = "macos") {
        vec![under("HOME", &["Library", "Fonts"])]
    } else if cfg!(windows) {
        vec![under("LOCALAPPDATA", &["Microsoft", "Windows", "Fonts"])]
    } else {
        vec![under("HOME", &[".fonts"]), under("HOME", &[".local", "share", "fonts"])]
    };
    let dirs = dirs.into_iter().chain([ADDED_FONTS.get().cloned()]);
    std::env::join_paths(dirs.flatten().filter(|d| d.is_dir())).unwrap_or_default()
}

impl Worker {
    /// Ends the worker and any engine it started.
    pub fn kill(&mut self) {
        stop(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            self.kill();
        }
    }
}

/// Holds a worker and its engines where they are, or lets them go on. Tells whether this system can do it.
pub fn hold(_pid: u32, _on: bool) -> bool {
    // The group 0 is the application itself.
    if _pid == 0 {
        return false;
    }
    #[cfg(unix)]
    // SAFETY: as in `stop`. A held process keeps its memory and files and can still be ended.
    unsafe {
        let signal = if _on { libc::SIGSTOP } else { libc::SIGCONT };
        libc::kill(-(_pid as i32), signal);
        libc::kill(_pid as i32, signal) == 0
    }
    #[cfg(not(unix))]
    false
}

/// Signals a worker's process group; the worker leads a group named after itself.
pub fn stop(_pid: u32) {
    if _pid == 0 {
        return;
    }
    #[cfg(unix)]
    // SAFETY: the group exists only if the worker created it; otherwise the call fails harmlessly.
    unsafe {
        libc::kill(-(_pid as i32), libc::SIGKILL);
        libc::kill(_pid as i32, libc::SIGKILL);
    }
    #[cfg(windows)]
    windows::terminate(_pid);
}

#[cfg(windows)]
mod windows {
    use std::{io, os::windows::io::AsRawHandle, process::Child};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            JobObjects::*,
            Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE},
        },
    };
    /// Closing the last handle ends every process inside.
    pub struct Job(HANDLE);
    unsafe impl Send for Job {}
    const MEMORY: usize = 4 << 30;
    impl Job {
        pub fn hold(c: &Child) -> io::Result<Self> {
            // SAFETY: the structure is zero-initialised as documented and outlives the calls.
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = Self(h);
                let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                    | JOB_OBJECT_LIMIT_JOB_MEMORY
                    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
                l.JobMemoryLimit = MEMORY;
                if SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    (&raw const l).cast(),
                    std::mem::size_of_val(&l) as u32,
                ) == 0
                    || AssignProcessToJobObject(h, c.as_raw_handle()) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(job)
            }
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    pub fn terminate(pid: u32) {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
        }
    }
}
