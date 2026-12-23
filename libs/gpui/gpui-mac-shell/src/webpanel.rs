//! Web panels inside GPUI windows: a WKWebView child placed on a GPUI element, kept to local pages, with the page's own
//! accessibility tree (its `AXWebArea`) joined under the panel's node in the window's tree.
//!
//! GPUI draws the native views and the web stays in WebKit; the showdown put the Glyph's orb
//! page in a WKWebView child of a GPUI window at 59.6-60 fps. Two gaps remained there and this module closes them:
//!
//! - **The page was missing from the window's tree.** gpui-fast's AccessKit adapter answers for the window's content
//!   view, so AppKit never walks the web view under it. [`live`] (feature `webpanel`) adds the web view to the
//!   accessibility children of the panel's AccessKit node (see `live/ax.rs` for how and why).
//! - **Pure where it can be.** The geometry, the navigation allowlist and the local page source are pure and tested in
//!   every build; only the WebKit half sits behind the `webpanel` feature, because linking wry loads WebKit at launch
//!   and a window without a web panel must not carry it (the idle row).
//!
//! - **A page whose process stopped went blank in silence.** [`termination`] names the reason (WebKit's private
//!   callback, the public event as the fallback) and reloads the page, at most three times a minute; on by default,
//!   `live::PanelOptions::recover` turns it off.
//!
//! The page is served from memory or from one folder under the `panel` scheme (`panel://localhost/index.html`); a
//! navigation to anything else is refused, or handed to the default browser when the panel asks for that
//! ([`External`]). The served responses carry a content security policy that keeps every fetch on the scheme.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

// The WebKit half: `webpanel/live.rs` (a path rustfmt also resolves when it formats this file alone).
#[cfg(feature = "webpanel")]
#[path = "webpanel/live.rs"]
pub mod live;

// When the page's WebContent process stops: the reason's words and the reload policy (pure, every build).
#[path = "webpanel/termination.rs"]
pub mod termination;

// A covered panel lowered to a still: the level of detail while an overlay sits over the page (pure, every build).
#[path = "webpanel/lod.rs"]
pub mod lod;

// The shared native-child placement rules are the engine's (`vulpine_gpui_surface::placement`, where callers name them); its
// default feature set is pure geometry, with no renderer linked.

/// The scheme a panel's pages are served under.
pub const SCHEME: &str = "panel";

/// The address of a page the panel serves (`index.html` for an empty path).
pub fn page_url(path: &str) -> String {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    format!("{SCHEME}://localhost/{path}")
}

/// The accessibility identifier (AXIdentifier) of a panel's node: how the AX join finds the node AccessKit made for
/// it, and how a reader finds the panel in a dump. Stable for the panel's life.
pub fn ax_identifier(key: &str) -> String {
    format!("webpanel.{key}")
}

/// What a panel does with a navigation that leaves its own pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum External {
    /// Refuse it; the page stays where it is (the default).
    #[default]
    Refuse,
    /// Refuse it in the panel and open the address in the default browser (http and https only).
    HandToBrowser,
}

/// What happens to one navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// One of the panel's own pages: it loads.
    Allow,
    /// It does not load.
    Refuse,
    /// It does not load in the panel; the default browser opens this address.
    Browser(String),
}

/// The allowlist (deck's rule: a page in a GPUI window navigates only to what the app put
/// there): the panel's own scheme on `localhost`, `about:blank`, `file:` URLs inside the panel's folder (when it
/// serves one), and nothing else. Every other address is refused, or handed to the default browser when the panel
/// says so and the address is http or https.
pub fn decide(url: &str, folder: Option<&Path>, external: External) -> Decision {
    let lower = url.trim().to_ascii_lowercase();
    let own = format!("{SCHEME}://localhost/");
    if lower.starts_with(&own) || lower == format!("{SCHEME}://localhost") {
        return Decision::Allow;
    }
    if lower == "about:blank" {
        return Decision::Allow;
    }
    if lower.starts_with("file://") {
        let inside = folder.is_some_and(|root| file_inside(&url.trim()[7..], root));
        return if inside {
            Decision::Allow
        } else {
            Decision::Refuse
        };
    }
    let web = lower.starts_with("https://") || lower.starts_with("http://");
    match external {
        External::HandToBrowser if web => Decision::Browser(url.trim().to_string()),
        _ => Decision::Refuse,
    }
}

