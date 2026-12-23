//! Frame moments land on whole nanoseconds and line up across rates; the compare names the worst frame and its pixels,
//! and refuses runs of other lengths or sizes.

use image::{Rgba, RgbaImage};

use super::*;

fn solid(c: u8) -> RgbaImage {
    RgbaImage::from_pixel(4, 2, Rgba([c, c, c, 255]))
}

#[test]
fn moments_are_whole_nanoseconds_and_line_up_across_rates() {
    assert_eq!(moment(0, 30), 0);
    assert_eq!(moment(1, 30), 33_333_333);
    assert_eq!(moment(3, 30), 100_000_000);
    for k in 0..=36 {
        assert_eq!(moment(4 * k, 120), moment(k, 30), "frame {k}");
    }
    // A frame's length is the difference of two moments: the lengths of a second sum to exactly one second.
    let total: u64 = (1..=120).map(|k| moment(k, 120) - moment(k - 1, 120)).sum();
    assert_eq!(total, 1_000_000_000);
}

#[test]
fn the_compare_names_the_worst_frame_and_its_pixels() {
    let slow = vec![solid(10), solid(20), solid(30)];
    let mut fast = slow.clone();
    fast[1].put_pixel(0, 0, Rgba([25, 20, 20, 255]));
    fast[2].put_pixel(0, 0, Rgba([31, 30, 30, 255]));
    fast[2].put_pixel(1, 0, Rgba([31, 30, 30, 255]));
    let gap = compare(&slow, &fast).expect("same moments");
    assert_eq!(
        gap,
        RateGap {
            frames: 3,
            worst_frame: 1,
            max_channel: 5,
            pixels: 1,
        }
    );
    assert!(!gap.none());
    assert_eq!(
        gap.json("demo"),
        r#"{"gate":"demo","frames":3,"worst_frame":1,"max_channel":5,"pixels":1}"#
    );
    let same = compare(&slow, &slow).expect("same moments");
    assert!(same.none(), "{same:?}");
    assert_eq!(differ(&slow[0], &fast[2]).expect("same size"), (21, 8));
}

#[test]
fn runs_of_other_lengths_or_sizes_are_refused() {
    let slow = vec![solid(1), solid(2)];
    assert!(compare(&slow, &slow[..1]).is_err());
    let big = vec![RgbaImage::new(5, 2), RgbaImage::new(5, 2)];
    assert!(compare(&slow, &big).is_err());
    assert!(differ(&slow[0], &big[0]).is_err());
}
