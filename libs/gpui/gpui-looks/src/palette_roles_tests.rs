//! The palette roles' CPU twin: each role lands where its name says, on the fox, Nord and the Game Boy's greens, and the
//! WGSL prelude defines every role the twin has.

use super::{hue_turn, vivid, Pal3, ROLES};
use crate::color::{decode, linear_srgb_to_oklab};
use crate::palette::PeriodPalette;

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

fn pal(p: PeriodPalette) -> Pal3 {
    Pal3::from_srgb(&p.colors()).expect("a palette has colors")
}

fn srgb(hex: u32) -> [f32; 3] {
    [(hex >> 16) & 0xff, (hex >> 8) & 0xff, hex & 0xff].map(|c| decode(c as f32 / 255.0))
}

#[test]
fn the_fox_reads_as_ground_orange_and_cream() {
    let fox = pal(PeriodPalette::Fox);
    // the ground is the darkest, the cream the lightest, and the fox orange (more chromatic than the ember) the middle
    assert!(near(fox.dark, srgb(0x05070d)), "{:?}", fox.dark);
    assert!(near(fox.light, srgb(0xf2ecdc)), "{:?}", fox.light);
    assert!(near(fox.mid, srgb(0xff8a3d)), "{:?}", fox.mid);
}

#[test]
fn at_luma_runs_dark_middle_light_and_loop3_comes_back() {
    for p in [
        PeriodPalette::Fox,
        PeriodPalette::Nord,
        PeriodPalette::GameBoy,
    ] {
        let r = pal(p);
        assert!(near(r.at_luma(0.0), r.dark), "{p:?}");
        assert!(near(r.at_luma(0.5), r.mid), "{p:?}");
        assert!(near(r.at_luma(1.0), r.light), "{p:?}");
        assert!(near(r.at_luma(-3.0), r.dark), "{p:?}: clamped");
        assert!(near(r.loop3(0.0), r.dark), "{p:?}");
        assert!(near(r.loop3(1.0 / 3.0), r.mid), "{p:?}");
        assert!(near(r.loop3(2.0 / 3.0), r.light), "{p:?}");
        assert!(near(r.loop3(1.0), r.dark), "{p:?}: no seam");
        assert!(near(r.loop3(2.25), r.loop3(0.25)), "{p:?}: wraps");
        // lightness rises along at_luma
        let l = |c| linear_srgb_to_oklab(c).l;
        assert!(l(r.at_luma(0.25)) < l(r.at_luma(0.75)), "{p:?}");
    }
}

#[test]
fn lift_and_lower_move_toward_the_light_and_the_dark() {
    let r = pal(PeriodPalette::Nord);
    let c = [0.2, 0.4, 0.1];
    assert!(near(r.lift(c, 0.0), c));
    assert!(near(r.lift(c, 1.0), r.light));
    assert!(near(r.lower(c, 1.0), r.dark));
    let l = |c| linear_srgb_to_oklab(c).l;
    assert!(l(r.lift(c, 0.5)) > l(c) && l(r.lower(c, 0.5)) < l(c));
}

#[test]
fn vivid_scales_chroma_and_hue_turn_keeps_it() {
    let c = srgb(0xff8a3d);
    let lab = linear_srgb_to_oklab;
    let chroma = |c| {
        let o = lab(c);
        (o.a * o.a + o.b * o.b).sqrt()
    };
    assert!(chroma(vivid(c, -1.0)) < 1e-3, "-1 is grey");
    assert!(near(vivid(c, 0.0), c));
    assert!(
        (lab(vivid(c, -0.5)).l - lab(c).l).abs() < 1e-3,
        "lightness kept"
    );
    assert!(near(hue_turn(c, 1.0), c), "a full turn");
    let turned = hue_turn(c, 0.5);
    assert!((chroma(turned) - chroma(c)).abs() < 1e-3 && !near(turned, c));
}

#[test]
fn small_palettes_still_have_three_roles() {
    let one = Pal3::from_srgb(&[[0.5, 0.5, 0.5]]).expect("one color");
    assert_eq!(one.dark, one.light);
    let two = Pal3::from_srgb(&[[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]).expect("two colors");
    let l = linear_srgb_to_oklab(two.mid).l;
    assert!((l - 0.5).abs() < 1e-3, "the midpoint: {l}");
    assert!(Pal3::from_srgb(&[]).is_none());
}

#[test]
fn the_prelude_defines_every_role() {
    for role in ROLES {
        assert!(
            crate::registry::PRELUDE.contains(&format!("fn {role}(")),
            "{role}"
        );
    }
}
