//! The on-screen rows and what each shows: the claim in plain words, the scene that draws the real feature it guards,
//! what its live numbers mean and the properties it is held to. The HUD reads its words from here;
//! `tests/show_registry.rs` holds every on-screen test to an entry.

#![allow(dead_code)]

use super::checks::{MODEL_PROPERTIES, TEXT_PROPERTIES};

/// One live number on the HUD and what it means.
pub struct Measure {
    pub name: &'static str,
    pub means: &'static str,
}

pub struct Row {
    /// The test target (`tests/<test>.rs`).
    pub test: &'static str,
    pub title: &'static str,
    /// What the row proves, in plain words.
    pub claim: &'static str,
    /// What its windows draw.
    pub scene: &'static str,
    /// What they drew before (the `--plain` rollback).
    pub scene_plain: &'static str,
    /// Looks the row shows both off and on (`shaderOnOffShown`).
    pub looks: &'static [&'static str],
    pub measures: &'static [Measure],
    pub properties: &'static [&'static str],
    /// The HUD as a strip along the screen's bottom (the row's windows take the rest of it).
    pub strip: bool,
}

const TEXT: &[&str] = &TEXT_PROPERTIES;
const MODEL_AND_TEXT: &[&str] = &[
    MODEL_PROPERTIES[0],
    MODEL_PROPERTIES[1],
    MODEL_PROPERTIES[2],
    MODEL_PROPERTIES[3],
    MODEL_PROPERTIES[4],
    MODEL_PROPERTIES[5],
    TEXT_PROPERTIES[0],
    TEXT_PROPERTIES[1],
    TEXT_PROPERTIES[2],
    TEXT_PROPERTIES[3],
    TEXT_PROPERTIES[4],
];

/// Every test that opens a window on the screen and so runs as a show.
pub const ON_SCREEN: [&str; 6] = [
    "surface3d",
    "surface3d_producer",
    "draw_occluded",
    "close_release",
    "gallery_focus",
    "idle_wakeups",
];

pub static ROWS: [Row; 6] = [
    Row {
        test: "surface3d",
        title: "3D views glued to their slots",
        claim: "Two 3D views stay glued to their slots while the window takes 7 sizes, and no frame copies a picture.",
        scene: "A low-poly fox, framed to its own bounds: lighting off on the left, on at the right",
        scene_plain: "two views cleared to a pulsing colour",
        looks: &["lighting"],
        measures: &[
            Measure {
                name: "off its slot",
                means: "how far each picture sits from its element; limit 0.50 pt",
            },
            Measure {
                name: "picture copies",
                means: "blits, uploads and readbacks per frame; must stay 0",
            },
            Measure {
                name: "frame rate",
                means: "the steady rate of each view; 20.0 fps or more",
            },
            Measure {
                name: "frames at rest",
                means: "a view at rest draws exactly one frame per new size",
            },
        ],
        properties: MODEL_AND_TEXT,
        strip: false,
    },
    Row {
        test: "surface3d_producer",
        title: "A scene built on its own thread",
        claim: "A scene that cannot cross threads draws from its own producer, a panicking builder stops only its view, and one wake at rest draws one frame.",
        scene: "The fox drawn by a scene that holds an Rc, beside a sent fox and a view whose builder panics",
        scene_plain: "three views cleared to flat colours",
        looks: &["lighting"],
        measures: &[
            Measure {
                name: "frames drawn",
                means: "frames each view presented; 20 or more before it rests",
            },
            Measure {
                name: "frames at rest",
                means: "frames in 600 ms of rest; must be 0, then 1 after one wake",
            },
        ],
        properties: MODEL_AND_TEXT,
        strip: false,
    },
    Row {
        test: "draw_occluded",
        title: "A hidden window draws nothing",
        claim: "A window macOS reports hidden, as the lock screen leaves it, draws no frame unless the test switch is on.",
        scene: "A frame clock: 60 ticks that light one per frame drawn, so a stall shows",
        scene_plain: "a grey box with a frame counter",
        looks: &[],
        measures: &[Measure {
            name: "frames in 1 s",
            means: "on screen 10 or more; hidden at most 1",
        }],
        properties: TEXT,
        strip: false,
    },
    Row {
        test: "close_release",
        title: "Closed windows are freed",
        claim: "Every kind of kit window, its view and its Metal layer are gone half a second after it closes.",
        scene: "Each window shows its kind, its cycle and the phase as a card",
        scene_plain: "a blank window",
        looks: &[],
        measures: &[
            Measure {
                name: "gone after",
                means: "time from the close until the window was freed; limit 500 ms",
            },
            Measure {
                name: "lingering",
                means: "windows, views or layers still alive; must be 0 with the wake",
            },
        ],
        properties: TEXT,
        strip: false,
    },
    Row {
        test: "gallery_focus",
        title: "The gallery never takes focus",
        claim: "The kit gallery opens in the background as an Accessory app and never becomes the frontmost app.",
        scene: "The kit gallery itself, as a person would see it",
        scene_plain: "the kit gallery",
        looks: &[],
        measures: &[Measure {
            name: "frontmost",
            means: "whether this process became the frontmost app; must stay no",
        }],
        properties: TEXT,
        strip: false,
    },
    Row {
        test: "idle_wakeups",
        title: "Settled windows sleep",
        claim: "A settled window wakes at most 5 times a second and draws at most 2 frames in 15 s, while the canary keeps drawing.",
        scene: "The gallery, a bare window, an animating canary, a notified window and a fed view",
        scene_plain: "the same five windows",
        looks: &[],
        measures: &[
            Measure {
                name: "wakeups",
                means: "the process's wakeups; a settled window 5.0 wakeups/s or fewer",
            },
            Measure {
                name: "frames",
                means: "GPUI frames over the window; a settled window 2 or fewer",
            },
        ],
        properties: TEXT,
        strip: true,
    },
];

pub fn row(test: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.test == test)
}
