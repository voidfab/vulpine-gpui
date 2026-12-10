//! High contrast over any token file: [`high`] takes a [`Theme`] and returns the same file with its words, lines and
//! edges moved away from its grounds until each stands a stated WCAG ratio over them. It is a mode over a palette, not
//! a palette: Fox stays Fox and Slate stays Slate, dark or light, and a token file the kit does not ship gets the same
//! treatment. A color that already stands its ratio is not touched, so the hues stay.
//!
//! The floors (WCAG 2.2 relative-luminance contrast, [`crate::theme::contrast`]):
//!
//! - words over the grounds (the page, the sidebar, a raised row): [`WORDS`], 7:1 (AAA, 1.4.6; AA asks 4.5:1);
//! - words over a fill (a quiet button, a chip, the open entry, the primary step, a confirm card): [`ON_FILL`],
//!   4.5:1 (AA, 1.4.3);
//! - a control's edge, the focus ink and a chart's marks: [`MARKS`], 3:1 (1.4.11);
//! - the lines between rows and around cards and controls: [`LINES`], 3:1 too. The quiet fill under words (a chosen
//!   row, a chip, the selected segment) is its own token now ([`crate::theme::UiTokens::quiet`]): it keeps the plain
//!   file's line, so the words over it keep [`ON_FILL`] without going near white;
//! - a disabled control's words: [`DISABLED`], 3:1 (WCAG exempts them; high contrast still lets them be read).
//!
//! gpui-component's own controls (buttons, the scrollbar, the focus ring) take the same floors through
//! [`components`]; macOS's Increase contrast is read by [`system_increase_contrast`].
//!
//! Library-shaped: a token file in, a token file out; nothing here knows a window.

pub mod components;

use gpui::Rgba;

use crate::theme::{contrast, hex, Theme};

/// Words over a ground.
pub const WORDS: f64 = 7.0;
/// Words over a fill.
pub const ON_FILL: f64 = 4.5;
/// A control's edge, the focus ink, a chart's marks.
pub const MARKS: f64 = 3.0;
/// The lines between rows and around cards and controls (was 2:1 while a line was also the quiet fill).
pub const LINES: f64 = 3.0;
/// A disabled control's words.
pub const DISABLED: f64 = 3.0;

/// How many steps a color takes toward white or black at most.
const STEPS: u16 = 64;

fn bytes(c: Rgba) -> [f32; 3] {
    // A wide-gamut token's channels can sit outside 0..=1: its sRGB side is what the ratio is measured on.
    [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round())
}

fn color(b: [f32; 3]) -> Rgba {
    Rgba {
        r: b[0] / 255.0,
        g: b[1] / 255.0,
        b: b[2] / 255.0,
        a: 1.0,
    }
}

fn token(c: Rgba) -> String {
    let b = bytes(c);
    format!("#{:02x}{:02x}{:02x}", b[0] as u8, b[1] as u8, b[2] as u8)
}

/// The least ratio `ink` stands over any of `grounds` (infinite over none).
pub fn least(ink: Rgba, grounds: &[Rgba]) -> f64 {
    grounds
        .iter()
        .map(|g| contrast(ink, *g))
        .fold(f64::INFINITY, f64::min)
}

/// `ink` as it is when it already stands `floor`:1 over every one of `grounds`; else moved toward white or black
/// (whichever stands further from them) in 64 even steps, stopping at the first that does. The pole itself when no
/// step does (grounds on both sides of the middle).
pub fn lift(ink: Rgba, grounds: &[Rgba], floor: f64) -> Rgba {
    let ink = color(bytes(ink));
    if least(ink, grounds) >= floor {
        return ink;
    }
    let (white, black) = (color([255.0; 3]), color([0.0; 3]));
    let pole = if least(white, grounds) >= least(black, grounds) {
        white
    } else {
        black
    };
    let (from, to) = (bytes(ink), bytes(pole));
    for step in 1..=STEPS {
        let t = f32::from(step) / f32::from(STEPS);
        let at = color([0, 1, 2].map(|i| (from[i] + (to[i] - from[i]) * t).round()));
        if least(at, grounds) >= floor {
            return at;
        }
    }
    pole
}

fn lift_token(token_in: &mut String, grounds: &[Rgba], floor: f64) {
    *token_in = token(lift(hex(token_in), grounds, floor));
}

