//! Time-based animation for what GPUI does not animate by itself: a
//! critically damped spring for switches, eased fades for popups and clicks.
//!
//! Rendering reads the clock; while anything is moving, one thread asks GPUI
//! to redraw on a fixed 60 Hz cadence. The cadence matters: posting a redraw
//! as fast as the loop can spin floods the UI thread with frames it cannot
//! render, which reads as stutter. On Windows the thread also asks for a 1 ms
//! timer and above-normal priority, so the sleeps land on time instead of on
//! the default 15.6 ms tick.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::redraw;

/// Switches settle over this long: an iOS-style spring, critically damped,
/// so it starts moving at once and never passes its target.
pub const MOTION_MS: u64 = 250;
/// A popup fades and grows in over this long, and fades out over the next.
pub const POPUP_IN_MS: u64 = 150;
pub const POPUP_OUT_MS: u64 = 90;
/// A click's highlight fades over this long.
pub const PRESS_MS: u64 = 160;
/// One frame at 60 Hz, give or take a millisecond.
const FRAME: Duration = Duration::from_micros(16_666);

static EPOCH: OnceLock<Instant> = OnceLock::new();
/// Redraw until this time, in `now()` milliseconds.
static UNTIL: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Milliseconds since the first call; never 0, so 0 can mean "never".
pub fn now() -> u64 {
    let epoch = *EPOCH.get_or_init(Instant::now);
    epoch.elapsed().as_millis() as u64 + 1
}

/// A critically damped spring from 0 to 1 over about `length` milliseconds
/// for an animation started at `since`: no overshoot, no bounce, 99.5% of
/// the way at `length` and exactly 1 after. `since == 0` is settled.
pub fn settle(since: u64, length: u64) -> f32 {
    /// `(1 + x) e^-x = 0.005` at the end.
    const STIFFNESS: f32 = 7.43;
    if since == 0 || length == 0 {
        return 1.0;
    }
    let t = now().saturating_sub(since) as f32 / length as f32;
    if t >= 1.0 {
        return 1.0;
    }
    let x = STIFFNESS * t;
    1.0 - (1.0 + x) * (-x).exp()
}

/// A cubic ease-out from 0 to 1 over `length` milliseconds for an animation
/// started at `since`: fast away, slowing into the end with no overshoot, and
/// exactly 1 once done. `since == 0` is settled.
pub fn ease_out(since: u64, length: u64) -> f32 {
    if since == 0 || length == 0 {
        return 1.0;
    }
    let t = now().saturating_sub(since) as f32 / length as f32;
    if t >= 1.0 {
        return 1.0;
    }
    let rest = 1.0 - t;
    1.0 - rest * rest * rest
}

/// How strongly a click started at `since` still highlights its control:
/// `1` at the click, fading quickly to 0.
pub fn press(since: u64) -> f32 {
    1.0 - ease_out(since, PRESS_MS)
}

/// Keeps the windows redrawing for `length` milliseconds from now.
pub fn run(length: u64) {
    UNTIL.fetch_max(now() + length, Relaxed);
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("rustcord-anim".into())
        .spawn(|| {
            frame_setup();
            let mut next = Instant::now();
            loop {
                redraw::all_windows();
                next += FRAME;
                let at = Instant::now();
                if next > at {
                    std::thread::sleep(next - at);
                } else {
                    // A render ran long. Drop the missed frames rather than
                    // bursting to catch up.
                    next = at;
                }
                if now() > UNTIL.load(Relaxed) {
                    RUNNING.store(false, Relaxed);
                    // A `run` between the check and the store saw `RUNNING`
                    // still set and left the frames to this thread.
                    if now() > UNTIL.load(Relaxed) || RUNNING.swap(true, Relaxed) {
                        break;
                    }
                }
            }
            // The last frame lands exactly on the end state.
            redraw::all_windows();
        });
    if spawned.is_err() {
        RUNNING.store(false, Relaxed);
        redraw::all_windows();
    }
}

/// Best-effort Windows setup: a 1 ms timer keeps `sleep` honest, and one step
/// above normal keeps the animation thread ahead of background work.
#[cfg(windows)]
fn frame_setup() {
    use std::sync::Once;

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(period: u32) -> u32;
    }

    static TIMER: Once = Once::new();
    TIMER.call_once(|| {
        // SAFETY: no preconditions; the process may ignore the request.
        unsafe {
            timeBeginPeriod(1);
        }
    });

    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    // SAFETY: the pseudo-handle names this thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

#[cfg(not(windows))]
fn frame_setup() {}
