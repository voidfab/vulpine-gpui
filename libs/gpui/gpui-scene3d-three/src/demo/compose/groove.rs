//! Named drum grooves, kits, bass styles, Euclidean rhythms, char-grid parser, and section arrangements.

use super::super::music::Bass;
use super::scale::PitchSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DrumBar {
    pub kick: u16,
    pub snare: u16,
    pub hat: u16,
    pub open_hat: u16,
}

/// Parses a 16-step char grid into a `u16` bitmask (`x`/`X`/`o`/`O`/`1` = hit; `.`/`-`/`_`/`0` = rest; whitespace and `|` ignored).
pub fn parse_grid(pattern: &str) -> u16 {
    let mut mask = 0u16;
    let mut step = 0usize;
    for ch in pattern.chars() {
        if ch.is_whitespace() || ch == '|' {
            continue;
        }
        if step >= 16 {
            break;
        }
        if matches!(ch, 'x' | 'X' | 'o' | 'O' | '1') {
            mask |= 1u16 << step;
        }
        step += 1;
    }
    mask
}

/// Bjorklund's Euclidean rhythm algorithm distributing `pulses` evenly across `steps`.
pub fn bjorklund_vec(steps: usize, pulses: usize) -> Vec<bool> {
    if steps == 0 {
        return Vec::new();
    }
    let clamped = pulses.min(steps);
    if clamped == 0 {
        return vec![false; steps];
    }
    if clamped == steps {
        return vec![true; steps];
    }
    let mut head: Vec<Vec<bool>> = (0..clamped).map(|_| vec![true]).collect();
    let mut tail: Vec<Vec<bool>> = (0..(steps - clamped)).map(|_| vec![false]).collect();
    while tail.len() > 1 {
        let pairs = head.len().min(tail.len());
        let mut next_head = Vec::with_capacity(pairs);
        let mut next_tail = Vec::new();
        for i in 0..pairs {
            let mut combined = head[i].clone();
            combined.extend_from_slice(&tail[i]);
            next_head.push(combined);
        }
        if head.len() > pairs {
            next_tail.extend_from_slice(&head[pairs..]);
        } else {
            next_tail.extend_from_slice(&tail[pairs..]);
        }
        head = next_head;
        tail = next_tail;
    }
    let mut out = Vec::with_capacity(steps);
    for g in head {
        out.extend(g);
    }
    for g in tail {
        out.extend(g);
    }
    out
}

/// 16-step Euclidean bitmask (bit `i` = step `i`), safely clamped to `steps.min(16)`.
pub fn bjorklund(steps: usize, pulses: usize) -> u16 {
    let n = steps.min(16);
    let seq = bjorklund_vec(n, pulses.min(n));
    let mut mask = 0u16;
    for (i, hit) in seq.into_iter().enumerate() {
        if hit {
            mask |= 1u16 << i;
        }
    }
    mask
}

pub fn rotate_mask(mask: u16, steps: u32, shift: u32) -> u16 {
    if steps == 0 || steps > 16 {
        return mask;
    }
    let width_mask = if steps == 16 {
        u16::MAX
    } else {
        (1u16 << steps) - 1
    };
    let m = mask & width_mask;
    let s = shift % steps;
    if s == 0 {
        return m;
    }
    ((m << s) | (m >> (steps - s))) & width_mask
}

