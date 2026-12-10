//! native_view_probe: the first experiment of the native-view seam, in a plain GPUI window. A 3-page PDF (written here,
//! no asset committed) in PDFKit's view under a file pane's chrome, its page buttons going through the PDF kind's
//! action allowlist, and a **Menu** whose card is a deferred draw over the document: gpui-fast's window composition
//! hosts the view under GPUI's overlay surface, so the card lands above it with no hole cut.
//!
//! Flags: `--kind pdf|quicklook|media` (default pdf) with `--file PATH` (the PDF is written when none is named),
//! `--menu-open` (start with the menu drawn), `--demo` (steps by itself for a film), `--window-file PATH` (the pid and window number for
//! `screencapture -l`), `--exit-after S`.

use std::path::PathBuf;
use std::time::Duration;

use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::button;
use vulpine_gpui_components::gpui::{
    deferred, div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement,
    Render, Role, Styled, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Sizable;
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_surface::appkit::native_view::{self, Args, Kind, NativeView, Spec};

struct Flags {
    kind: Kind,
    file: Option<PathBuf>,
    menu_open: bool,
    window_file: Option<String>,
    exit_after: Option<f64>,
    /// Steps on its own for a film: next page, next page, the menu over the page, the menu gone, back a page.
    demo: bool,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut f = Flags {
        kind: Kind::Pdf,
        file: None,
        menu_open: false,
        window_file: None,
        exit_after: None,
        demo: false,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--kind" => {
                let word = value("--kind")?;
                f.kind =
                    Kind::parse(&word).ok_or(format!("--kind pdf|quicklook|media, not {word}"))?;
            }
            "--file" => f.file = Some(PathBuf::from(value("--file")?)),
            "--menu-open" => f.menu_open = true,
            "--demo" => f.demo = true,
            "--window-file" => f.window_file = Some(value("--window-file")?),
            "--exit-after" => {
                f.exit_after = Some(
                    value("--exit-after")?
                        .parse()
                        .map_err(|_| "--exit-after S")?,
                )
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(f)
}

/// A hand-written PDF of three 300 x 400 point pages, each a band, its words and a box.
fn three_pages() -> Vec<u8> {
    let pages = ["The first page", "The second page", "The third page"];
    let n = pages.len();
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            (0..n)
                .map(|i| format!("{} 0 R", 4 + 2 * i))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for (i, words) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << /Font << /F1 3 0 R >> >> \
             /Contents {} 0 R >>",
            5 + 2 * i
        ));
        let stream = format!(
            "0.15 0.35 0.75 rg 20 300 260 70 re f 0 0 0 rg BT /F1 24 Tf 30 240 Td ({words}) Tj ET \
             BT /F1 12 Tf 30 215 Td (Page {} of {n}) Tj ET 0.95 0.55 0.15 rg 40 50 220 130 re f",
            i + 1
        );
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    table.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    out.extend_from_slice(table.as_bytes());
    out
}

struct Probe {
    view: Option<NativeView>,
    why: Option<String>,
    menu: bool,
}

