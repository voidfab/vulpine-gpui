use std::time::{Duration, Instant};
use vulpine_gpui_motion::{
    rated::frame_is_due,
    text_fx::{progress, Karaoke, TimedWord, WordPhase},
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn director_karaoke_mask_follows_time_not_character_boundaries() {
    assert_eq!(progress(ms(40), ms(200), ms(10)), 0.);
    assert_eq!(progress(ms(40), ms(200), ms(40)), 0.);
    assert_eq!(progress(ms(40), ms(200), ms(100)), 0.375);
    assert_eq!(progress(ms(40), ms(200), ms(200)), 1.);
    assert_eq!(progress(ms(40), ms(200), Duration::MAX), 1.);
    assert_eq!(progress(ms(60), ms(60), ms(59)), 0.);
    assert_eq!(progress(ms(60), ms(60), ms(60)), 1.);
}

#[test]
fn director_karaoke_seeks_over_silence_and_parks_after_the_last_word() {
    let caption = Karaoke::new(vec![
        TimedWord {
            text: "First",
            start: ms(100),
            end: ms(300),
        },
        TimedWord {
            text: "reply",
            start: ms(450),
            end: ms(950),
        },
        TimedWord {
            text: ".",
            start: ms(950),
            end: ms(950),
        },
    ])
    .unwrap();
    assert_eq!(
        caption.at(ms(0)),
        WordPhase::Gap {
            completed: 0,
            until: ms(100)
        }
    );
    assert_eq!(
        caption.at(ms(300)),
        WordPhase::Gap {
            completed: 1,
            until: ms(450)
        }
    );
    assert_eq!(
        caption.at(ms(700)),
        WordPhase::Filling {
            index: 1,
            fraction: 0.5
        }
    );
    assert_eq!(caption.at(ms(950)), WordPhase::Done);
    assert_eq!(
        caption.at(ms(200)),
        WordPhase::Filling {
            index: 0,
            fraction: 0.5
        }
    );
    assert_eq!(caption.words()[1].text, "reply");
    assert_eq!(caption.highlight(ms(99)), None);
    assert_eq!(caption.highlight(ms(400)), Some((&"First", 1.)));
    assert_eq!(caption.highlight(ms(700)), Some((&"reply", 0.5)));
    assert_eq!(caption.highlight(ms(950)), None);
    assert_eq!(
        Karaoke::<String>::new(vec![]).unwrap().at(ms(0)),
        WordPhase::Done
    );
}

#[test]
fn director_karaoke_rejects_two_simultaneous_masks() {
    let first = TimedWord {
        text: 0..4,
        start: ms(0),
        end: ms(200),
    };
    for end in [ms(100), ms(500)] {
        let next = TimedWord {
            text: 5..7,
            start: ms(199),
            end,
        };
        assert!(Karaoke::new(vec![first.clone(), next]).is_err());
    }
    assert!(Karaoke::new(vec![TimedWord {
        text: 1..2,
        start: ms(3),
        end: ms(2)
    }])
    .is_err());
}

#[test]
fn director_karaoke_frame_cap_preserves_phase_without_catch_up_bursts() {
    let now = Instant::now();
    let (mut light, mut scroll) = (None, None);
    let highlight = |t, deadline: &mut _| frame_is_due(now + ms(t), ms(16), deadline);
    assert!(highlight(0, &mut light));
    assert!(frame_is_due(now, ms(50), &mut scroll));
    assert!(!highlight(12, &mut light));
    assert!(highlight(19, &mut light));
    assert!(!highlight(31, &mut light));
    assert!(highlight(32, &mut light), "late paint must not cause drift");
    assert!(!frame_is_due(now + ms(32), ms(50), &mut scroll));
    assert!(highlight(200, &mut light));
    assert_eq!(light, Some(now + ms(216)));
    assert!(!highlight(200, &mut light));
    assert!(frame_is_due(now + ms(200), Duration::ZERO, &mut light));
    assert_eq!(light, None);
}