/// `theme` in high contrast: the window's roles (`ui`), the palette the cards and tiles read (`color`) and the
/// charts' marks (`chart`) at the module's floors. The grounds, the fills, the fonts and the spacing are the
/// file's own; the wide-gamut accent is dropped (the lifted sRGB line is the one that was measured).
pub fn high(mut theme: Theme) -> Theme {
    let ui = &mut theme.ui;
    let grounds = [hex(&ui.sunken), hex(&ui.ground), hex(&ui.raised)];
    // The quiet fill keeps the plain line; the line itself is lifted.
    if ui.quiet.is_none() {
        ui.quiet = Some(ui.line.clone());
    }
    lift_token(&mut ui.line, &grounds, LINES);
    for edge in [
        &mut ui.edge,
        &mut ui.active_edge,
        &mut ui.warn_edge,
        &mut ui.bad_edge,
        &mut ui.accent_solid,
    ] {
        lift_token(edge, &grounds, MARKS);
    }
    let fills = [
        hex(ui.quiet()),
        hex(&ui.active),
        hex(&ui.primary),
        hex(&ui.confirm_ground),
        hex(&ui.ok_ground),
        hex(&ui.warn_ground),
        hex(&ui.bad_ground),
    ];
    for word in [
        &mut ui.muted,
        &mut ui.hint,
        &mut ui.soft,
        &mut ui.plain,
        &mut ui.strong,
        &mut ui.accent,
        &mut ui.ok,
        &mut ui.warn,
        &mut ui.bad,
        &mut ui.info,
    ] {
        lift_token(word, &grounds, WORDS);
        lift_token(word, &fills, ON_FILL);
    }
    // A switch's knob over both its tracks (the line off, the accent on): the sunken ground, moved if it must be.
    if ui.knob.is_none() {
        let tracks = [hex(&ui.line), hex(&ui.accent)];
        ui.knob = Some(token(lift(hex(&ui.sunken), &tracks, MARKS)));
    }

    let c = &mut theme.color;
    let grounds = [hex(&c.page), hex(&c.card)];
    lift_token(&mut c.border, &grounds, LINES);
    lift_token(&mut c.focus, &grounds, MARKS);
    let fills = [hex(&c.button)];
    for word in [
        &mut c.text,
        &mut c.text_soft,
        &mut c.muted,
        &mut c.hint,
        &mut c.error,
        &mut c.ok,
    ] {
        lift_token(word, &grounds, WORDS);
        lift_token(word, &fills, ON_FILL);
    }

    let k = &mut theme.chart;
    for mark in [&mut k.line, &mut k.guide, &mut k.warn]
        .into_iter()
        .chain(k.series.iter_mut())
    {
        lift_token(mark, &grounds, MARKS);
    }
    k.accent_wide = None;
    theme
}

/// What [`high`] measured on a file: the least ratio of each kind (the tests hold them to the floors, and a report
/// states them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    /// The window's words over its grounds.
    pub words: f64,
    /// The window's words over its fills (the quiet fill among them).
    pub on_fill: f64,
    /// The control edges over the grounds.
    pub marks: f64,
    /// The lines over the grounds.
    pub lines: f64,
}

/// The least ratios of `theme`'s window roles (`ui`), as [`high`] reads them.
pub fn measure(theme: &Theme) -> Measured {
    let ui = &theme.ui;
    let grounds = [hex(&ui.sunken), hex(&ui.ground), hex(&ui.raised)];
    let fills = [
        hex(ui.quiet()),
        hex(&ui.active),
        hex(&ui.primary),
        hex(&ui.confirm_ground),
        hex(&ui.ok_ground),
        hex(&ui.warn_ground),
        hex(&ui.bad_ground),
    ];
    let words = [
        &ui.muted, &ui.hint, &ui.soft, &ui.plain, &ui.strong, &ui.accent, &ui.ok, &ui.warn,
        &ui.bad, &ui.info,
    ];
    let edges = [
        &ui.edge,
        &ui.active_edge,
        &ui.warn_edge,
        &ui.bad_edge,
        &ui.accent_solid,
    ];
    let over = |tokens: &[&String], under: &[Rgba]| {
        tokens
            .iter()
            .map(|t| least(hex(t), under))
            .fold(f64::INFINITY, f64::min)
    };
    Measured {
        words: over(&words, &grounds),
        on_fill: over(&words, &fills),
        marks: over(&edges, &grounds),
        lines: least(hex(&ui.line), &grounds),
    }
}

