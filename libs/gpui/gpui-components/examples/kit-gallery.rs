//! kit-gallery: one window with the kit's theme, a labeled button row, a list and a card placeholder. Every node it
//! shows is built through the kit, so its accessibility tree names each one. The view is
//! `vulpine_gpui_components::gallery::Gallery` (the native gate draws the same one headless); this file is its window.
//!
//! Flags: `--no-focus` (an Accessory app from its first moment, `appkit::accessory_application`, whose window floats
//! without taking focus, for unattended shots), `--size WxH` (default 1280x800), `--exit-after S`, `--window-file PATH`
//! (writes the pid and the window number for `screencapture -l`, then, half a second after the window opened, the focus
//! check beside them: `focused` is whether this pid is the frontmost application's), `--web` (a **Web panel** row under
//! the gallery, the kit's sample page in a WKWebView child joined to the window's tree, with its status and a **Try an
//! outside link** button the allowlist refuses; needs the `gallery-web` feature), `--setup` (the setup widgets instead,
//! `vulpine_gpui_components::checklist::gallery::SetupGallery`: a step rail, download bars and a grouped checklist).
//! The chart gallery and the design-reference panels (the `--charts` and `--panels` modes) are libs/gpui/gpui-charts'
//! `chart-gallery` example. The Gateway status reads "offline": the kit dials nothing.

use std::time::Duration;

