use crate::dither_family::Technique;
use crate::dither_field::*;

#[test]
fn fields_stay_in_range_replay_and_differ() {
    let mut prints = std::collections::BTreeSet::new();
    for field in CellPattern::ALL {
        let mut samples = Vec::new();
        for i in 0..500 {
            let (u, v, t) = ((i % 25) as f32 / 24., (i / 25) as f32 / 19., i as f32 / 60.);
            let s = field.sample(u, v, t);
            assert!((0.0..=1.).contains(&s));
            assert_eq!(s, field.sample(u, v, t));
            samples.push((s * 255.) as u8);
        }
        assert!(prints.insert(samples));
    }
    assert_eq!(prints.len(), 5);
}

#[test]
fn runs_restore_the_field_without_crossing_a_row() {
    let pixels = PixelGrid::new(
        96,
        36,
        CellPattern::Aurora,
        Technique::Bayer4,
        1.,
        DotBloom::Low,
    );
    let mut restored = Vec::new();
    let mut count = 0;
    for run in pixels.runs() {
        assert_eq!(run.x + 96 * run.y, restored.len());
        assert!(run.x + run.len <= 96);
        restored.extend(std::iter::repeat_n(run.level, run.len));
        count += 1;
    }
    assert_eq!(restored, pixels.cells());
    assert!(count < restored.len());
    assert_ne!(identicon("Fox"), identicon("Slate"));
    let slate = identicon("Slate");
    assert!(slate.iter().eq(slate.iter().rev()));
}

#[test]
fn bloom_never_seeds_another_halo_or_overwrites_the_signal() {
    for technique in [Technique::Bayer8, Technique::Atkinson] {
        let bare = PixelGrid::new(90, 32, CellPattern::Waves, technique, 1., DotBloom::Off);
        let lit = PixelGrid::new(90, 32, CellPattern::Waves, technique, 1., DotBloom::High);
        assert_ne!(bare.cells(), lit.cells());
        for (a, b) in bare.cells().iter().zip(lit.cells()) {
            assert!(*a == *b || (*a == 0 && *b <= 160));
        }
    }
    assert_eq!(
        PixelGrid::new(
            0,
            12,
            CellPattern::Noise,
            Technique::Atkinson,
            0.,
            DotBloom::Aura
        )
        .runs()
        .count(),
        0
    );
}
