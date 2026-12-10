//! dash-gallery: the dashboard cards' showcase page in a window, `vulpine_gpui_charts::dash::gallery`: every card on
//! its fixture, a button per look, the ink, Replay, Next data and Reduce motion. Nothing is read or heard.
//!
//! `cargo run --release --features dash --example dash-gallery -- [--no-focus] [--size WxH] [--look KEY]
//! [--exit-after S] [--window-file PATH]` (`--window-file` writes the pid and the window number, for an own-window
//! `screencapture -l`).

use std::time::Duration;

use vulpine_gpui_charts::dash::gallery::DashGallery;
use vulpine_gpui_components::gpui::{
    point, px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_looks::paint::PaintMode;

#[derive(Clone, Debug, PartialEq)]
struct Flags {
    no_focus: bool,
    size: (f32, f32),
    look: PaintMode,
    exit_after: Option<f64>,
    window_file: Option<String>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        no_focus: false,
        size: (1720.0, 1180.0),
        look: PaintMode::Flat,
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
            "--look" => {
                let key = value("--look")?;
                flags.look =
                    PaintMode::from_key(&key).ok_or(format!("--look {key}: not a look"))?;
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
            eprintln!("dash-gallery: {e}");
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
                title: Some("vulpine · dashboard cards".into()),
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
                    eprintln!("dash-gallery: --window-file {path}: {err}");
                }
            }
            let gallery = cx.new(|cx| DashGallery::new(window_flags.look, cx));
            cx.new(|cx| Root::new(gallery, window, cx))
        });
        if let Err(err) = opened {
            eprintln!("dash-gallery: the window did not open: {err}");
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
        let f = parse_flags(&args(
            "--no-focus --size 1280x720 --look crt --exit-after 4",
        ))
        .unwrap();
        assert!(f.no_focus);
        assert_eq!(f.size, (1280.0, 720.0));
        assert_eq!(f.look, PaintMode::Crt);
        assert_eq!(f.exit_after, Some(4.0));
        assert!(parse_flags(&args("--look sepia")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }
}