pub fn named_drum_groove(name: &str) -> Option<DrumBar> {
    let bar = match name {
        "silent" => DrumBar::default(),
        "four-on-floor" => DrumBar {
            kick: parse_grid("x...x...x...x..."),
            snare: parse_grid("....x.......x..."),
            hat: parse_grid("x.x.x.x.x.x.x.x."),
            open_hat: parse_grid("..x...x...x...x."),
        },
        "half-time" => DrumBar {
            kick: parse_grid("x.........x....."),
            snare: parse_grid("........x......."),
            hat: parse_grid("x.x.x.x.x.x.x.x."),
            open_hat: parse_grid("..............x."),
        },
        "witch-house" => DrumBar {
            kick: parse_grid("x..x......x....."),
            snare: parse_grid("........x......."),
            hat: parse_grid("x.x.xx.xx.x.xxx."),
            open_hat: parse_grid("....x.......x..."),
        },
        "dungeon" => DrumBar {
            kick: parse_grid("x.....x...x....."),
            snare: parse_grid("....x.........x."),
            hat: parse_grid("x...x...x...x..."),
            open_hat: 0,
        },
        "ambient" => DrumBar {
            kick: parse_grid("x..............."),
            snare: 0,
            hat: bjorklund(16, 5),
            open_hat: 0,
        },
        "breakbeat" => DrumBar {
            kick: parse_grid("x.....x...x....."),
            snare: parse_grid("....x.......x..x"),
            hat: parse_grid("xxxxxxxxxxxxxxxx"),
            open_hat: parse_grid("..x.......x....."),
        },
        "motorik" => DrumBar {
            kick: parse_grid("x.x.x.x.x.x.x.x."),
            snare: parse_grid("....x.......x..."),
            hat: parse_grid("x.x.x.x.x.x.x.x."),
            open_hat: 0,
        },
        "foxfire-boot" => DrumBar {
            kick: parse_grid("x...x...x...x..."),
            snare: 0,
            hat: 0,
            open_hat: 0,
        },
        "foxfire-build" => DrumBar {
            kick: parse_grid("x...x...x...x..."),
            snare: 0,
            hat: parse_grid("..x...x...x...x."),
            open_hat: 0,
        },
        _ => return None,
    };
    Some(bar)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kit {
    K808,
    K909,
    Lofi,
    Punchy,
    Chip,
    Dread,
}

impl Kit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::K808 => "808",
            Self::K909 => "909",
            Self::Lofi => "lofi",
            Self::Punchy => "punchy",
            Self::Chip => "chip",
            Self::Dread => "dread",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "808" => Some(Self::K808),
            "909" => Some(Self::K909),
            "lofi" => Some(Self::Lofi),
            "punchy" => Some(Self::Punchy),
            "chip" => Some(Self::Chip),
            "dread" => Some(Self::Dread),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BassStyle {
    Off,
    Sub,
    Driving,
    Syncopated,
    Acid,
    Walking,
    Drone,
}

impl BassStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Sub => "sub",
            Self::Driving => "driving",
            Self::Syncopated => "syncopated",
            Self::Acid => "acid",
            Self::Walking => "walking",
            Self::Drone => "drone",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "sub" => Some(Self::Sub),
            "driving" => Some(Self::Driving),
            "syncopated" => Some(Self::Syncopated),
            "acid" => Some(Self::Acid),
            "walking" => Some(Self::Walking),
            "drone" => Some(Self::Drone),
            _ => None,
        }
    }

    pub const fn to_foxfire_bass(self) -> Bass {
        match self {
            Self::Off => Bass::Off,
            Self::Sub | Self::Drone | Self::Driving => Bass::Drive,
            Self::Syncopated | Self::Walking => Bass::Syncop,
            Self::Acid => Bass::Acid,
        }
    }

    /// Generates `(step, midi, len_steps)` notes for one bar strictly inside `scale` rooted at `key_root`.
    pub fn bar_notes(
        self,
        scale: PitchSet,
        key_root: i32,
        chord_degree: i32,
    ) -> Vec<(u8, i32, u8)> {
        let deg_oct = scale.degree_count() as i32;
        let deg = |offset: i32| scale.degree_midi(key_root, chord_degree + offset);
        match self {
            Self::Off => Vec::new(),
            Self::Drone => vec![(0, deg(0), 16)],
            Self::Sub => vec![(0, deg(0), 8), (10, deg(0), 6)],
            Self::Driving => vec![
                (0, deg(0), 2),
                (2, deg(0), 1),
                (3, deg(deg_oct), 1),
                (5, deg(0), 2),
                (7, deg(deg_oct), 1),
                (8, deg(0), 2),
                (10, deg(0), 1),
                (11, deg(deg_oct), 1),
                (13, deg(4), 2),
                (15, deg(deg_oct), 1),
            ],
            Self::Syncopated => vec![
                (0, deg(0), 2),
                (3, deg(0), 2),
                (6, deg(deg_oct), 2),
                (8, deg(0), 2),
                (10, deg(4), 2),
                (12, deg(deg_oct), 2),
                (14, deg(2), 2),
            ],
            Self::Acid => vec![
                (0, deg(0), 1),
                (1, deg(0), 1),
                (2, deg(deg_oct), 1),
                (4, deg(2), 1),
                (6, deg(deg_oct), 1),
                (7, deg(4), 1),
                (8, deg(0), 1),
                (9, deg(deg_oct), 1),
                (11, deg(2), 1),
                (13, deg(4), 1),
                (14, deg(deg_oct), 1),
                (15, deg(6), 1),
            ],
            Self::Walking => vec![
                (0, deg(0), 4),
                (4, deg(2), 4),
                (8, deg(4), 4),
                (12, deg(5), 4),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Intro,
    VerseA,
    ChorusB,
    Breakdown,
    Fill,
    Outro,
}

/// Plans a section layout of exact length `bars` (`intro`, `A`, `B`, `fill`, `outro`).
pub fn plan_sections(bars: u32) -> Vec<SectionKind> {
    let n = bars as usize;
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![SectionKind::VerseA];
    }
    if n <= 4 {
        let mut out = vec![SectionKind::Intro];
        for i in 1..n {
            out.push(if i + 1 == n {
                SectionKind::Fill
            } else {
                SectionKind::VerseA
            });
        }
        return out;
    }
    let intro_len = (n / 8).clamp(1, 4);
    let outro_len = (n / 8).clamp(1, 4);
    let body_len = n.saturating_sub(intro_len + outro_len);
    let mut out = Vec::with_capacity(n);
    out.extend(std::iter::repeat_n(SectionKind::Intro, intro_len));
    for i in 0..body_len {
        let phase = (i / 4) % 3;
        let is_bar_end = (i + 1) % 4 == 0;
        let kind = if is_bar_end && i + 1 < body_len {
            SectionKind::Fill
        } else {
            match phase {
                0 => SectionKind::VerseA,
                1 => SectionKind::ChorusB,
                _ => SectionKind::Breakdown,
            }
        };
        out.push(kind);
    }
    out.extend(std::iter::repeat_n(SectionKind::Outro, outro_len));
    out.truncate(n);
    out
}
