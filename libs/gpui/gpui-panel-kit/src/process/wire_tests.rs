use super::*;

#[test]
fn every_message_parses_and_an_unknown_one_is_ignored() {
    let out = |s: &str| Out::parse_line(s.as_bytes()).unwrap();
    assert_eq!(
        out(
            r#"{"method":"status.set","params":{"id":"beat","text":"  9 of 10\n well ","tone":"success","busy":true}}"#
        ),
        Out::Status {
            id: "beat".into(),
            text: "9 of 10 well".into(),
            tone: Tone::Good,
            busy: true
        }
    );
    assert_eq!(
        out(r#"{"method":"status.clear","params":{"id":"beat"}}"#),
        Out::StatusClear { id: "beat".into() }
    );
    assert_eq!(
        out(r#"{"method":"notify","params":{"message":"hi"}}"#),
        Out::Notify {
            message: "hi".into(),
            tone: Tone::Plain
        }
    );
    assert_eq!(
        out(
            r#"{"method":"view.frame","params":{"viewId":"sky","mimeType":"image/jpeg","data":"AA=="}}"#
        ),
        Out::Frame {
            view_id: "sky".into(),
            mime: Some(Mime::Jpeg),
            data: "AA==".into()
        }
    );
    assert_eq!(
        out(
            r#"{"method":"rows.set","params":{"id":"parts","title":"Parts","rows":[{"label":"brain","value":3,"tone":"warn"},{"label":"x"}]}}"#
        ),
        Out::Rows {
            id: "parts".into(),
            panel: None,
            title: "Parts".into(),
            rows: vec![
                Row {
                    label: "brain".into(),
                    value: "3".into(),
                    tone: Tone::Warn
                },
                Row {
                    label: "x".into(),
                    value: String::new(),
                    tone: Tone::Plain
                },
            ],
        }
    );
    assert_eq!(
        out(r#"{"method":"view.splat","params":{}}"#),
        Out::Unknown("view.splat".into())
    );
    assert!(Out::parse_line(b"not json")
        .unwrap_err()
        .starts_with("not JSON"));
    assert!(Out::parse_line(br#"{"params":{}}"#)
        .unwrap_err()
        .contains("method"));
}

#[test]
fn long_words_are_cut_and_tables_are_bounded() {
    let long = "x".repeat(500);
    let Out::Status { text, .. } =
        Out::from_value(&json!({"method":"status.set","params":{"id":"a","text":long}})).unwrap()
    else {
        panic!()
    };
    assert_eq!(text.chars().count(), MAX_STATUS);
    assert!(text.ends_with('\u{2026}'));
    let rows: Vec<Value> = (0..200).map(|i| json!({"label": i.to_string()})).collect();
    let Out::Rows { rows, .. } =
        Out::from_value(&json!({"method":"rows.set","params":{"id":"t","rows":rows}})).unwrap()
    else {
        panic!()
    };
    assert_eq!(rows.len(), MAX_ROWS);
}

fn png(w: u32, h: u32) -> String {
    let mut img = image::RgbaImage::new(w, h);
    img.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[test]
fn a_frame_decodes_to_bgra_and_a_bad_one_says_why() {
    let picture = decode_frame(Some(Mime::Png), &png(3, 2), 8, 8).unwrap();
    assert_eq!((picture.width, picture.height), (3, 2));
    assert_eq!(
        &picture.bgra[..4],
        &[30, 20, 10, 255],
        "red and blue swapped"
    );
    assert!(decode_frame(None, "AA==", 8, 8)
        .unwrap_err()
        .contains("image/png"));
    assert!(decode_frame(Some(Mime::Png), "%%%", 8, 8)
        .unwrap_err()
        .starts_with("not base64"));
    assert!(decode_frame(Some(Mime::Png), "AAAA", 8, 8)
        .unwrap_err()
        .starts_with("not a picture"));
    // Twice the view's declared size is the most a frame may be, each side.
    assert!(decode_frame(Some(Mime::Png), &png(9, 1), 8, 8)
        .unwrap_err()
        .starts_with("not a picture"));
    assert!(decode_frame(Some(Mime::Png), &png(8, 8), 8, 8).is_ok());
    assert!(decode_frame(
        Some(Mime::Png),
        &png(MAX_FRAME_SIDE + 1, 1),
        u32::MAX,
        u32::MAX
    )
    .unwrap_err()
    .starts_with("not a picture"));
}

#[test]
fn the_hosts_lines_are_one_json_object_each() {
    let init = initialize(
        "Host",
        "clock",
        std::path::Path::new("/p/clock"),
        true,
        &[("accent", "#a5b4fc".into())],
    );
    let v: Value = serde_json::from_str(&init).unwrap();
    assert_eq!(v["method"], "initialize");
    assert_eq!(v["params"]["protocol"], PROTOCOL);
    assert_eq!(v["params"]["reducedMotion"], true);
    assert_eq!(v["params"]["tones"]["accent"], "#a5b4fc");
    assert_eq!(v["params"]["process"]["id"], "clock");
    let feed_line = feed("get_admin_health", &json!({"components": [1, 2]}));
    let v: Value = serde_json::from_str(&feed_line).unwrap();
    assert_eq!(
        v,
        json!({"method": "feed", "params": {"name": "get_admin_health", "value": {"components": [1, 2]}}})
    );
    for l in [
        init,
        feed_line,
        panel_open("clock"),
        panel_close("clock"),
        reduced_motion(false),
    ] {
        assert!(!l.contains('\n'), "{l}");
    }
}
