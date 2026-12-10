use super::*;
use crate::view3d::gainmap::sunrise;
use vulpine_gpui_looks::edr::encode_srgb;

/// The committed fixture: the code-made sunrise as an iPhone-shaped HEIC (8-bit sRGB base, a half-size one-channel
/// Apple HDR gain map, XMP headroom 8), written by `write_the_sunrise_fixture` below. CC0 by construction.
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/gainmap-sunrise.heic"
);

/// The fixture's headroom: three stops, the most an iPhone photo carries.
const HEADROOM: f32 = 8.0;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithData(
        data: CFTypeRef,
        kind: CFStringRef,
        count: usize,
        options: CFDictionaryRef,
    ) -> CFTypeRef;
    fn CGImageDestinationAddImage(dest: CFTypeRef, image: CFTypeRef, props: CFDictionaryRef);
    fn CGImageDestinationAddAuxiliaryDataInfo(
        dest: CFTypeRef,
        kind: CFStringRef,
        info: CFDictionaryRef,
    );
    fn CGImageDestinationFinalize(dest: CFTypeRef) -> bool;
    fn CGImageMetadataCreateMutable() -> CFTypeRef;
    fn CGImageMetadataRegisterNamespaceForPrefix(
        metadata: CFTypeRef,
        xmlns: CFStringRef,
        prefix: CFStringRef,
        error: *mut CFTypeRef,
    ) -> bool;
    fn CGImageMetadataSetValueWithPath(
        metadata: CFTypeRef,
        parent: CFTypeRef,
        path: CFStringRef,
        value: CFTypeRef,
    ) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGBitmapContextCreateImage(context: CFTypeRef) -> CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreateMutable(allocator: CFTypeRef, capacity: isize) -> CFTypeRef;
}

/// A HEIC of `base` (8-bit sRGB RGBA, `w` x `h`) with, when given, a one-channel Apple HDR gain map (`mw` x `mh`)
/// and its XMP headroom: the shape an iPhone writes.
fn write_heic(base: &[u8], w: u32, h: u32, map: Option<(&[u8], u32, u32, f32)>) -> Vec<u8> {
    // SAFETY: every pointer below is a live CF object made here; `pixels` outlives the context it backs.
    unsafe {
        let space = owned(CGColorSpaceCreateWithName(
            key("kCGColorSpaceSRGB").as_concrete_TypeRef().cast(),
        ) as CFTypeRef)
        .expect("srgb");
        let mut pixels = base.to_vec();
        let context = owned(CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            w as usize,
            h as usize,
            8,
            w as usize * 4,
            space.as_CFTypeRef(),
            5, // kCGImageAlphaNoneSkipLast
        ))
        .expect("context");
        let image = owned(CGBitmapContextCreateImage(context.as_CFTypeRef())).expect("image");
        let out = owned(CFDataCreateMutable(std::ptr::null(), 0)).expect("data");
        let dest = owned(CGImageDestinationCreateWithData(
            out.as_CFTypeRef(),
            key("public.heic").as_concrete_TypeRef(),
            1,
            std::ptr::null(),
        ))
        .expect("a HEIC encoder");
        CGImageDestinationAddImage(dest.as_CFTypeRef(), image.as_CFTypeRef(), std::ptr::null());
        if let Some((map, mw, mh, headroom)) = map {
            let meta = owned(CGImageMetadataCreateMutable()).expect("metadata");
            assert!(CGImageMetadataRegisterNamespaceForPrefix(
                meta.as_CFTypeRef(),
                key("http://ns.apple.com/HDRGainMap/1.0/").as_concrete_TypeRef(),
                key("HDRGainMap").as_concrete_TypeRef(),
                std::ptr::null_mut(),
            ));
            for (path, value) in [
                ("HDRGainMap:HDRGainMapVersion", CFNumber::from(131_072i32)),
                ("HDRGainMap:HDRGainMapHeadroom", CFNumber::from(headroom)),
            ] {
                assert!(CGImageMetadataSetValueWithPath(
                    meta.as_CFTypeRef(),
                    std::ptr::null(),
                    CFString::new(path).as_concrete_TypeRef(),
                    value.as_CFTypeRef(),
                ));
            }
            let desc = CFDictionary::from_CFType_pairs(&[
                (
                    key("Width").as_CFType(),
                    CFNumber::from(mw as i32).as_CFType(),
                ),
                (
                    key("Height").as_CFType(),
                    CFNumber::from(mh as i32).as_CFType(),
                ),
                (
                    key("BytesPerRow").as_CFType(),
                    CFNumber::from(mw as i32).as_CFType(),
                ),
                (
                    key("PixelFormat").as_CFType(),
                    CFNumber::from(L008 as i32).as_CFType(),
                ),
            ]);
            let info = CFDictionary::from_CFType_pairs(&[
                (
                    key("kCGImageAuxiliaryDataInfoData").as_CFType(),
                    CFData::from_buffer(map).as_CFType(),
                ),
                (
                    key("kCGImageAuxiliaryDataInfoDataDescription").as_CFType(),
                    desc.as_CFType(),
                ),
                (key("kCGImageAuxiliaryDataInfoMetadata").as_CFType(), meta),
            ]);
            CGImageDestinationAddAuxiliaryDataInfo(
                dest.as_CFTypeRef(),
                key("kCGImageAuxiliaryDataTypeHDRGainMap").as_concrete_TypeRef(),
                info.as_concrete_TypeRef(),
            );
        }
        assert!(CGImageDestinationFinalize(dest.as_CFTypeRef()), "finalize");
        drop(context);
        CFData::wrap_under_get_rule(out.as_CFTypeRef() as _)
            .bytes()
            .to_vec()
    }
}

