use super::pill::{ExpansionSpring, PillExpansion, Rect, SWAP};

fn notice() -> PillExpansion {
    PillExpansion::new(
        Rect::new(86., 12., 154., 56.),
        Rect::new(12., 12., 302., 110.),
    )
    .spring(ExpansionSpring {
        bounce: 0.25,
        dur: 0.6,
    })
}

#[test]
fn pill_card_takes_exactly_one_stop_and_parks() {
    let m = notice();
    let first = m.at(0., 2.);
    assert_eq!(first.t, 0.);
    assert!(first.distance([163., 40.]) < 0.);
    assert!(first.distance([40., 80.]) > 0.);
    assert!(m.at(0.42, 2.).t > 0.85);
    let card = m.at(0.96, 2.);
    assert_eq!(card.t, 1.);
    assert!(card.distance([40., 80.]) < 0.);
    assert!(card.distance([10., 8.]) > 0.);
    assert!(m.at(1.6, 2.).t < 0.6);
    assert_eq!(m.at(2., 2.), first);
    assert_eq!(m.at(90., 2.), first);
}

#[test]
fn pill_card_interrupt_keeps_the_current_edge_then_closes_in_200ms() {
    for i in 0..120 {
        let m = notice();
        let pose = m.at(i as f64 / 60., 2.);
        assert_eq!(pose.closing(0.), pose);
        assert_eq!(pose.closing(SWAP), m.at(0., 2.));
        for x in 0..330 {
            let d = pose.distance([x as f32, 40.]);
            assert!(d.is_finite());
            if x == 163 {
                assert!(d < 0.);
            }
        }
    }
    assert_eq!(SWAP, 0.2);
}
