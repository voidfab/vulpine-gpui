//! The output stage holds a recipe the loader would refuse: whatever gain reaches the soft clip,
//! every sample comes out finite and within full scale.

use super::*;
use crate::cue::Emphasis;

#[test]
fn a_master_gain_of_a_million_renders_finite_samples_within_full_scale() {
    let renderer = Renderer::new(48_000);
    let theme = SoundTheme::default_palette().with_master_gain(1e6);
    for cue in Cue::ALL {
        for emphasis in Emphasis::ALL {
            for samples in renderer.render_stereo(&theme, cue, &Play::new(emphasis)) {
                assert!(!samples.is_empty(), "{cue} {emphasis}");
                for (i, sample) in samples.iter().enumerate() {
                    assert!(
                        sample.is_finite() && sample.abs() <= 1.0,
                        "{cue} {emphasis} sample {i} is {sample}"
                    );
                }
            }
        }
    }
}