/// An 8-bit base, its one-channel map, the base's size and the map's.
type Sunrise = (Vec<u8>, Vec<u8>, (u32, u32), (u32, u32));

/// The sunrise as the fixture holds it: its 8-bit base and a half-size map of each 2x2 block's light ratio.
fn sunrise_photo() -> Sunrise {
    let (w, h) = (960u32, 540u32);
    let hdr = sunrise(w, h);
    let base = GainMapped::encode(&hdr).base;
    let (mw, mh) = (w / 2, h / 2);
    let mut map = Vec::with_capacity((mw * mh) as usize);
    for my in 0..mh {
        for mx in 0..mw {
            let mut ratio = 0.0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (mx * 2 + dx, my * 2 + dy);
                let i = (y * w + x) as usize;
                let top = |p: [f32; 3]| p[0].max(p[1]).max(p[2]);
                let sdr = top(std::array::from_fn(|c| {
                    decode_srgb(f32::from(base[i * 4 + c]) / 255.0)
                }));
                ratio += (top(hdr.rgb[i]) / sdr.max(1e-4)).clamp(1.0, HEADROOM) / 4.0;
            }
            let g = (ratio - 1.0) / (HEADROOM - 1.0);
            map.push((encode_srgb(g) * 255.0).round() as u8);
        }
    }
    (base, map, (w, h), (mw, mh))
}

/// Writes the committed fixture (run by hand: `cargo test --features view3d --lib -- --ignored
/// write_the_sunrise_fixture`).
#[test]
#[ignore = "writes tests/fixtures/gainmap-sunrise.heic"]
fn write_the_sunrise_fixture() {
    let (base, map, (w, h), (mw, mh)) = sunrise_photo();
    let bytes = write_heic(&base, w, h, Some((&map, mw, mh, HEADROOM)));
    std::fs::write(FIXTURE, &bytes).expect("write the fixture");
    println!("{FIXTURE}: {} bytes", bytes.len());
    // A build host's copy is not the worktree: GAINMAP_FIXTURE_HEX=1 prints the bytes to carry home.
    if std::env::var_os("GAINMAP_FIXTURE_HEX").is_some() {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        println!("FIXTURE-HEX-BEGIN\n{hex}\nFIXTURE-HEX-END");
    }
}

#[test]
fn apples_maker_note_headroom_follows_its_published_rule() {
    // Under 1 with a small 48: 1.8 stops; 1 or over with a small 48: 3 stops; a large 48 gives no headroom.
    assert!((apple_headroom(0.5, 0.0) - 1.8f32.exp2()).abs() < 1e-4);
    assert!((apple_headroom(1.0, 0.0) - 8.0).abs() < 1e-4);
    assert!((apple_headroom(1.0, 0.5) - (2.303f32 - 0.1515).exp2()).abs() < 1e-3);
    assert_eq!(apple_headroom(0.5, 40.0), 1.0);
}

#[test]
fn a_stored_value_becomes_its_log_fraction_of_the_headroom() {
    assert_eq!(log_store(0.0, 8.0), 0.0);
    assert!((log_store(1.0, 8.0) - 1.0).abs() < 1e-6);
    // Half the map's linear gain: 1 + 7 x 0.5 = 4.5x, log2 4.5 / 3.
    let half = encode_srgb(0.5);
    assert!((log_store(half, 8.0) - 4.5f32.log2() / 3.0).abs() < 1e-4);
    let mut last = 0.0;
    for i in 0..=255 {
        let v = log_store(i as f32 / 255.0, 8.0);
        assert!(v >= last);
        last = v;
    }
    assert_eq!(log_store(1.0, 1.0), 0.0, "no headroom, no gain");
}

