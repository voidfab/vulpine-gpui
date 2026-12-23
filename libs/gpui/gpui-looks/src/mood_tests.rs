use crate::mood::{ring_band, WaterGrade};

#[test]
fn prism_pond_grades_have_exact_endpoints_and_no_second_wave() {
    for a in WaterGrade::ALL {
        for b in WaterGrade::ALL {
            assert_eq!(a.lerp(b, 0.), a);
            assert_eq!(a.lerp(b, 1.), b);
            let middle = a.lerp(b, 0.5);
            assert!((middle.exposure - (a.exposure + b.exposure) * 0.5).abs() < 1e-5);
        }
    }
    assert!(ring_band(0.5, 0.5, 32.) > ring_band(0.3, 0.5, 32.));
    assert_eq!(ring_band(1., 1., 32.), 0.);
    assert_eq!(ring_band(0.5, 1.5, 32.), 0.);
}
