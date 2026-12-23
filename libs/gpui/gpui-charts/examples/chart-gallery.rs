//! chart-gallery: the charts in a window. By default the chart gallery,
//! `vulpine_gpui_charts::chart::gallery::ChartGallery`: every chart in one look, a button per look and per token file
//! (the native gate draws it headless, tests/chart_kit_gate.rs). `--panels`: two design-reference panels instead,
//! `vulpine_gpui_charts::chart::inspo::InspoPanels`: an arc gauge with pip meters and a radar scorecard, a button per
//! look. `--foundations`: the chart foundations' sample page, `vulpine_gpui_charts::chart::foundations::Foundations`
//! (series ink, gliding tiles, bars that grow in and a long-series plot), on the wall clock. `--live-turn`: the live turn
//! charts' page, `vulpine_gpui_charts::chart::live_turn::LiveTurn` (a live line, a binned strip with trend badges, a
//! level meter, a leg waterfall, a path replay and a flow graph), a fixture turn played every 2.5 s on the wall clock.
//!
//! Flags: `--no-focus` (an Accessory app whose window floats without taking focus, for unattended shots), `--size WxH`
//! (default 1280x800), `--exit-after S`.

use std::time::Duration;

use vulpine_gpui_charts::chart::foundations::{Foundations, PageTime};
use vulpine_gpui_charts::chart::gallery::ChartGallery;
use vulpine_gpui_charts::chart::inspo::InspoPanels;
use vulpine_gpui_charts::chart::live_turn::LiveTurn;
use vulpine_gpui_components::gpui::{
    point, px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;

const TITLE: &str = "vulpine · charts";

#[derive(Clone, Debug)]
struct Flags {
    no_focus: bool,
    size: (f32, f32),
    exit_after: Option<f64>,
    panels: bool,
    foundations: bool,
    live_turn: bool,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags {
        no_focus: false,
        size: (1280.0, 800.0),
        exit_after: None,
        panels: false,
        foundations: false,
        live_turn: false,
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
            "--panels" => flags.panels = true,
            "--foundations" => flags.foundations = true,
            "--live-turn" => flags.live_turn = true,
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
            eprintln!("chart-gallery: {e}");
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
        let panels = flags.panels;
        let foundations = flags.foundations;
        let live_turn = flags.live_turn;
        let opened = cx.open_window(options, move |window, cx| {
            if live_turn {
                let page = cx.new(|_| {
                    LiveTurn::new(vulpine_gpui_looks::paint::PaintMode::Flat, PageTime::Wall)
                });
                // A fixture turn every 2.5 s, as a live gateway would send them; the page rests between turns.
                let turns = page.downgrade();
                cx.spawn(async move |cx| loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(2_500))
                        .await;
                    let open = cx.update(|cx| {
                        turns
                            .update(cx, |p, cx| {
                                p.play_turn();
                                cx.notify();
                            })
                            .is_ok()
                    });
                    if !open {
                        break;
                    }
                })
                .detach();
                return cx.new(|cx| Root::new(page, window, cx));
            }
            if foundations {
                let page = cx.new(|_| {
                    Foundations::new(vulpine_gpui_looks::paint::PaintMode::Flat, PageTime::Wall)
                });
                return cx.new(|cx| Root::new(page, window, cx));
            }
            if panels {
                let panels = cx.new(|_| InspoPanels::default());
                return cx.new(|cx| Root::new(panels, window, cx));
            }
            let charts = cx.new(|_| ChartGallery::default());
            cx.new(|cx| Root::new(charts, window, cx))
        });
        if let Err(err) = opened {
            eprintln!("chart-gallery: open_window: {err}");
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
        assert!(!f.panels && parse_flags(&args("--panels")).unwrap().panels);
        assert!(!f.foundations && parse_flags(&args("--foundations")).unwrap().foundations);
        assert!(!f.live_turn && parse_flags(&args("--live-turn")).unwrap().live_turn);
        assert!(parse_flags(&args("--size big")).is_err());
        assert!(parse_flags(&args("--loud")).is_err());
    }
}
