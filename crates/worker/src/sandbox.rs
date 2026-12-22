//! Limits a worker places on itself, and inherits to the engines it starts, before reading any document.

/// Ceiling on the address space of one worker, in bytes. Generous because code and mapped files count too.
#[cfg(target_os = "linux")]
const ADDRESS_SPACE: u64 = 6 << 30;

#[cfg(target_os = "linux")]
pub fn enter(limit_memory: bool) {
    // SAFETY: plain system calls with valid arguments; failures leave the process less limited but working.
    unsafe {
        libc::setpgid(0, 0);
        let core = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        libc::setrlimit(libc::RLIMIT_CORE, &core);
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
        if limit_memory {
            let a = libc::rlimit {
                rlim_cur: ADDRESS_SPACE,
                rlim_max: ADDRESS_SPACE,
            };
            libc::setrlimit(libc::RLIMIT_AS, &a);
        }
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        no_network(false);
    }
}
/// The same without a limit on memory, and with the messages the system sends about USB devices.
pub fn enter_for_devices() {
    #[cfg(target_os = "linux")]
    // SAFETY: as above. The first filter would refuse these messages, so only this one is set.
    unsafe {
        libc::setpgid(0, 0);
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        no_network(true);
    }
    #[cfg(not(target_os = "linux"))]
    enter(false)
}

/// The only instruction set the filter understands; calls made through another one are refused.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ARCH: u32 = 0xC000_003E;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const ARCH: u32 = 0xC000_00B7;

/// Seccomp filter: `socket()` for anything but local sockets fails with EACCES, as do the ways around it
/// (another call convention, io_uring) and reading other processes.
#[cfg(target_os = "linux")]
unsafe fn no_network(devices: bool) {
    const LD: u16 = 0x20; // load a 32-bit word of the call data
    const JEQ: u16 = 0x15;
    const JGE: u16 = 0x35;
    const RET: u16 = 0x06;
    const ALLOW: u32 = 0x7fff_0000;
    const DENY: u32 = 0x0005_0000 | libc::EACCES as u32;
    let f = |code, jt, jf, k| libc::sock_filter { code, jt, jf, k };
    let mut p = [
        f(LD, 0, 0, 4), // call convention
        f(JEQ, 0, 10, ARCH),
        f(LD, 0, 0, 0),            // system call number
        f(JGE, 8, 0, 0x4000_0000), // the x32 variant of every call
        f(JEQ, 7, 0, libc::SYS_io_uring_setup as u32),
        f(JEQ, 6, 0, libc::SYS_ptrace as u32),
        f(JEQ, 5, 0, libc::SYS_process_vm_readv as u32),
        f(JEQ, 0, 3, libc::SYS_socket as u32),
        f(LD, 0, 0, 16), // first argument: address family
        f(JEQ, 1, 0, libc::AF_UNIX as u32),
        f(JEQ, 0, 1, if devices { libc::AF_NETLINK } else { libc::AF_UNIX } as u32),
        f(RET, 0, 0, ALLOW),
        f(RET, 0, 0, DENY),
    ];
    let prog = libc::sock_fprog {
        len: p.len() as u16,
        filter: p.as_mut_ptr(),
    };
    libc::prctl(libc::PR_SET_SECCOMP, 2, &prog as *const _, 0, 0);
}

#[cfg(target_os = "macos")]
pub fn enter(_limit_memory: bool) {
    // The parent starts workers under a sandbox profile that denies networking.
    // SAFETY: plain system calls with valid arguments.
    unsafe {
        libc::setpgid(0, 0);
        let core = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        libc::setrlimit(libc::RLIMIT_CORE, &core);
    }
}
/// On Windows the parent places workers in a job object with a memory limit.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn enter(_limit_memory: bool) {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn network_is_denied_but_files_work() {
        for devices in [false, true] {
            denied(devices);
        }
    }
    fn denied(devices: bool) {
        std::thread::spawn(move || {
            // Seccomp applies to this thread only, so other tests are unaffected.
            unsafe {
                libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
                super::no_network(devices);
            }
            assert_eq!(
                std::net::TcpStream::connect("127.0.0.1:9").unwrap_err().kind(),
                std::io::ErrorKind::PermissionDenied
            );
            // SAFETY: refused before the arguments are read.
            assert_eq!(unsafe { libc::syscall(libc::SYS_io_uring_setup, 1, 0) }, -1);
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(libc::EACCES));
            assert!(std::net::UdpSocket::bind("0.0.0.0:0").is_err());
            // SAFETY: a plain call; the socket ends with the thread's process.
            let hotplug = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, 15) };
            assert_eq!(hotplug >= 0, devices, "only the scanning worker hears about devices");
            assert!(std::os::unix::net::UnixStream::pair().is_ok() && std::fs::read("/proc/self/stat").is_ok());
        })
        .join()
        .unwrap();
    }
}
