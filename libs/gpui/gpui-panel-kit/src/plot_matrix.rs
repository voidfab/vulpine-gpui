//! An area-by-area matrix trace. The host supplies the normalized height and ink of each beat.
use super::*;
/// Columns a beat takes, and the quiet columns before the first and after the last.
pub const BEAT_COLS: usize = 16;
pub const MARGIN_COLS: usize = 2;
/// The fewest and the most rows the matrix draws (it adds rows as it grows taller, so its dots stay round and evenly
/// spaced), and the closest its rows come: a narrow page never paints thousands of dots.
pub const MIN_ROWS: usize = 9;
const MAX_ROWS: usize = 40;
const MIN_PITCH: f32 = 6.0;

/// One beat's shape, column by column: above the baseline (-) as a share of the rows above it, below (+) as a share
/// of the rows below it. The P wave, the dip, the spike, its fall, the T wave.
const WELL: [f32; BEAT_COLS] = [
    0.0, 0.0, -0.15, -0.22, -0.15, 0.0, 0.25, -1.0, 0.8, 0.0, -0.18, -0.28, -0.28, -0.18, 0.0, 0.0,
];

/// The baseline's row in a matrix `rows` tall: three fifths down, so the spike above it has the most room and the
/// fall below it the rest (an ECG's trace sits low on its paper).
pub fn baseline(rows: usize) -> usize {
    rows * 3 / 5
}
/// The rows a trace `width` x `height` of `cols` columns draws: as far apart as its columns, never closer than
/// [`MIN_PITCH`], from [`MIN_ROWS`] to [`MAX_ROWS`].
pub fn rows_for(width: f32, height: f32, cols: usize) -> usize {
    let pitch = (width / cols.max(1) as f32).max(MIN_PITCH);
    ((height / pitch).floor() as usize).clamp(MIN_ROWS, MAX_ROWS)
}

/// The row lit in each column of one beat (0 is the top) in a matrix `rows` tall.
fn beat_rows(share: f32, rows: usize) -> [usize; BEAT_COLS] {
    let base = baseline(rows);
    let (up, down) = (base as f32, (rows - 1 - base) as f32);
    let share = share.clamp(0., 1.);
    WELL.map(|d| {
        let reach = if d < 0.0 { up } else { down };
        let offset = (d * share * reach).round() as isize;
        base.saturating_add_signed(offset).min(rows - 1)
    })
}

/// Every column's lit row and its tone, left to right, for `beats` in a matrix `rows` tall.
pub fn trace(beats: &[(f32, Rgba)], rows: usize, quiet: Rgba) -> Vec<(usize, Rgba)> {
    let mid = baseline(rows);
    let mut cols: Vec<(usize, Rgba)> = vec![(mid, quiet); MARGIN_COLS];
    for &(beat, tone) in beats {
        cols.extend(beat_rows(beat, rows).into_iter().map(|row| (row, tone)));
    }
    cols.extend(std::iter::repeat_n((mid, quiet), MARGIN_COLS));
    cols
}
/// The columns of the whole trace for `areas` (the labels under it share them).
pub fn cols_for(areas: usize) -> usize {
    2 * MARGIN_COLS + areas * BEAT_COLS
}
pub fn matrix(beats: Vec<(f32, Rgba)>, t: Tones, phase: f32) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            let cols = cols_for(beats.len());
            let rows = rows_for(width, height, cols);
            let pitch = width / cols as f32;
            let step = height / rows as f32;
            let r = pitch.min(step) * 0.28;
            let sweep = phase * (cols as f32 + 12.) - 2.;
            let mut last = baseline(rows);
            for (x, (row, ink)) in trace(&beats, rows, t.muted).into_iter().enumerate() {
                let lo = last.min(row);
                let hi = last.max(row);
                let age = sweep - x as f32;
                let intensity = (1. - age.abs() / 9.).max(0.).powi(2);
                let px = (x as f32 + 0.5) * pitch;
                let loc = |y| at(b.origin, px, (y as f32 + 0.5) * step);
                if lo < hi {
                    beam(w, [loc(lo), loc(hi)], r * 0.86, alpha(ink, 0.44));
                }
                for y in 0..rows {
                    let p = loc(y);
                    if (lo..=hi).contains(&y) {
                        let bright = if age < 0. { 0.32 } else { 1. };
                        dot(
                            w,
                            p,
                            r * (2. + 2. * intensity),
                            alpha(ink, 0.14 + 0.21 * intensity),
                        );
                        dot(w, p, r, mix(t.line, ink, bright));
                        dot(
                            w,
                            p,
                            r * 0.58,
                            alpha(t.strong, 0.25 * bright + 0.67 * intensity),
                        );
                    } else {
                        dot(w, p, r * 0.41, mix(t.line, ink, 0.25 * intensity));
                    }
                }
                if intensity > 0. {
                    spark(w, loc(row), r * 1.6, ink, t.strong, intensity);
                }
                last = row;
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_area_stays_on_baseline() {
        let t = Tones::slate();
        for rows in MIN_ROWS..=MAX_ROWS {
            let v = trace(&[(0., t.bad)], rows, t.muted);
            assert!(v.iter().all(|p| p.0 == baseline(rows)));
        }
    }
}
