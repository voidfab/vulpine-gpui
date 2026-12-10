//! The JSON lines both ways (std plus serde_json): what a panel's program sends ([`Out`], parsed leniently: an unknown
//! method is [`Out::Unknown`] and ignored, a missing field is its default) and what the host sends it (one function
//! per message). Every message is `{"method": "...", "params": {...}}` on one line; none has a reply.

use base64::Engine as _;
use serde_json::{json, Map, Value};

use super::PROTOCOL;

/// The most characters of a status's words, a notice, a row's label or value, a table's title (longer is cut, with an
/// ellipsis, never refused).
pub const MAX_STATUS: usize = 60;
pub const MAX_NOTICE: usize = 200;
pub const MAX_CELL: usize = 96;
/// The most rows a table holds (more are dropped) and the most tables a panel shows.
pub const MAX_ROWS: usize = 64;
pub const MAX_TABLES: usize = 8;
/// A frame's largest side, pixels, and its largest message (base64 characters): a bigger one is refused.
pub const MAX_FRAME_SIDE: u32 = 4096;
pub const MAX_FRAME_DATA: usize = 16 << 20;

/// What a word is for (the host draws it in its own color for that role).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
    Info,
}

impl Tone {
    /// pi-gpui's names (`success`, `warning`, `error`, `info`) and the kit's (`good`, `warn`, `bad`); anything else
    /// is plain.
    pub fn parse(name: Option<&str>) -> Tone {
        match name {
            Some("success" | "good") => Tone::Good,
            Some("warning" | "warn") => Tone::Warn,
            Some("error" | "bad") => Tone::Bad,
            Some("info") => Tone::Info,
            _ => Tone::Plain,
        }
    }
}

/// A frame's encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mime {
    Png,
    Jpeg,
}

impl Mime {
    pub fn parse(name: &str) -> Option<Mime> {
        match name {
            "image/png" => Some(Mime::Png),
            "image/jpeg" | "image/jpg" => Some(Mime::Jpeg),
            _ => None,
        }
    }
}

/// One row of a table: a label, its value, a tone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub tone: Tone,
}

/// One message from the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// `status.set`: a declared status's words.
    Status {
        id: String,
        text: String,
        tone: Tone,
        busy: bool,
    },
    /// `status.clear`: a declared status back to its label alone.
    StatusClear { id: String },
    /// `notify`: the panel's one notice (a newer one replaces it).
    Notify { message: String, tone: Tone },
    /// `view.frame`: a picture for a declared view, base64 PNG or JPEG (`mimeType`).
    Frame {
        view_id: String,
        mime: Option<Mime>,
        data: String,
    },
    /// `rows.set`: a table, by id (a newer one with the same id replaces it), on `panel` or the first panel.
    Rows {
        id: String,
        panel: Option<String>,
        title: String,
        rows: Vec<Row>,
    },
    /// `log`: a line for the host's log.
    Log { message: String },
    /// A method this host does not know: ignored, so a newer program still runs here.
    Unknown(String),
}

/// `text` on one line, at most `max` characters (cut with an ellipsis).
pub fn one_line(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    cut
}

fn str_of(params: &Value, key: &str) -> String {
    params[key].as_str().unwrap_or_default().to_string()
}

impl Out {
    /// One line from the program, or why it is not a message (not JSON, not an object, no `method`).
    pub fn parse_line(line: &[u8]) -> Result<Out, String> {
        let value: Value = serde_json::from_slice(line).map_err(|e| format!("not JSON: {e}"))?;
        Out::from_value(&value).ok_or_else(|| "not a message: no \"method\"".to_string())
    }