/// Whether macOS or iOS asks for more contrast (System Settings, Accessibility, Display, Increase contrast); `false`
/// where it cannot be read. A window asks it once and again when it cares (a page or a look change), never per frame.
pub fn system_increase_contrast() -> bool {
    #[cfg(target_os = "macos")]
    {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        // SAFETY: `accessibilityDisplayShouldIncreaseContrast` is an NSWorkspace instance method taking no argument
        // and returning BOOL on every macOS the kit builds for (10.10+); objc2 checks the return encoding.
        unsafe { objc2::msg_send![&*workspace, accessibilityDisplayShouldIncreaseContrast] }
    }
    #[cfg(target_os = "ios")]
    {
        // iOS's Settings, Accessibility, Display & Text Size, Increase Contrast (UIKit calls it "darker system
        // colors"). A C function in UIKit, declared here so the kit takes no new dependency.
        #[link(name = "UIKit", kind = "framework")]
        unsafe extern "C-unwind" {
            fn UIAccessibilityDarkerSystemColorsEnabled() -> bool;
        }
        // SAFETY: a plain C function with no argument returning BOOL (a Rust `bool` on arm64 iOS); UIKit asks for it on the main thread.
        unsafe { UIAccessibilityDarkerSystemColorsEnabled() }
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{LIGHT_TOKEN_FILES, TOKEN_FILES};

    /// The kit's own controls stand their floors in high contrast on every shipped file: a text field (its edge 3:1,
    /// its words and placeholder 7:1), a segmented strip (its edge 3:1, the chosen segment's words 4.5:1 over the quiet
    /// fill, the others' 7:1) and a switch (both tracks 3:1 over the row, the knob 3:1 over either track). Before the
    /// fix the strip's edge and the off track were lines at 2:1, and the knob was the words' ink on the accent (under
    /// 2:1).
    #[test]
    fn the_kits_own_field_strip_and_switch_meet_theirs_in_high_contrast() {
        use crate::theme::contrast as ratio;
        for (name, plain) in shipped() {
            let t = high(plain);
            let u = &t.ui;
            let (sunken, ground, raised) = (hex(&u.sunken), hex(&u.ground), hex(&u.raised));
            // The field (`field.rs`): an edge on the page, its words and its placeholder.
            assert!(ratio(hex(&u.edge), ground) >= MARKS, "{name}: field edge");
            assert!(ratio(hex(&u.plain), ground) >= WORDS, "{name}: field words");
            assert!(ratio(hex(&u.muted), ground) >= WORDS, "{name}: placeholder");
            // The strip (`segmented.rs`): its edge on the sunken ground, the chosen one's words on the quiet fill.
            assert!(ratio(hex(&u.line), sunken) >= MARKS, "{name}: strip edge");
            assert!(
                ratio(hex(&u.strong), hex(u.quiet())) >= ON_FILL,
                "{name}: chosen"
            );
            assert!(ratio(hex(&u.hint), sunken) >= WORDS, "{name}: the others");
            // The switch (`settings_group.rs`), drawn as its ink says.
            let ink = crate::settings_group::SettingsInk::of(&t);
            for (state, track, knob_plain) in
                [("off", ink.line, ink.hint), ("on", ink.accent, ink.plain)]
            {
                let knob = ink.knob.unwrap_or(knob_plain);
                assert!(ratio(track, raised) >= MARKS, "{name}: {state} track");
                assert!(
                    ratio(knob, track) >= MARKS,
                    "{name}: {state} knob {knob:?} on {track:?}"
                );
            }
        }
    }

    /// Every line token of every shipped file stands 3:1 over its grounds in high contrast (the window's line and
    /// edges, the card palette's border, the charts' guide), and the quiet fill under words keeps the plain file's
    /// line. Before the fix: the lines stopped at 2:1 because the line was also the quiet fill.
    #[test]
    fn every_line_meets_three_to_one_and_the_quiet_fill_stays_quiet() {
        for (name, plain) in shipped() {
            let t = high(plain.clone());
            let ui = [hex(&t.ui.sunken), hex(&t.ui.ground), hex(&t.ui.raised)];
            for (role, line) in [
                ("ui.line", &t.ui.line),
                ("ui.edge", &t.ui.edge),
                ("ui.active_edge", &t.ui.active_edge),
            ] {
                assert!(least(hex(line), &ui) >= 3.0, "{name}: {role} {line}");
            }
            let cards = [hex(&t.color.page), hex(&t.color.card)];
            for (role, line) in [
                ("color.border", &t.color.border),
                ("chart.guide", &t.chart.guide),
            ] {
                assert!(least(hex(line), &cards) >= 3.0, "{name}: {role} {line}");
            }
            assert_eq!(
                hex(t.ui.quiet()),
                hex(&plain.ui.line),
                "{name}: the quiet fill is the plain line"
            );
            // Drawn through the constants: a line is the lifted line, a quiet fill the plain one.
            crate::theme::set_active(Some(&t));
            let (line, quiet) = (
                crate::theme::rgb(crate::theme::role::LINE),
                crate::theme::rgb(crate::theme::role::QUIET),
            );
            crate::theme::set_active(None);
            assert_eq!(line, hex(&t.ui.line), "{name}");
            assert_eq!(quiet, hex(&plain.ui.line), "{name}");
        }
        // With no palette the quiet fill is slate-800, as it was.
        crate::theme::set_active(None);
        assert_eq!(
            crate::theme::rgb(crate::theme::role::QUIET),
            crate::theme::rgb(crate::theme::SLATE_800)
        );
    }

    fn shipped() -> Vec<(&'static str, Theme)> {
        TOKEN_FILES
            .iter()
            .chain(LIGHT_TOKEN_FILES.iter())
            .map(|(name, _)| (*name, Theme::named(name).expect("a shipped file")))
            .collect()
    }

    /// Every shipped token file in high contrast stands the module's floors, dark and light, and the plain file does
    /// not (so the mode changes what is drawn).
    #[test]
    fn every_shipped_file_meets_the_floors_in_high_contrast() {
        for (name, plain) in shipped() {
            let before = measure(&plain);
            let after = measure(&high(plain.clone()));
            assert!(after.words >= WORDS, "{name}: words {after:?}");
            assert!(after.on_fill >= ON_FILL, "{name}: on a fill {after:?}");
            assert!(after.marks >= MARKS, "{name}: marks {after:?}");
            assert!(after.lines >= LINES, "{name}: lines {after:?}");
            assert!(
                before.words < WORDS && before.lines < LINES,
                "{name}: the plain file already stands them: {before:?}"
            );
            assert_ne!(high(plain.clone()).ui, plain.ui, "{name}");
        }
    }

    /// The palette the cards read and the charts' marks stand theirs too.
    #[test]
    fn the_card_palette_and_the_chart_marks_meet_theirs() {
        for (name, plain) in shipped() {
            let t = high(plain);
            let grounds = [hex(&t.color.page), hex(&t.color.card)];
            for word in [
                &t.color.text,
                &t.color.text_soft,
                &t.color.muted,
                &t.color.hint,
                &t.color.error,
                &t.color.ok,
            ] {
                assert!(least(hex(word), &grounds) >= WORDS, "{name}: {word}");
            }
            assert!(least(hex(&t.color.border), &grounds) >= LINES, "{name}");
            assert!(least(hex(&t.color.focus), &grounds) >= MARKS, "{name}");
            for mark in [&t.chart.line, &t.chart.guide, &t.chart.warn]
                .into_iter()
                .chain(t.chart.series.iter())
            {
                assert!(least(hex(mark), &grounds) >= MARKS, "{name}: {mark}");
            }
            assert_eq!(t.chart.accent_wide, None, "{name}");
        }
    }

    /// The mode keeps what it need not move: the grounds, the fills, the fonts and the spacing are the file's own,
    /// a color that already stands its floor is not touched, and a file already in high contrast is left as it is.
    #[test]
    fn high_contrast_moves_only_what_falls_short() {
        for (name, plain) in shipped() {
            let t = high(plain.clone());
            assert_eq!(
                (&t.ui.sunken, &t.ui.ground, &t.ui.raised),
                (&plain.ui.sunken, &plain.ui.ground, &plain.ui.raised),
                "{name}"
            );
            assert_eq!(
                (&t.ui.active, &t.ui.primary, &t.ui.ok_ground),
                (&plain.ui.active, &plain.ui.primary, &plain.ui.ok_ground),
                "{name}"
            );
            assert_eq!((&t.font, &t.space), (&plain.font, &plain.space), "{name}");
            assert_eq!(
                hex(&t.ui.strong),
                hex(&plain.ui.strong),
                "{name}: headings stand already"
            );
            assert_eq!(high(t.clone()), t, "{name}: twice is once");
        }
    }

    #[test]
    fn lift_goes_toward_the_far_pole_and_stops_at_the_floor() {
        let (dark, light) = (hex("#0f1216"), hex("#f7f5f2"));
        let grey = hex("#808080");
        let up = lift(grey, &[dark], WORDS);
        assert!(up.r > grey.r && contrast(up, dark) >= WORDS, "{up:?}");
        // The first step that stands it: one step back does not.
        assert!(contrast(up, dark) < WORDS + 0.6, "{up:?}");
        let down = lift(grey, &[light], WORDS);
        assert!(
            down.r < grey.r && contrast(down, light) >= WORDS,
            "{down:?}"
        );
        assert_eq!(lift(hex("#ffffff"), &[dark], WORDS), hex("#ffffff"));
        // A wide-gamut token is measured on its sRGB side.
        let wide = hex("oklch(0.726 0.215 43.2)");
        let lifted = lift(wide, &[dark], WORDS);
        assert!((0.0..=1.0).contains(&lifted.g) && contrast(lifted, dark) >= WORDS);
    }
}
