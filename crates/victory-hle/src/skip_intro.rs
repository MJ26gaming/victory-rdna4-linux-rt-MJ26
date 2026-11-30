//! `VICTORY_SKIP_INTRO=1` (off by default): the title's startup Bink videos
//! jump to their last frame. The executable's `BinkNextFrame` and `BinkWait`
//! imports go through wrappers here until the title first draws its 3D world
//! ([`victory_gpu::world_entered`]); videos after that (cutscenes) play as
//! before. Ported from victory-amd (PR #60 and the runtime hook it switches
//! on, `apps/victory/src/run.rs` `skip_intro`), here through the loader's
//! import wrapping like [`crate::rehydrate_prep`].
//!
//! Bink 2 handle: +0x08 frame count, +0x0C current frame (u32 each).

use std::sync::atomic::{AtomicUsize, Ordering};

/// The video DLL as the executable imports it.
pub const DLL: &str = "Bink2Scarlett.dll";

const OFF_FRAMES: usize = 0x08;
const OFF_FRAME_NUM: usize = 0x0C;

static REAL_WAIT: AtomicUsize = AtomicUsize::new(0);
static REAL_NEXT_FRAME: AtomicUsize = AtomicUsize::new(0);

fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SKIP_INTRO").is_some_and(|v| v == "1"))
}

/// For [`DLL`]'s import `name` bound to `original`: the wrapper to bind
/// instead, when the switch is on.
pub fn wrap(name: &str, original: usize) -> Option<usize> {
    if !enabled() || original == 0 {
        return None;
    }
    let hook = match name {
        "BinkWait" => {
            REAL_WAIT.store(original, Ordering::Release);
            bink_wait as *const () as usize
        }
        "BinkNextFrame" => {
            REAL_NEXT_FRAME.store(original, Ordering::Release);
            bink_next_frame as *const () as usize
        }
        _ => return None,
    };
    tracing::info!(name, "skip-intro: wrapped");
    Some(hook)
}

/// Before the 3D world: never wait for the next frame's time.
extern "system" fn bink_wait(bink: *mut u8) -> i32 {
    if !victory_gpu::world_entered() {
        return 0;
    }
    // SAFETY: the DLL's own `BinkWait`, bound before.
    let real: extern "system" fn(*mut u8) -> i32 =
        unsafe { std::mem::transmute::<usize, _>(REAL_WAIT.load(Ordering::Acquire)) };
    real(bink)
}

/// Before the 3D world: after the frame, the video's current frame set to its last.
extern "system" fn bink_next_frame(bink: *mut u8) {
    // SAFETY: the DLL's own `BinkNextFrame`, bound before.
    let real: extern "system" fn(*mut u8) =
        unsafe { std::mem::transmute::<usize, _>(REAL_NEXT_FRAME.load(Ordering::Acquire)) };
    real(bink);
    if victory_gpu::world_entered() || bink.is_null() {
        return;
    }
    // SAFETY: a live Bink handle; frame count and current frame are u32s at +0x08 / +0x0C.
    unsafe {
        let frames = bink.add(OFF_FRAMES).cast::<u32>().read_unaligned();
        let at = bink.add(OFF_FRAME_NUM).cast::<u32>();
        let now = at.read_unaligned();
        if (2..=100_000).contains(&frames) && now < frames {
            at.write_unaligned(frames);
            tracing::info!(frames, from = now, "skip-intro: startup video run to its end");
        }
    }
}
