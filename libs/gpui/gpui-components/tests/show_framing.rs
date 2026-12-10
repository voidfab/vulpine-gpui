//! The show's model properties with no window. `show::model_framing` draws the show fox off screen (a wgpu device of
//! its own) at view sizes like the on-screen rows', lighting off and on, through its sway, and samples the sway at 12
//! frames a second for the motion properties; each property must hold on the real states and catch its planted canary
//! (a model off centre, tiny, cropped; a look shown only on; a frozen clip, a skipped pose, a drift out of view).
//! surface3d and surface3d_producer run the same check as their first case on screen.

#[path = "show/mod.rs"]
mod show;

use show::checks::{self, MODEL_PROPERTIES};

#[test]
fn the_fox_is_framed_and_moves_like_a_show() {
    // a small, a large and a square-ish view, in pixels at 2x
    let sizes = [(480, 360), (1440, 1000), (640, 480)];
    let (run, canary) = show::model_framing(&sizes).expect("the fox drew off screen");
    let (verdict, lines) = checks::verdict(&MODEL_PROPERTIES, &run, &canary);
    println!(
        "RECORD {}",
        serde_json::json!({"run": run.to_json(), "canary": canary.to_json()})
    );
    assert_eq!(verdict, "PASS", "{lines:#?}");
}