/// Whether a `file:` URL's path (after `file://`) names a file inside `root`: an absolute path with no parent steps,
/// starting with the root's components. Percent-escapes are not decoded, so an escaped `..` is not a parent step and
/// cannot climb out either.
fn file_inside(path: &str, root: &Path) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let path = Path::new(path);
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    root.is_absolute() && path.starts_with(root)
}

/// A path the scheme may serve: relative, no parent steps, no hidden files, no empty segments.
pub fn servable(path: &str) -> Option<&str> {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let ok = path
        .split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && part != "..");
    ok.then_some(path)
}

/// The content type for a served path, by its extension.
pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The content security policy every served response carries: scripts, styles, images and fetches only from the
/// panel's own scheme (and inline, for a generated page), so a page cannot reach the network from a subresource
/// either (the navigation allowlist covers only navigations).
pub const CSP: &str = "default-src panel:; script-src panel: 'unsafe-inline'; style-src panel: 'unsafe-inline'; img-src panel: data:; font-src panel: data:; connect-src panel:; frame-src panel:; form-action 'none'; base-uri 'none'";

/// Where a panel's pages come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Pages held in memory, by path (`index.html`, `chart.js`): a page the app generates.
    Pages(BTreeMap<String, Vec<u8>>),
    /// The files of one folder (an absolute path, or one in the app bundle's Resources).
    Folder(PathBuf),
}

impl Source {
    /// One generated HTML page as `index.html`.
    pub fn html(page: impl Into<String>) -> Self {
        let mut pages = BTreeMap::new();
        pages.insert("index.html".to_string(), page.into().into_bytes());
        Source::Pages(pages)
    }

    /// The folder this source serves, if it serves one (the allowlist admits `file:` URLs inside it).
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Source::Folder(dir) => Some(dir.as_path()),
            Source::Pages(_) => None,
        }
    }

    /// The bytes for a request path: `None` for a path the scheme refuses or that is not there.
    pub fn read(&self, request_path: &str) -> Option<(Vec<u8>, &'static str)> {
        let rel = servable(request_path)?;
        let bytes = match self {
            Source::Pages(pages) => pages.get(rel).cloned()?,
            Source::Folder(dir) => std::fs::read(dir.join(rel)).ok()?,
        };
        Some((bytes, content_type(rel)))
    }
}

/// The heading of [`sample_page`]: what a reader finds inside the page's web area.
pub const SAMPLE_HEADING: &str = "Five-day forecast";

/// The five days [`sample_page`] draws: (day, high in degrees Celsius).
pub const SAMPLE_DAYS: [(&str, u32); 5] = [
    ("Mon", 14),
    ("Tue", 17),
    ("Wed", 12),
    ("Thu", 9),
    ("Fri", 15),
];

