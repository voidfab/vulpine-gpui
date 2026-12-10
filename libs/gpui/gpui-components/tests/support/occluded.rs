//! draw_occluded's verdict on its two rows, in a file of its own so `tests/occluded_verdict.rs` judges it without a
//! window. Pure: the rows, the switch and the screen come in as values; each includer uses a part of it.
#![allow(dead_code)]

use crate::screen::{unseen, ScreenState};

/// NSWindowOcclusionStateVisible.
pub const VISIBLE: usize = 1 << 1;
/// Frames in a second that count as drawing (the display runs 60; GPUI's cap for an inactive window is 30).
pub const DRAWS: u64 = 10;
/// Frames in a second that count as not drawing: one frame may already be in flight when the window hides.
pub const STILL: u64 = 1;

/// What the two rows read: frames drawn in 1 s and the window's occlusion bits, ordered front, then ordered out.
#[derive(Clone, Copy, Debug)]
pub struct Rows {
    pub front: u64,
    pub front_bits: usize,
    pub occluded: u64,
    pub occluded_bits: usize,
}

/// The switch: asked for (`VULPINE_TEST_DRAW_OCCLUDED=1`) and compiled in (`test-draw-occluded`).
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    pub requested: bool,
    pub built: bool,
}

/// The verdict on the two rows: 0 pass, 1 fail, 3 blocked; and why. `screen` is read when the rows end: a run nobody
/// could see says so in its BLOCKED line.
pub fn judge(rows: Rows, switch: Switch, screen: ScreenState) -> (i32, String) {
    let (front, occluded) = (rows.front, rows.occluded);
    let seen = unseen(screen).map_or(String::new(), |why| format!(" ({why})"));
    if front < DRAWS {
        return (
            3,
            format!(
                "BLOCKED: the window drew {front} frames on screen{seen}; this run cannot draw"
            ),
        );
    }
    // A front window without the visible bit is one nobody can see (the lock screen, off every screen). No occlusion
    // change ever comes to stop it (on a MacBook Pro under its lock screen it opened at 0x2000 and drew 128 frames a
    // second in both rows): it may draw through the show intent's grace, and once
    // ordered out it must draw nothing. With the switch on, a locked screen is the live proof, judged below.
    if rows.front_bits & VISIBLE == 0 && !switch.requested {
        let bits = rows.front_bits;
        return if occluded <= STILL {
            (
                0,
                format!(
                    "PASS: the window never read the visible bit (occlusion bits {bits}){seen}; it drew {front} \
                     frames front and {occluded} ordered out"
                ),
            )
        } else {
            (
                1,
                format!(
                    "FAIL: the window never read the visible bit (occlusion bits {bits}){seen}, yet drew {occluded} \
                     frames ordered out ({front} front): nothing stopped its display link"
                ),
            )
        };
    }
    if rows.occluded_bits & VISIBLE != 0 {
        return (
            3,
            "BLOCKED: the ordered-out window still reads the visible bit; it is not occluded here"
                .into(),
        );
    }
    match (switch.requested, switch.built) {
        (true, true) if occluded >= DRAWS => (
            0,
            format!("PASS: the switch is on and the occluded window drew {occluded} frames"),
        ),
        (true, true) => (
            1,
            format!("FAIL: the switch is on but the occluded window drew {occluded} frames"),
        ),
        (true, false) => (
            1,
            format!(
                "FAIL: {}=1 asked to draw while occluded, but this build lacks the test-draw-occluded \
                 feature; the occluded window drew {occluded} frames",
                vulpine_gpui_gate::draw_occluded::ENV
            ),
        ),
        (false, _) if occluded <= STILL => (
            0,
            format!("PASS: the switch is off and the occluded window drew {occluded} frames"),
        ),
        (false, _) => (
            1,
            format!("FAIL: the switch is off but the occluded window drew {occluded} frames"),
        ),
    }
}

/// One measured stretch of a shipped window (the orb's stats rows over `seconds`).
#[derive(Clone, Debug)]
pub struct Stretch {
    pub case: String,
    pub seconds: f64,
    /// Frames drawn over the stretch (the surface's and GPUI's together).
    pub frames: u64,
    pub shown: bool,
    /// The face moves (thinking, speaking); at rest it asks for no frame.
    pub moving: bool,
    /// The window sits on a screen (not past every screen, where it never reads the visible bit).
    pub on_screen: bool,
}

/// The verdict on one stretch: 0 pass, 1 fail; and why. A window nobody can see (hidden, off every screen, under the
/// lock screen, on a sleeping display or with no session) or a face at rest draws nothing (one frame may be in
/// flight); a moving face someone can see draws at least [`DRAWS`] frames a second.
pub fn judge_stretch(stretch: &Stretch, screen: ScreenState) -> (i32, String) {
    let Stretch {
        case,
        seconds,
        frames,
        ..
    } = stretch;
    let per_s = if *seconds > 0.0 {
        *frames as f64 / seconds
    } else {
        0.0
    };
    let still = if !stretch.shown {
        Some("hidden")
    } else if !stretch.moving {
        Some("at rest")
    } else if !stretch.on_screen {
        Some("off every screen")
    } else {
        unseen(screen)
    };
    match still {
        Some(why) if *frames <= STILL => (
            0,
            format!("PASS: {case}: {frames} frames in {seconds:.1} s while {why}"),
        ),
        Some(why) => (
            1,
            format!(
                "FAIL: {case}: {frames} frames in {seconds:.1} s ({per_s:.0} frames a second) while {why}: a \
                 window nobody can see, or a face at rest, draws nothing"
            ),
        ),
        None if per_s >= DRAWS as f64 => (
            0,
            format!("PASS: {case}: {per_s:.0} frames a second, seen"),
        ),
        None => (
            1,
            format!(
                "FAIL: {case}: {per_s:.0} frames a second where someone can see it move (at least {DRAWS})"
            ),
        ),
    }
}
