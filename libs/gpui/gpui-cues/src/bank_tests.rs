use super::*;
use crate::cue::{Cue, Emphasis};

fn sound(cue: Cue, emphasis: Emphasis, back: bool) -> Sound {
    Sound {
        cue,
        emphasis,
        back,
    }
}

#[test]
fn a_bank_plays_each_held_sound_into_its_sink_and_refuses_the_rest() {
    let theme = SoundTheme::default_palette();
    let held = [
        sound(Cue::Tap, Emphasis::Normal, false),
        sound(Cue::Toggle, Emphasis::Normal, true),
        sound(Cue::Tap, Emphasis::Normal, false),
    ];
    let mut bank = Bank::render(&theme, 48_000, &held, 2);
    assert!(bank.holds(held[0]) && bank.holds(held[1]));
    assert!(bank.bytes() > 0);
    let mut sink = NullSink::default();
    assert!(bank.play(held[0], &mut sink));
    assert!(bank.play(held[1], &mut sink));
    assert!(!bank.play(sound(Cue::Error, Emphasis::Strong, false), &mut sink));
    assert_eq!(sink.plays, 2);
    assert!(sink.samples > 0);
}

#[test]
fn repeats_rotate_through_the_takes() {
    let theme = SoundTheme::default_palette();
    let tap = sound(Cue::Tap, Emphasis::Normal, false);
    let mut bank = Bank::render(&theme, 48_000, &[tap], 2);
    struct Keep(Vec<Vec<f32>>);
    impl Sink for Keep {
        fn play(&mut self, samples: &[f32], _: u32) {
            self.0.push(samples.to_vec());
        }
    }
    let mut keep = Keep(Vec::new());
    for _ in 0..3 {
        bank.play(tap, &mut keep);
    }
    assert_ne!(keep.0[0], keep.0[1], "two takes differ");
    assert_eq!(
        keep.0[0], keep.0[2],
        "the third play is the first take again"
    );
}

#[test]
fn a_file_sink_writes_a_numbered_wav_per_play() {
    let folder = std::env::temp_dir().join(format!("gpui-cues-file-sink-{}", std::process::id()));
    let mut sink = FileSink::new(&folder);
    sink.play(&[0.0, 0.25, -0.25, 0.0], 48_000);
    sink.play(&[0.1; 8], 48_000);
    assert_eq!(sink.written().len(), 2);
    assert_eq!(sink.failed(), 0);
    assert!(sink.written()[1].ends_with("001.wav"));
    let bytes = std::fs::read(&sink.written()[0]).expect("written");
    assert_eq!(&bytes[..4], b"RIFF");
    std::fs::remove_dir_all(&folder).expect("cleaned up");
}