/// A small local page for the kit's own windows (the gallery's web panel and the live AX test): a bar chart drawn
/// by the web layer as SVG, named for a screen reader, its numbers in a table, and an outside link the allowlist
/// refuses. Dark slate, the kit's tokens.
pub fn sample_page() -> String {
    let max = SAMPLE_DAYS.iter().map(|(_, t)| *t).max().unwrap_or(1) as f32;
    let (w, h, pad) = (300.0_f32, 120.0_f32, 6.0_f32);
    let slot = w / SAMPLE_DAYS.len() as f32;
    let mut bars = String::new();
    let mut rows = String::new();
    for (i, (day, t)) in SAMPLE_DAYS.iter().enumerate() {
        let bh = (*t as f32 / max) * (h - 22.0);
        let x = i as f32 * slot + pad;
        let y = h - 16.0 - bh;
        bars.push_str(&format!(
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{bw:.1}\" height=\"{bh:.1}\" rx=\"3\"/>\
             <text x=\"{cx:.1}\" y=\"{ty:.1}\">{day}</text>",
            bw = slot - 2.0 * pad,
            cx = x + (slot - 2.0 * pad) / 2.0,
            ty = h - 3.0,
        ));
        rows.push_str(&format!(
            "<tr><th scope=\"row\">{day}</th><td>{t} °C</td></tr>"
        ));
    }
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{SAMPLE_HEADING}</title><style>\
         html,body{{margin:0;background:#0f172a;color:#e2e8f0;font:13px -apple-system,system-ui,sans-serif}}\
         main{{padding:12px 14px}}h1{{font-size:15px;margin:0 0 8px}}svg{{display:block;width:100%;max-width:420px;height:auto}}\
         rect{{fill:#38bdf8}}text{{fill:#94a3b8;font-size:10px;text-anchor:middle}}\
         table{{border-collapse:collapse;margin-top:8px;font-variant-numeric:tabular-nums}}\
         th,td{{padding:2px 10px 2px 0;text-align:left;font-weight:400;color:#cbd5e1}}a{{color:#7dd3fc}}\
         </style></head><body><main><h1 id=\"h\">{SAMPLE_HEADING}</h1>\
         <svg viewBox=\"0 0 {w} {h}\" role=\"img\" aria-labelledby=\"h\">{bars}</svg>\
         <table><caption hidden>Highs by day</caption>{rows}</table>\
         <p><a id=\"out\" href=\"https://example.com/\">An outside link (the panel refuses it)</a></p>\
         </main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_surface::placement::{
        contains, intersection, placement, window_rect, Placement, Rect4, Tracker,
    };

    const MASK: Rect4 = [0.0, 0.0, 1280.0, 800.0];

    /// The child's frame tracks the GPUI element's bounds after a resize (carried over).
    #[test]
    fn the_child_follows_its_element() {
        let scale = 2.0;
        for composed in [true, false] {
            let mut t = Tracker::default();
            let before = [24.0, 412.0, 213.0, 160.0];
            let after = [24.0, 352.0, 180.0, 135.0];
            let p = t
                .place(before, MASK, 760.0, scale, composed)
                .expect("first");
            assert_eq!(window_rect(p, scale), Some(before));
            assert!(
                t.place(before, MASK, 760.0, scale, composed).is_none(),
                "no move, no placement"
            );
            let p = t
                .place(after, MASK, 640.0, scale, composed)
                .expect("a resize places it again");
            assert_eq!(window_rect(p, scale), Some(after), "composed {composed}");
            // The window grows back while the element keeps its bounds: placed again (AppKit moved it).
            let p = t
                .place(after, MASK, 700.0, scale, composed)
                .expect("a height change places it");
            assert_eq!(window_rect(p, scale), Some(after));
            assert_eq!(t.placements, 3);
            if let Placement::Composed { surface_px, view } = p {
                assert_eq!(
                    surface_px,
                    [48, 704, 360, 270],
                    "the surface takes device pixels"
                );
                assert_eq!(
                    view,
                    [0.0, 0.0, 180.0, 135.0],
                    "the web view fills it from its origin"
                );
            }
        }
    }

    #[test]
    fn a_clipped_element_clips_its_page_and_an_empty_one_hides_it() {
        let mut t = Tracker::default();
        let half_out = [0.0, 60.0, 300.0, 200.0];
        let list = [0.0, 100.0, 400.0, 500.0];
        // Scrolled half out of a list whose visible region starts at y 100: the surface takes the part that shows and
        // the page keeps its size inside it, 40 points above the surface's top, so it is clipped there.
        let p = t.place(half_out, list, 800.0, 2.0, true).expect("placed");
        assert_eq!(
            p,
            Placement::Composed {
                surface_px: [0, 200, 600, 320],
                view: [0.0, -40.0, 300.0, 200.0],
            }
        );
        assert_eq!(
            window_rect(p, 2.0),
            Some(half_out),
            "the page stays on its element"
        );
        // A direct child is not clipped: it hides.
        assert_eq!(placement(half_out, list, 2.0, false), Placement::Hidden);
        assert_eq!(window_rect(Placement::Hidden, 2.0), None);
        // Wholly out of the list, or empty: hidden either way.
        for composed in [true, false] {
            assert_eq!(
                placement([0.0, -150.0, 300.0, 200.0], list, 2.0, composed),
                Placement::Hidden
            );
        }
        // Scrolled back in: placed again, though the bounds alone did not change (the mask did).
        let p = t.place(half_out, [0.0, 0.0, 400.0, 500.0], 800.0, 2.0, true);
        assert_eq!(
            p,
            Some(Placement::Composed {
                surface_px: [0, 120, 600, 400],
                view: [0.0, 0.0, 300.0, 200.0],
            })
        );
        assert_eq!(
            placement([0.0, 0.0, 0.0, 10.0], MASK, 2.0, true),
            Placement::Hidden
        );
        assert_eq!(
            intersection([0.0, 0.0, 10.0, 10.0], [20.0, 0.0, 5.0, 5.0])[2],
            0.0
        );
        assert!(
            contains(MASK, [0.2, 0.0, 1280.0, 800.3]),
            "half a point of slack"
        );
    }

    #[test]
    fn the_allowlist_keeps_a_panel_on_its_own_pages() {
        let none = None;
        for ok in [
            "panel://localhost/index.html",
            "PANEL://localhost/chart.js?x=1",
            "panel://localhost",
            "about:blank",
        ] {
            assert_eq!(decide(ok, none, External::Refuse), Decision::Allow, "{ok}");
        }
        for bad in [
            "https://example.com/",
            "http://localhost:8080/",
            "panel://evil.example/index.html",
            "file:///etc/passwd",
            "data:text/html,<script>1</script>",
            "javascript:alert(1)",
            "mailto:someone@example.com",
            "blob:panel://localhost/1",
        ] {
            assert_eq!(
                decide(bad, none, External::Refuse),
                Decision::Refuse,
                "{bad}"
            );
        }
        // Handed to the browser: http(s) only; the rest is still refused.
        assert_eq!(
            decide("https://example.com/a", none, External::HandToBrowser),
            Decision::Browser("https://example.com/a".into())
        );
        assert_eq!(
            decide("mailto:a@b.c", none, External::HandToBrowser),
            Decision::Refuse
        );
        assert_eq!(
            decide("file:///etc/passwd", none, External::HandToBrowser),
            Decision::Refuse
        );
    }

    #[test]
    fn file_urls_only_inside_the_panels_folder() {
        let root = Some(Path::new(
            "/Applications/Vulpine.app/Contents/Resources/orb",
        ));
        let ok = "file:///Applications/Vulpine.app/Contents/Resources/orb/index.html";
        assert_eq!(decide(ok, root, External::Refuse), Decision::Allow);
        for bad in [
            "file:///Applications/Vulpine.app/Contents/Resources/orb/../secret.txt",
            "file:///Applications/Vulpine.app/Contents/Resources/orbit/index.html",
            "file:///etc/hosts",
            "file://other-host/Applications/Vulpine.app/Contents/Resources/orb/a",
        ] {
            assert_eq!(
                decide(bad, root, External::Refuse),
                Decision::Refuse,
                "{bad}"
            );
        }
    }

    #[test]
    fn the_scheme_serves_only_its_pages() {
        assert_eq!(servable("/"), Some("index.html"));
        assert_eq!(servable("/chart.js"), Some("chart.js"));
        for bad in ["/../secret", "/a/../../b", "/.env", "/a//b"] {
            assert_eq!(servable(bad), None, "{bad}");
        }
        let source = Source::html("<h1>hi</h1>");
        let (bytes, kind) = source.read("/").expect("index");
        assert_eq!(bytes, b"<h1>hi</h1>");
        assert_eq!(kind, "text/html; charset=utf-8");
        assert!(source.read("/other.html").is_none());
        assert!(source.read("/../index.html").is_none());
        assert_eq!(source.folder(), None);
        assert_eq!(page_url(""), "panel://localhost/index.html");
        assert_eq!(page_url("/a.html"), "panel://localhost/a.html");
        assert_eq!(ax_identifier("forecast"), "webpanel.forecast");
    }

    #[test]
    fn the_sample_page_names_its_chart_and_holds_its_numbers() {
        let page = sample_page();
        assert!(page.contains(&format!("<title>{SAMPLE_HEADING}</title>")));
        assert!(page.contains("role=\"img\" aria-labelledby=\"h\""));
        assert_eq!(page.matches("<rect ").count(), SAMPLE_DAYS.len());
        assert!(page.contains("<th scope=\"row\">Thu</th><td>9 °C</td>"));
        assert!(!page.contains("<script"), "a static page");
    }

    #[test]
    fn the_policy_keeps_fetches_on_the_scheme() {
        assert!(CSP.contains("connect-src panel:"));
        assert!(!CSP.contains("http"), "no network origin is admitted");
    }
}