#[test]
fn the_map_is_resampled_to_the_base_and_big_photos_are_drawn_smaller() {
    let same = resample(&[0, 255, 255, 0], 2, 2, 2, 2, 2);
    assert_eq!(same, vec![0.0, 1.0, 1.0, 0.0]);
    // A stride wider than the row is skipped.
    let padded = resample(&[0, 255, 9, 9], 2, 1, 4, 2, 1);
    assert_eq!(padded, vec![0.0, 1.0]);
    let up = resample(&[0, 255], 2, 1, 2, 4, 1);
    assert_eq!(up[0], 0.0);
    assert_eq!(up[3], 1.0);
    assert!(
        (up[1] - 0.25).abs() < 1e-6 && (up[2] - 0.75).abs() < 1e-6,
        "{up:?}"
    );
    // An empty or short map gives no gain instead of a panic.
    assert_eq!(resample(&[], 0, 0, 0, 2, 1), vec![0.0, 0.0]);
    assert_eq!(resample(&[9], 2, 2, 2, 1, 1), vec![0.0]);
    // A stride a file names past usize is refused, not multiplied into an overflow.
    assert_eq!(resample(&[9], 1, 2, usize::MAX, 1, 1), vec![0.0]);
    assert_eq!(drawn_size(8064, 6048), (2048, 1536));
    assert_eq!(drawn_size(960, 540), (960, 540));
}

#[test]
fn the_fixture_reads_as_an_apple_gain_map_and_rebuilds_the_sun_past_white() {
    let photo = read_path(Path::new(FIXTURE)).expect("the fixture");
    assert_eq!(photo.from, HeadroomFrom::Xmp);
    assert!(
        (photo.headroom - HEADROOM).abs() < 1e-3,
        "{}",
        photo.headroom
    );
    assert_eq!((photo.image.width, photo.image.height), (960, 540));
    assert_eq!(photo.source_size, (960, 540));
    let top = |p: [f32; 3]| p[0].max(p[1]).max(p[2]);
    // The sun's disk: past white at full weight, the SDR base at weight 0.
    let sun = photo.image.decode_at(595, 302, 1.0);
    assert!(top(sun) > 4.0, "{sun:?}");
    assert!(top(photo.image.decode_at(595, 302, 0.0)) <= 1.0 + 1e-3);
    // The dark shore and the upper sky gain next to nothing.
    for (x, y) in [(40, 520), (40, 20)] {
        let (hdr, sdr) = (
            top(photo.image.decode_at(x, y, 1.0)),
            top(photo.image.decode_at(x, y, 0.0)),
        );
        assert!(hdr <= sdr * 1.25 + 0.01, "({x}, {y}): {hdr} over {sdr}");
    }
}

#[test]
fn the_rebuild_matches_imageios_own_hdr_decode() {
    let bytes = std::fs::read(FIXTURE).expect("the fixture");
    let photo = read(&bytes).expect("the fixture");
    let theirs = decode_hdr(&bytes).expect("ImageIO's decode");
    assert_eq!((theirs.width, theirs.height), (960, 540));
    let top = |p: [f32; 3]| p[0].max(p[1]).max(p[2]);
    let peak = theirs.rgb.iter().map(|p| top(*p)).fold(0.0f32, f32::max);
    if peak <= 1.0 + 1e-3 {
        eprintln!("this system's ImageIO decodes no HDR (before macOS 15): nothing to compare");
        return;
    }
    let mut worst = 0.0f32;
    for (x, y) in [
        (595, 302),
        (560, 300),
        (620, 280),
        (595, 360),
        (300, 200),
        (40, 520),
    ] {
        let ours = top(photo.image.decode_at(x, y, 1.0));
        let want = top(theirs.rgb[(y * 960 + x) as usize]);
        let err = (ours - want).abs() / want.max(0.05);
        worst = worst.max(err);
        assert!(err < 0.15, "({x}, {y}): ours {ours}, ImageIO {want}");
    }
    println!("rebuild vs ImageIO: worst relative error {worst:.3}, ImageIO peak {peak:.2}");
}

#[test]
fn an_sdr_photo_and_a_non_picture_are_refused_with_a_reason() {
    let (base, _, (w, h), _) = sunrise_photo();
    let plain = write_heic(&base, w, h, None);
    assert_eq!(read(&plain), Err(Why::NoGainMap));
    assert_eq!(read(b"not a picture at all"), Err(Why::NotAnImage));
    assert!(matches!(
        read_path(Path::new("/nonexistent/photo.heic")),
        Err(Why::Io(_))
    ));
}
