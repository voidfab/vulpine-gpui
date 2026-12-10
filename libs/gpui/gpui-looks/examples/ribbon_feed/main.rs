//! Silent, headless motion fixture. Stdout is raw 1280×720 BGRA at 30 fps;
//! only run it under the local media fixture, which owns the pipe deadline.

#[cfg(target_os = "macos")]
mod latest;
#[cfg(target_os = "macos")]
mod ribbon;

#[cfg(target_os = "macos")]
fn main() -> Result<(), String> {
    use std::io::{Read, Write};

    use vulpine_gpui_looks::passes::Gpu;

    let mut args = std::env::args().skip(1);
    let frames = match (args.next().as_deref(), args.next()) {
        (Some("--frames"), Some(count)) => count.parse::<u32>().ok(),
        _ => None,
    }
    .filter(|n| (1..=600).contains(n))
    .ok_or("usage: ribbon_feed --frames <1..600> [--prime]")?;
    let prime = match (args.next().as_deref(), args.next()) {
        (None, None) => false,
        (Some("--prime"), None) => true,
        _ => return Err("usage: ribbon_feed --frames <1..600> [--prime]".into()),
    };
    let gpu = Gpu::headless().map_err(|err| err.to_string())?;
    // The standard stdout handle is line buffered. Use the raw macOS fd so
    // pixel bytes aren't scanned for newlines and a frame maps to one write loop.
    let mut out = std::fs::File::options()
        .write(true)
        .open("/dev/stdout")
        .map_err(|err| format!("open raw stdout: {err}"))?;
    let mut feed = ribbon::Feed::new(&gpu);
    if prime {
        feed.prime(&mut out)?;
        let mut ready = [0];
        std::io::stdin()
            .read_exact(&mut ready)
            .map_err(|err| format!("encoder readiness: {err}"))?;
        if ready != *b"\n" {
            return Err("invalid encoder readiness".into());
        }
    }
    let latest = latest::Latest::<Vec<u8>>::default();
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let result = (|| {
                while let Some(frame) = latest.take() {
                    out.write_all(&frame)?;
                }
                Ok::<(), std::io::Error>(())
            })();
            latest.close();
            result
        });
        let rendered = ribbon::render(&mut feed, frames, &latest);
        let replaced = latest.close();
        writer
            .join()
            .map_err(|_| "raw writer panicked")?
            .map_err(|err| format!("raw writer: {err}"))?;
        let first_replacement = rendered?;
        if replaced > 0 {
            return Err(format!(
                "encoder backpressure replaced {replaced} frame(s); first replacement at {first_replacement:?}"
            ));
        }
        Ok(())
    })
}

#[cfg(not(target_os = "macos"))]
fn main() -> Result<(), &'static str> {
    Err("ribbon_feed requires the Metal Surface3D backend")
}
