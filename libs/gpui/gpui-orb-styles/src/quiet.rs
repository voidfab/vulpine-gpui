//! A look's quiet step. Listening in a quiet room (the mic on, nobody talking) a face is not at rest, but all that
//! moves on some looks is slow drift that reads the same drawn on a slower clock. A look listed here declares that
//! step: while the face's last step moved only that drift, [`crate::OrbFace::slow_step`] asks the host for one frame a
//! step in place of every display frame. A voice, a change of state, a beckon, a delight beat or a burst moves more
//! than drift, and the face goes back to every frame.
//!
//! A look joins the table only once `quiet_step_tests` holds it: on its step it is never further from the picture drawn
//! every display frame than the Iris on its chosen step (a twelfth of a second).

use crate::OrbStyle;

/// The looks that declare a quiet step: the look's id and its step, seconds.
pub const QUIET_STEPS: &[(&str, f64)] = &[
    // The classic disc: its flow and its turn at their listening rates.
    ("classic", crate::face::classic::QUIET_STEP_S),
    // The Iris: its ember.
    ("iris", crate::face::iris::ember::STEP_S),
];

/// The quiet step `style` declares, seconds (`None`: it is drawn every display frame while it moves).
pub fn step_for(style: &OrbStyle) -> Option<f64> {
    QUIET_STEPS
        .iter()
        .find(|(id, _)| *id == style.id)
        .map(|(_, step)| *step)
}
