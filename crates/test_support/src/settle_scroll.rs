//! Waits for wheel-scroll inertia to finish in a [`Win32Harness`] window.
//!
//! Inertia decays with the wall clock, so a fixed number of back-to-back
//! timer ticks can finish while the view is still coasting. A test that then
//! records the scroll offset compares against a position the view is already
//! leaving, and fails intermittently on a busy machine.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::WM_TIMER;

use crate::Win32Harness;

const SCROLL_ANIM_TIMER_ID: usize = 1;
const TICK_INTERVAL: Duration = Duration::from_millis(8);
const STILL_FOR: Duration = Duration::from_millis(120);
const TIMEOUT: Duration = Duration::from_secs(10);

/// Tick the scroll animation until the focused view has stopped moving, then
/// paint twice so the settled offset is what the window shows.
///
/// # Panics
///
/// Panics when the view is still moving after ten seconds.
pub fn settle_scroll(harness: &Win32Harness) {
    let started = Instant::now();
    let mut last_scroll = harness.view_scroll_y_dip();
    let mut last_move = Instant::now();
    while last_move.elapsed() < STILL_FOR {
        assert!(started.elapsed() < TIMEOUT, "scroll never settled");
        std::thread::sleep(TICK_INTERVAL);
        harness.send_message(WM_TIMER, WPARAM(SCROLL_ANIM_TIMER_ID), LPARAM(0));
        let scroll = harness.view_scroll_y_dip();
        if scroll != last_scroll {
            last_scroll = scroll;
            last_move = Instant::now();
        }
    }
    harness.wait_for_paint();
    harness.wait_for_paint();
}