impl Render for Probe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self
            .view
            .as_ref()
            .map(NativeView::state)
            .unwrap_or_default();
        let words = match state.page {
            Some((at, of)) => format!("Page {} of {of}", at.max(1)),
            None => self.why.clone().unwrap_or_else(|| "native view".into()),
        };
        let act = |id: &'static str,
                   label: &'static str,
                   action: &'static str,
                   cx: &mut Context<Self>| {
            button(id, label, label)
                .small()
                .outline()
                .on_click(cx.listener(move |this: &mut Probe, _, _, cx| {
                    if let Some(view) = &this.view
                        && let Err(why) = view.call(action, Args::None)
                    {
                        eprintln!("native_view_probe: {why}");
                    }
                    cx.notify();
                }))
        };
        let menu = self.menu.then(|| {
            deferred(
                labeled("menu", Role::Menu, "Menu")
                    .absolute()
                    .top(px(92.0))
                    .left(px(28.0))
                    .w(px(220.0))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(0x1f2430))
                    .border_1()
                    .border_color(rgb(0x3a4256))
                    .text_color(rgb(0xe8ecf4))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child("Open with Preview")
                    .child("Copy the file")
                    .child("Show in the conversation")
                    .child(
                        div()
                            .text_color(rgb(0x9aa3b5))
                            .child("drawn above the native view"),
                    ),
            )
            .with_priority(1)
        });
        div()
            .size_full()
            .bg(rgb(0x12151c))
            .text_color(rgb(0xe8ecf4))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        button("menu-toggle", "Menu", "Menu")
                            .small()
                            .outline()
                            .on_click(cx.listener(|this: &mut Probe, _, _, cx| {
                                this.menu = !this.menu;
                                cx.notify();
                            })),
                    )
                    .child(div().child("three-pages.pdf · PDF · 3 pages"))
                    .child(div().flex_1())
                    .child(act("back", "‹ Previous", "pdf.previous", cx))
                    .child(div().child(words))
                    .child(act("next", "Next ›", "pdf.next", cx)),
            )
            .child(
                labeled("document", Role::Document, "three-pages.pdf")
                    .flex_1()
                    .rounded(px(6.0))
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .children(self.view.as_ref().map(NativeView::element)),
            )
            .children(menu)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = match parse_flags(&args) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("native_view_probe: {e}");
            std::process::exit(2);
        }
    };
    let file = flags.file.clone().unwrap_or_else(|| {
        let path =
            std::env::temp_dir().join(format!("native-view-probe-{}.pdf", std::process::id()));
        std::fs::write(&path, three_pages()).expect("the probe writes its PDF");
        path
    });
    eprintln!("native_view_probe: file {}", file.display());
    eprintln!(
        "native_view_probe: capabilities {:?}",
        native_view::capabilities()
            .kinds
            .iter()
            .map(|(k, _)| k.name())
            .collect::<Vec<_>>()
    );
    vulpine_gpui_components::gpui_platform::application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(80.0), px(80.0)),
                size: size(px(720.0), px(640.0)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("native-view probe".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let kind = flags.kind;
        let menu = flags.menu_open;
        let window_file = flags.window_file.clone();
        let demo = flags.demo;
        let file = file.clone();
        cx.open_window(options, move |window, cx| {
            let made = Spec::new(kind, &file)
                .and_then(|spec| NativeView::new(spec, window))
                .map_err(|e| e.to_string());
            if let Ok(view) = &made {
                eprintln!(
                    "native_view_probe: {} view, composed {}",
                    kind.name(),
                    view.composed()
                );
            }
            if let Some(path) = window_file.as_deref() {
                let number = vulpine_gpui_mac_shell::appkit::window_number(window, false);
                let info =
                    serde_json::json!({ "pid": std::process::id(), "window_number": number });
                let _ = std::fs::write(path, info.to_string());
            }
            let probe = cx.new(|_| Probe {
                why: made.as_ref().err().cloned(),
                view: made.ok(),
                menu,
            });
            if demo {
                let probe = probe.downgrade();
                cx.spawn(async move |cx| {
                    let steps = ["next", "next", "menu", "menu", "previous", "previous"];
                    for step in steps.iter().cycle().take(12) {
                        cx.background_executor()
                            .timer(Duration::from_millis(1200))
                            .await;
                        let Some(probe) = probe.upgrade() else { return };
                        probe.update(cx, |p, cx| {
                            match *step {
                                "menu" => p.menu = !p.menu,
                                action => {
                                    if let Some(view) = &p.view {
                                        let _ = view.call(&format!("pdf.{action}"), Args::None);
                                    }
                                }
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            probe
        })
        .expect("the probe opens its window");
        cx.activate(true);
        if let Some(secs) = flags.exit_after {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(secs))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}