    /// A parsed line as a message, or `None` when it has no `method`.
    pub fn from_value(value: &Value) -> Option<Out> {
        let method = value.get("method")?.as_str()?;
        let params = &value["params"];
        let tone = Tone::parse(params["tone"].as_str());
        Some(match method {
            "status.set" => Out::Status {
                id: str_of(params, "id"),
                text: one_line(params["text"].as_str().unwrap_or_default(), MAX_STATUS),
                tone,
                busy: params["busy"].as_bool().unwrap_or(false),
            },
            "status.clear" => Out::StatusClear {
                id: str_of(params, "id"),
            },
            "notify" => Out::Notify {
                message: one_line(params["message"].as_str().unwrap_or_default(), MAX_NOTICE),
                tone,
            },
            "view.frame" => Out::Frame {
                view_id: str_of(params, "viewId"),
                mime: Mime::parse(params["mimeType"].as_str().unwrap_or("image/png")),
                data: str_of(params, "data"),
            },
            "rows.set" => Out::Rows {
                id: str_of(params, "id"),
                panel: params["panel"].as_str().map(str::to_string),
                title: one_line(params["title"].as_str().unwrap_or_default(), MAX_CELL),
                rows: params["rows"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(MAX_ROWS)
                    .map(|row| Row {
                        label: one_line(row["label"].as_str().unwrap_or_default(), MAX_CELL),
                        value: one_line(&cell(&row["value"]), MAX_CELL),
                        tone: Tone::parse(row["tone"].as_str()),
                    })
                    .collect(),
            },
            "log" => Out::Log {
                message: one_line(params["message"].as_str().unwrap_or_default(), MAX_NOTICE),
            },
            other => Out::Unknown(one_line(other, 64)),
        })
    }
}

/// A row's value in words: a string as it is, a number or a boolean written out, anything else empty.
pub(crate) fn cell(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// A decoded frame: BGRA rows, as GPUI's atlas takes a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A frame's base64 PNG or JPEG decoded to BGRA, at most `max_w` x `max_h` pixels (the host passes twice the view's
/// declared size), or why not (bad base64, an unknown type, not a picture, too big).
pub fn decode_frame(
    mime: Option<Mime>,
    data: &str,
    max_w: u32,
    max_h: u32,
) -> Result<Picture, String> {
    let Some(mime) = mime else {
        return Err("a frame is image/png or image/jpeg".into());
    };
    if data.len() > MAX_FRAME_DATA {
        return Err(format!(
            "a frame of {} characters, at most {MAX_FRAME_DATA}",
            data.len()
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|e| format!("not base64: {e}"))?;
    let format = match mime {
        Mime::Png => image::ImageFormat::Png,
        Mime::Jpeg => image::ImageFormat::Jpeg,
    };
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    let (max_w, max_h) = (max_w.min(MAX_FRAME_SIDE), max_h.min(MAX_FRAME_SIDE));
    limits.max_image_width = Some(max_w);
    limits.max_image_height = Some(max_h);
    limits.max_alloc = Some(u64::from(max_w) * u64::from(max_h) * 4 + (1 << 20));
    reader.limits(limits);
    let mut rgba = reader
        .decode()
        .map_err(|e| format!("not a picture: {e}"))?
        .into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let (width, height) = rgba.dimensions();
    Ok(Picture {
        width,
        height,
        bgra: rgba.into_raw(),
    })
}

/// A message to the program, as one line.
fn line(method: &str, params: Value) -> String {
    json!({ "method": method, "params": params }).to_string()
}

/// `initialize`, the first line the program reads: the protocol, the host's name, the process's id and folder, the
/// reduced-motion answer (draw still: send a frame only when what it shows changes) and the host's colors by role
/// (`#rrggbb`), so a frame can match the window.
pub fn initialize(
    host: &str,
    id: &str,
    dir: &std::path::Path,
    reduced_motion: bool,
    tones: &[(&str, String)],
) -> String {
    let tones: Map<String, Value> = tones
        .iter()
        .map(|(role, hex)| ((*role).to_string(), Value::String(hex.clone())))
        .collect();
    line(
        "initialize",
        json!({
            "protocol": PROTOCOL,
            "host": host,
            "process": { "id": id, "dir": dir.display().to_string() },
            "reducedMotion": reduced_motion,
            "tones": tones,
        }),
    )
}

/// `panel.open`: panel `id` is on screen (frames are wanted).
pub fn panel_open(id: &str) -> String {
    line("panel.open", json!({ "panel": id }))
}

/// `panel.close`: panel `id` left the screen (a polite program stops its frames until the next open).
pub fn panel_close(id: &str) -> String {
    line("panel.close", json!({ "panel": id }))
}

/// `feed`: feed `name`'s answer changed (written without copying `value`).
pub fn feed(name: &str, value: &Value) -> String {
    format!(
        "{{\"method\":\"feed\",\"params\":{{\"name\":{},\"value\":{}}}}}",
        Value::String(name.to_string()),
        value
    )
}

/// `reducedMotion`: the person's reduced-motion answer changed.
pub fn reduced_motion(on: bool) -> String {
    line("reducedMotion", json!({ "on": on }))
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
