//! `VICTORY_MADV_COLLAPSE` (off by default; Linux under Wine/Proton only):
//! keeps the private 32-bit graphics heap (`VICTORY_PORT_PRIVATE`) backed by
//! 2 MiB pages. Under memory pressure the kernel splits its huge pages
//! (swapped-out pieces, reclaim), which shows as the slow runs: far more
//! address translations for the card's reads of the heap. A thread checks
//! the heap's `AnonHugePages` every few seconds and, when some of it is
//! split, asks the kernel to rebuild it with `madvise(MADV_COLLAPSE)`
//! (Linux 6.1), which no sysfs setting needs.
//!
//! - `VICTORY_MADV_COLLAPSE=<seconds>`: check every `seconds` (at least 5),
//!   collapse when at least 4 MiB of the heap is in small pages.
//! - `VICTORY_MADV_COLLAPSE=watch`: check every 30 s and log, change nothing
//!   (the control for an A/B).
//!
//! Wine and Proton catch system calls made from Windows code (Linux syscall
//! user dispatch; a `syscall` there is taken for an NT one). The dispatch
//! selector is the byte at TEB+0x340, the one ntdll itself sets to allow
//! around its own calls; [`linux3`] does the same around one `syscall`. A
//! `getpid` through it must name this executable in `/proc/<pid>/cmdline`
//! before anything else is called. (`Z:\proc\self` is not this process:
//! Wine's server opens files, so it is the server's.)

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Watch,
    Every(u64),
}

fn mode() -> Option<Mode> {
    let v = std::env::var("VICTORY_MADV_COLLAPSE").ok()?;
    match v.trim() {
        "" | "0" => None,
        "watch" => Some(Mode::Watch),
        s => s.parse::<u64>().ok().map(|n| Mode::Every(n.max(5))),
    }
}

const SYS_MADVISE: usize = 28;
const SYS_GETPID: usize = 39;
const MADV_COLLAPSE: usize = 25;
const HUGE: usize = 2 << 20;
/// Collapsed a piece at a time, so that no one call holds the heap long.
const CHUNK: usize = 16 << 20;

/// A Linux system call of up to three arguments from Windows code: the
/// syscall-user-dispatch selector (TEB+0x340) set to allow around it and
/// put back after. Returns the result and the selector as it was.
///
/// # Safety
/// Under Wine or Proton on x86-64 Linux; the call itself must be harmless.
unsafe fn linux3(nr: usize, a: usize, b: usize, c: usize) -> (isize, u8) {
    let ret: isize;
    let old: usize;
    // SAFETY: by the caller. The kernel keeps r8 across `syscall`; rcx and
    // r11 it uses.
    unsafe {
        core::arch::asm!(
            "movzx r8d, byte ptr gs:[0x340]",
            "mov byte ptr gs:[0x340], 0",
            "syscall",
            "mov byte ptr gs:[0x340], r8b",
            inlateout("rax") nr as isize => ret,
            in("rdi") a,
            in("rsi") b,
            in("rdx") c,
            out("r8") old,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    (ret, old as u8)
}

/// Our Linux process id, when the selector is Wine's and the id checks out.
fn linux_pid() -> Option<isize> {
    // SAFETY: getpid changes nothing.
    let (pid, selector) = unsafe { linux3(SYS_GETPID, 0, 0, 0) };
    if selector > 1 || pid <= 0 {
        tracing::warn!(pid, selector, "madv collapse: system calls not as expected; off");
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_name()?.to_string_lossy().to_lowercase();
    let cmdline = std::fs::read(format!(r"Z:\proc\{pid}\cmdline")).unwrap_or_default();
    if !String::from_utf8_lossy(&cmdline).to_lowercase().contains(&name) {
        tracing::warn!(pid, selector, "madv collapse: getpid does not name this executable; off");
        return None;
    }
    Some(pid)
}

/// `Rss` and `AnonHugePages` (kB) of the mappings that overlap `[b, e)`.
fn huge_kb(pid: isize, b: usize, e: usize) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string(format!(r"Z:\proc\{pid}\smaps")).ok()?;
    let (mut rss, mut huge, mut inside) = (0, 0, false);
    for line in text.lines() {
        let range = line
            .split_once(' ')
            .and_then(|(r, _)| r.split_once('-'))
            .and_then(|(x, y)| Some((usize::from_str_radix(x, 16).ok()?, usize::from_str_radix(y, 16).ok()?)));
        if let Some((x, y)) = range {
            inside = x < e && y > b;
            continue;
        }
        if !inside {
            continue;
        }
        let value = |p: &str| line.strip_prefix(p).and_then(|r| r.trim().trim_end_matches(" kB").parse::<u64>().ok());
        if let Some(v) = value("Rss:") {
            rss += v;
        } else if let Some(v) = value("AnonHugePages:") {
            huge += v;
        }
    }
    Some((rss, huge))
}

static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the thread for the heap `[base, base + bytes)`, once, when the
/// switch is on.
pub(crate) fn start(base: usize, bytes: usize) {
    let Some(mode) = mode() else { return };
    if !crate::modules::xmem::on_wine() || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("madv-collapse".into()).spawn(move || run(mode, base, bytes));
}

fn run(mode: Mode, base: usize, bytes: usize) {
    let Some(pid) = linux_pid() else { return };
    // The 2 MiB blocks inside the heap.
    let (b, e) = ((base + HUGE - 1) & !(HUGE - 1), (base + bytes) & !(HUGE - 1));
    let every = match mode {
        Mode::Watch => 30,
        Mode::Every(n) => n,
    };
    tracing::info!(pid, base = format_args!("{base:#x}"), bytes, every, collapse = mode != Mode::Watch, "madv collapse: watching the private graphics heap");
    let (mut calls, mut gained, mut spent) = (0u64, 0i64, Duration::ZERO);
    loop {
        std::thread::sleep(Duration::from_secs(every));
        let Some((rss, huge)) = huge_kb(pid, b, e) else { continue };
        let small = rss.saturating_sub(huge);
        if mode == Mode::Watch || small < 4096 {
            tracing::info!(rss_kb = rss, huge_kb = huge, "madv collapse: heap pages");
            continue;
        }
        let t = Instant::now();
        let (mut ok, mut failed, mut first_error) = (0u32, 0u32, 0isize);
        let mut at = b;
        while at < e {
            let len = CHUNK.min(e - at);
            // SAFETY: a range of our own heap; MADV_COLLAPSE moves the
            // pages' bytes to huge pages and changes nothing they hold.
            let (r, _) = unsafe { linux3(SYS_MADVISE, at, len, MADV_COLLAPSE) };
            if r == 0 {
                ok += 1;
            } else {
                failed += 1;
                if first_error == 0 {
                    first_error = -r;
                }
            }
            at += len;
        }
        let took = t.elapsed();
        let after = huge_kb(pid, b, e).map_or(0, |(_, h)| h);
        calls += 1;
        gained += after as i64 - huge as i64;
        spent += took;
        tracing::info!(
            rss_kb = rss,
            huge_kb_before = huge,
            huge_kb_after = after,
            ms = format_args!("{:.2}", took.as_secs_f64() * 1e3),
            chunks_ok = ok,
            chunks_failed = failed,
            first_errno = first_error,
            calls,
            gained_kb = gained,
            total_ms = format_args!("{:.1}", spent.as_secs_f64() * 1e3),
            "madv collapse: heap collapsed"
        );
    }
}