use vulpine_gpui_components::checklist::gallery as setup_gallery;
use vulpine_gpui_components::gallery::Gallery;
use vulpine_gpui_components::gpui::{
    point, px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;

const TITLE: &str = "vulpine · native kit";

#[derive(Clone, Debug)]
struct Flags {
    no_focus: bool,
    size: (f32, f32),
    exit_after: Option<f64>,
    window_file: Option<String>,
    web: bool,
    setup: bool,
}

/// The gallery with a **Web panel** row under it (the kit's sample page, joined to the window's tree).
#[cfg(feature = "gallery-web")]
mod web {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::Duration;

    use vulpine_gpui_components::elements::{button, card, status, toolbar};
    use vulpine_gpui_components::gallery::Gallery;
    use vulpine_gpui_components::gpui::{
        div, px, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    };
    use vulpine_gpui_components::theme::{self, ink, rgb, Tone};
    use vulpine_gpui_mac_shell::webpanel::live::{panel, PanelOptions, WebPanel};
    use vulpine_gpui_mac_shell::webpanel::{sample_page, Source};

    pub struct WithWeb {
        pub gallery: Entity<Gallery>,
        pub web: WebPanel,
    }

    impl WithWeb {
        pub fn open(gallery: Entity<Gallery>, window: &mut Window) -> Result<Self, String> {
            let web = WebPanel::open(
                PanelOptions::new("kit-gallery", Source::html(sample_page())),
                window,
            )?;
            Ok(WithWeb { gallery, web })
        }

        /// The page's state in words: loaded, where it is hosted, whether it is in the tree, what was refused.
        fn reading(&self) -> (String, Tone) {
            let counts = self.web.counts();
            let loaded = counts.loaded.load(Relaxed);
            let refused = counts.refused.load(Relaxed);
            let mut words = vec![if loaded { "loaded" } else { "loading" }.to_string()];
            words.push(
                if self.web.composed() {
                    "composed"
                } else {
                    "direct child"
                }
                .to_string(),
            );
            words.push(
                if self.web.joined() {
                    "in the window's tree"
                } else {
                    "not in the tree"
                }
                .to_string(),
            );
            words.push(format!(
                "{refused} outside link{} refused",
                if refused == 1 { "" } else { "s" }
            ));
            let tone = if loaded && self.web.joined() {
                Tone::Ok
            } else {
                Tone::Warn
            };
            (words.join(" · "), tone)
        }
    }

    impl Render for WithWeb {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (reading, tone) = self.reading();
            let controls = toolbar("web-actions", "Web panel actions")
                .child(
                    button("outside", "Try an outside link", "Try an outside link")
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| {
                            // The page follows its own link to https; the allowlist refuses it and counts it.
                            let _ = this.web.evaluate("document.getElementById('out').click()");
                            cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(Duration::from_millis(300))
                                    .await;
                                let _ = this.update(cx, |_, cx| cx.notify());
                            })
                            .detach();
                        })),
                )
                .child(status("web-status", "Web page", reading, tone));
            let page = div()
                .w(px(520.0))
                .h(px(260.0))
                .flex_none()
                .rounded(px(6.0))
                .bg(rgb(theme::SLATE_900))
                .child(panel("web-panel", "Forecast page", &self.web).size_full());
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(theme::SLATE_950))
                .text_color(ink(Tone::Plain))
                // The gallery's four turns end near 330 pt; the web row sits under them, wholly inside the window
                // (a page partly outside what the window shows is hidden: a native view cannot be clipped).
                .child(div().flex_none().h(px(340.0)).child(self.gallery.clone()))
                .child(
                    card("web", "Web panel")
                        .mx(px(theme::PAD))
                        .child(
                            div()
                                .text_size(px(theme::SIZE_SMALL))
                                .text_color(ink(Tone::Muted))
                                .child("a local page in a WKWebView child, its page in this window's tree"),
                        )
                        .child(controls)
                        .child(page),
                )
        }
    }
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        no_focus: false,
        size: (1280.0, 800.0),
        exit_after: None,
        window_file: None,
        web: false,
        setup: false,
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
            "--setup" => flags.setup = true,
            "--web" if cfg!(feature = "gallery-web") => flags.web = true,
            "--web" => return Err("--web needs --features gallery-web".into()),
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
            eprintln!("kit-gallery: {e}");
            std::process::exit(2);
        }
    };
    vulpine_gpui_mac_shell::focus::application(flags.no_focus).run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        let bounds = Bounds {
            origin: point(px(60.0), px(60.0)),
            size: size(px(flags.size.0), px(flags.size.1)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(TITLE.into()),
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
                write_window_file(path, number, None);
            }
            if window_flags.setup {
                let setup = setup_gallery::open(cx);
                return cx.new(|cx| Root::new(setup, window, cx));
            }
            let gallery = cx.new(|_| Gallery::new(None));
            #[cfg(feature = "gallery-web")]
            if window_flags.web {
                match web::WithWeb::open(gallery.clone(), window) {
                    Ok(with_web) => {
                        let with_web = cx.new(|_| with_web);
                        return cx.new(|cx| Root::new(with_web, window, cx));
                    }
                    Err(err) => eprintln!("kit-gallery: --web: {err}"),
                }
            }
            cx.new(|cx| Root::new(gallery, window, cx))
        });
        if let Err(err) = opened {
            eprintln!("kit-gallery: open_window: {err}");
            cx.quit();
            return;
        }
        let handle = opened.ok();
        // The focus check, once AppKit has settled the launch: half a second after the window opened.
        if let Some(path) = flags.window_file.clone() {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let Some(handle) = handle else { return };
                let number = cx
                    .update_window(handle.into(), |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, false)
                    })
                    .ok()
                    .flatten();
                let reading = cx.update(|_| vulpine_gpui_mac_shell::focus::read());
                write_window_file(&path, number, Some(reading));
            })
            .detach();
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

/// The window file: the pid and the window number, and once read, the focus check with its evidence.
fn write_window_file(
    path: &str,
    number: Option<isize>,
    focus: Option<vulpine_gpui_mac_shell::focus::FocusReading>,
) {
    let mut info = serde_json::json!({"pid": std::process::id(), "window_number": number});
    if let Some(reading) = focus {
        info["focused"] = reading.focused.into();
        info["focus"] = serde_json::to_value(reading).unwrap_or_default();
    }
    if let Err(err) = std::fs::write(path, info.to_string()) {
        eprintln!("kit-gallery: --window-file {path}: {err}");
    }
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
        assert!(!f.setup && parse_flags(&args("--setup")).unwrap().setup);
        assert!(
            parse_flags(&args("--charts")).is_err(),
            "the charts are vulpine-gpui-charts' chart-gallery"
        );
        assert!(parse_flags(&args("--size big")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }
}
