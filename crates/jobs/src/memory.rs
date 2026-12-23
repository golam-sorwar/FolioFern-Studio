//! How much memory tasks may take together. A large task waits until enough of it is free.
use ff_core::{Kind, Operation};

const MIB: u64 = 1 << 20;

/// Memory of this computer in MiB, or a careful guess.
pub fn total() -> u64 {
    read().filter(|m| *m > 0).unwrap_or(4096)
}
#[cfg(target_os = "linux")]
fn read() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/meminfo").ok()?;
    let l = s.lines().find(|l| l.starts_with("MemTotal:"))?;
    Some(l.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
}
#[cfg(target_os = "macos")]
fn read() -> Option<u64> {
    let (mut v, mut n) = (0u64, size_of::<u64>());
    // SAFETY: the name ends with a zero byte, and the buffer has the length that is passed.
    let r = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut v).cast(),
            &mut n,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0).then_some(v / MIB)
}
#[cfg(windows)]
fn read() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the structure is plain data and says its own length, as the call requires.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys / MIB)
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn read() -> Option<u64> {
    None
}

/// Memory that could be used right now, in MiB, where the system says so without more effort.
pub fn free() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        let l = s.lines().find(|l| l.starts_with("MemAvailable:"))?;
        Some(l.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: as above.
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullAvailPhys / MIB)
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    None
}

/// Roughly what a task takes at its peak, in MiB. It only decides how many run together, never whether one may run.
pub fn need(steps: &[Operation], bytes: u64) -> u64 {
    use Operation::*;
    // Compressed pictures grow about tenfold when they are opened, and most steps hold two copies.
    // Video and sound are read a little at a time.
    let copies = match steps.first().map(|s| s.kinds().0) {
        Some(Kind::Image) => 24,
        Some(Kind::Media) => 0,
        _ => 4,
    };
    let data = bytes / MIB * copies;
    let extra = steps
        .iter()
        .map(|s| match s {
            OfficeToPdf { .. } | Media { .. } => 700,
            Ocr { .. } | OcrData { .. } => 500,
            RemoveBackground { .. } => 600,
            Redact { .. } => 300,
            _ => 0,
        })
        .max()
        .unwrap_or(0);
    80 + data + extra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_tasks_count_for_more() {
        let read = |s: &str| serde_json::from_str::<Vec<Operation>>(s).unwrap();
        let light = read(r#"[{"op":"grayscale-pdf"}]"#);
        let ocr = read(r#"[{"op":"ocr","languages":["eng"],"mode":"missing"}]"#);
        assert!(need(&ocr, 0) > 3 * need(&light, 0));
        assert!(need(&light, 200 * MIB) > 800);
        assert!(total() > 256);
    }
}
