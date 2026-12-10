//! voice-contour: the voice contour's options page in a window, `vulpine_gpui_charts::contour::gallery`: the dot-matrix
//! strip, the phosphor scope and the ribbon on one synthetic fixture at a time, a button per fixture, the ribbon's
//! colours, Reduce motion and the weekly card. Nothing is read or heard: the contours are made in code.
//!
//! `cargo run --release --example voice-contour -- [--no-focus] [--size WxH] [--exit-after S] [--window-file PATH]`
//! (`--window-file` writes the pid and the window number, for an own-window `screencapture -l`).

use std::time::Duration;

use vulpine_gpui_charts::contour::gallery::ContourGallery;
use vulpine_gpui_components::gpui::{
    point, px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;

#[derive(Clone, Debug, PartialEq)]
struct Flags {
    no_focus: bool,
    size: (f32, f32),
    exit_after: Option<f64>,
    window_file: Option<String>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        no_focus: false,
        size: (1240.0, 900.0),
        exit_after: None,
        window_file: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--no-focus" => flags.no_focus = true,
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                flags.size = (
                    w.parse().map_err(|_| "--size WxH")?,
                    h.parse().map_err(|_| "--size WxH")?,
                );
            }
            "--exit-after" => {
                flags.exit_after = Some(
                    value("--exit-after")?
                        .parse()
                        .map_err(|_| "--exit-after S")?,
                )
            }
            "--window-file" => flags.window_file = Some(value("--window-file")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(flags)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = match parse_flags(&args) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("voice-contour: {e}");
            std::process::exit(2);
        }
    };
    vulpine_gpui_mac_shell::focus::application(flags.no_focus).run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(40.0), px(40.0)),
                size: size(px(flags.size.0), px(flags.size.1)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("vulpine · voice contour".into()),
                ..Default::default()
            }),
            focus: !flags.no_focus,
            show: true,
            ..Default::default()
        };
        let window_flags = flags.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let number =
                vulpine_gpui_mac_shell::appkit::window_number(window, window_flags.no_focus);
            if let Some(path) = window_flags.window_file.as_deref() {
                let info = serde_json::json!({"pid": std::process::id(), "window_number": number});
                if let Err(err) = std::fs::write(path, info.to_string()) {
                    eprintln!("voice-contour: --window-file {path}: {err}");
                }
            }
            let gallery = cx.new(ContourGallery::new);
            cx.new(|cx| Root::new(gallery, window, cx))
        });
        if let Err(err) = opened {
            eprintln!("voice-contour: the window did not open: {err}");
            cx.quit();
            return;
        }
        if let Some(seconds) = flags.exit_after {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(seconds))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn flags_parse_and_refuse() {
        let f = parse_flags(&args("--no-focus --size 1280x720 --exit-after 4")).unwrap();
        assert!(f.no_focus);
        assert_eq!(f.size, (1280.0, 720.0));
        assert_eq!(f.exit_after, Some(4.0));
        assert!(parse_flags(&args("--size big")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }
}
