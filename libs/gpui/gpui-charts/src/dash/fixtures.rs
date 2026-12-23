//! The cards' fixture data, two variants each (`v` 0 and 1, the gallery's "Next data" swaps them), deterministic (a
//! hash, never a random source), shaped like a voice assistant's day: turn legs in ms against their budgets, tool
//! rounds, hosts. Nothing is read.

use super::address::{Address, Item};
use super::budget::{Budget, FigureWords, LegSamples, Legs};
use super::chrome::Stat;
use super::fanout::{Call, Fanout};
use super::fleet::{Capacity, Fleet, Host, State};
use super::hours::Hours;
use super::latency::Latency;
use super::peers::{Peer, Peers};
use super::terminal::{Callout, Console, RouteRow, RouteTable};
use super::tracks::{Run, Stage};
use super::traffic::TrafficWeek;

/// A repeatable 0..1 from two integers.
pub fn noise(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9e37_79b9) ^ b.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65_535.0
}

/// Roughly normal (the sum of four uniforms, centred): -1..1, most near 0.
fn bell(a: u32, b: u32) -> f32 {
    (0..4).map(|k| noise(a, b * 4 + k)).sum::<f32>() / 2.0 - 1.0
}

pub fn metrics(v: u32) -> Console {
    let spike_at = if v == 0 { 33 } else { 18 };
    let bars: Vec<f32> = (0..48)
        .map(|i| {
            let base = 1.05 + 0.32 * (i as f32 * 0.23 + v as f32).sin() + 0.18 * noise(i, v);
            if (spike_at..spike_at + 3).contains(&i) {
                base + 1.3 + 0.2 * noise(i, 9)
            } else {
                base
            }
        })
        .collect();
    let area: Vec<f32> = (0..9)
        .map(|i| 6800.0 + i as f32 * (380.0 + 90.0 * v as f32))
        .collect();
    let area_value = *area.last().unwrap_or(&0.0);
    Console {
        title: "Gateway".into(),
        status: "4 hosts up".into(),
        status_ok: true,
        windows: vec!["15M".into(), "1H".into(), "6H".into(), "24H".into()],
        window: 1,
        label: "Load · cores".into(),
        value: if v == 0 { 1.62 } else { 2.08 },
        decimals: 2,
        of: "/ 8".into(),
        bars,
        bars_top: 3.2,
        spike: Some((
            spike_at as usize,
            spike_at as usize + 2,
            Callout {
                title: if v == 0 { "SPIKE 14:41" } else { "SPIKE 09:12" }.into(),
                detail: "+1.4 load · TTS warm-up".into(),
            },
        )),
        threshold: Some(2.4),
        area_label: "Memory".into(),
        area_value,
        area_of: "/ 16384 MB".into(),
        area,
        area_range: (0.0, 16_384.0),
        limit: Some((14_000.0, "LIMIT 14000".into())),
        stats: vec![
            Stat::new("p50", if v == 0 { "1.12 s" } else { "1.21 s" }),
            Stat::new("p90", if v == 0 { "1.58 s" } else { "1.94 s" }),
            Stat::new("rejected", if v == 0 { "0.4%" } else { "2.1%" }).warn(v == 1),
        ],
    }
}

pub fn routes(v: u32) -> RouteTable {
    let rows: [(&str, f32, f32); 5] = [
        ("weather", 41.0, 640.0),
        ("lights", 33.0, 180.0),
        ("calendar", 12.0, 410.0),
        ("web_search", 6.0, if v == 0 { 2900.0 } else { 1900.0 }),
        ("speakers", 4.0, 95.0),
    ];
    let busiest = rows.iter().map(|r| r.1).fold(1.0_f32, f32::max);
    RouteTable {
        title: "Tools".into(),
        figure: "p50".into(),
        routes: rows
            .iter()
            .map(|(name, per_hour, ms)| {
                let rate = per_hour * if v == 0 { 1.0 } else { 1.3 };
                RouteRow {
                    name: (*name).into(),
                    rate: format!("{rate:.0}/h").into(),
                    time: super::budget::seconds(*ms).into(),
                    share: rate / (busiest * if v == 0 { 1.0 } else { 1.3 }),
                    slow: *ms > 1500.0,
                }
            })
            .collect(),
        toggles: vec![
            ("Say it when slow".into(), true),
            ("Panel card".into(), false),
            ("Notify phone".into(), true),
        ],
        note: Some(if v == 0 {
            "web_search over 1.5 s 3x today".into()
        } else {
            "web_search over 1.5 s once today".into()
        }),
    }
}

pub fn budget(v: u32) -> Budget {
    Budget {
        title: "Latency budget".into(),
        subtitle: "commit → first text · 60 turns".into(),
        leg: "commit to first text".into(),
        p50_ms: if v == 0 { 1120.0 } else { 940.0 },
        p90_ms: if v == 0 { 1580.0 } else { 1240.0 },
        p99_ms: Some(if v == 0 { 2210.0 } else { 1720.0 }),
        budget_ms: 1300.0,
        words: FigureWords::default(),
    }
}

pub fn legs(v: u32) -> Legs {
    let spec: [(&str, f32, f32, f32); 5] = [
        ("wake → commit", 260.0, 420.0, 0.22),
        ("commit → text", 1120.0, 1300.0, 0.25),
        ("text → audio", 210.0, 350.0, 0.3),
        ("tool round", 760.0, 900.0, 0.45),
        ("visual paint", 38.0, 80.0, 0.35),
    ];
    Legs {
        title: "Latency by leg".into(),
        subtitle: "48 turns per leg".into(),
        headline: if v == 0 { "1.18 s" } else { "1.03 s" }.into(),
        over_line: Some(
            if v == 0 {
                "1 of 5 legs over budget · p50 or p90"
            } else {
                "every leg within budget · p50 and p90"
            }
            .into(),
        ),
        delta: if v == 0 {
            "turn p50 · −0.21 s"
        } else {
            "turn p50 · −0.36 s"
        }
        .into(),
        legs: spec
            .iter()
            .enumerate()
            .map(|(i, (name, p50, budget, spread))| LegSamples {
                over: None,
                name: (*name).into(),
                samples_ms: (0..48)
                    .map(|k| {
                        let shift = if v == 0 { 1.0 } else { 0.86 };
                        let tail = if noise(k, i as u32 + 40) > 0.93 {
                            1.6
                        } else {
                            1.0
                        };
                        (p50 * shift * (1.0 + spread * bell(k, i as u32 + v * 7)) * tail).max(1.0)
                    })
                    .collect(),
                budget_ms: *budget,
            })
            .collect(),
        words: FigureWords::default(),
    }
}

pub fn run(v: u32) -> Run {
    let k = if v == 0 { 1.0 } else { 0.85 };
    let s = |a: f32, b: f32| (a * k, b * k);
    Run {
        title: "One turn".into(),
        subtitle: if v == 0 {
            "room 1 · \"what's the weather tomorrow\" · 4.2 s"
        } else {
            "room 2 · \"dim the lights\" · 3.6 s"
        }
        .into(),
        chips: vec!["host 1".into(), "v1".into()],
        stages: vec![
            Stage {
                name: "mic".into(),
                detail: "VAD".into(),
                spans_ms: vec![s(0.0, 1450.0)],
                muted: true,
            },
            Stage {
                name: "speech to text".into(),
                detail: "partials".into(),
                spans_ms: vec![s(180.0, 1500.0)],
                muted: false,
            },
            Stage {
                name: "decision".into(),
                detail: "is_command · 0.97".into(),
                spans_ms: vec![s(420.0, 760.0)],
                muted: false,
            },
            Stage {
                name: "brain".into(),
                detail: "first text 1.1 s".into(),
                spans_ms: vec![s(1500.0, 2600.0), s(3100.0, 3300.0)],
                muted: false,
            },
            Stage {
                name: "tools".into(),
                detail: "weather · 640 ms".into(),
                spans_ms: vec![s(2050.0, 2690.0)],
                muted: false,
            },
            Stage {
                name: "speech out".into(),
                detail: "first audio 2.8 s".into(),
                spans_ms: vec![s(2800.0, 4200.0)],
                muted: false,
            },
        ],
        length_ms: 4200.0 * k,
        playhead_ms: 2350.0 * k,
    }
}

pub fn week(v: u32) -> TrafficWeek {
    let counts: Vec<f32> = (0..7 * 24)
        .map(|i| {
            let (d, h) = (i / 24, (i % 24) as f32);
            let evening = (-((h - 19.0) / 2.6).powi(2)).exp();
            let morning = 0.7 * (-((h - 7.5) / 1.6).powi(2)).exp();
            let weekend = if d >= 5 { 0.7 } else { 1.0 };
            let late = if h < 6.0 { 0.05 } else { 1.0 };
            (14.0 * (evening + morning) * weekend * late * (0.75 + 0.5 * noise(i, v))).round()
        })
        .collect();
    let total: f32 = counts.iter().sum();
    TrafficWeek {
        title: "Turns".into(),
        span: "7d × 24h".into(),
        zone: "UTC".into(),
        total_label: "Turns this week".into(),
        total,
        change: if v == 0 {
            "+12% vs last week"
        } else {
            "+4% vs last week"
        }
        .into(),
        dates: if v == 0 {
            "NOV 2 — NOV 8"
        } else {
            "OCT 26 — NOV 1"
        }
        .into(),
        counts,
        days: ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"],
        stats: vec![
            Stat::new("peak / hour", "21"),
            Stat::new("median / hour", "4"),
            Stat::new("p90 turn", if v == 0 { "1.58 s" } else { "1.94 s" }).warn(v == 1),
        ],
    }
}

pub fn fleet(v: u32) -> Fleet {
    Fleet {
        title: "Fleet".into(),
        count: "4 hosts".into(),
        windows: vec!["1H".into(), "24H".into(), "7D".into()],
        window: 0,
        score: if v == 0 { 93.0 } else { 71.0 },
        caption: "composite · now".into(),
        capacity: vec![
            Capacity {
                label: "Load".into(),
                value: if v == 0 { "41%" } else { "68%" }.into(),
                share: if v == 0 { 0.41 } else { 0.68 },
                warn_from: Some(0.85),
            },
            Capacity {
                label: "Memory".into(),
                value: if v == 0 { "88%" } else { "93%" }.into(),
                share: if v == 0 { 0.88 } else { 0.93 },
                warn_from: Some(0.8),
            },
            Capacity {
                label: "Disk".into(),
                value: "34%".into(),
                share: 0.34,
                warn_from: Some(0.9),
            },
        ],
        hosts: vec![
            Host {
                name: "host 1".into(),
                detail: "gateway · 14 services".into(),
                state: State::Ok,
            },
            Host {
                name: "host 2".into(),
                detail: "headless · 3 services".into(),
                state: State::Ok,
            },
            Host {
                name: "host 3".into(),
                detail: "build host · probe 340 ms".into(),
                state: if v == 0 { State::Slow } else { State::Down },
            },
        ],
        updated: "updated 12 s ago".into(),
    }
}

pub fn fanout(v: u32) -> Fanout {
    let n = if v == 0 { 23 } else { 31 };
    let calls = (0..n)
        .map(|i| {
            let family = (noise(i, 3) * 4.0) as usize % 4;
            let slow = i % 7 == 3 + v || noise(i, 11 + v) > 0.94;
            let ms = 80.0 + 600.0 * noise(i, 5 + v).powi(2) + if slow { 1400.0 } else { 0.0 };
            Call {
                family,
                ms,
                loud: slow,
            }
        })
        .collect::<Vec<_>>();
    let loud = calls.iter().filter(|c| c.loud).count();
    Fanout {
        title: "Fan out".into(),
        subtitle: format!("one turn · {n} calls").into(),
        flag: Some(format!("{loud} slow").into()),
        calls,
        families: vec!["house".into(), "web".into(), "memory".into(), "screen".into()],
        headline: if v == 0 {
            "One turn became twenty-three calls"
        } else {
            "One turn became thirty-one calls"
        }
        .into(),
        detail: "Most close inside 300 ms. The slow ones are web reads; they hold the reply until the last returns."
            .into(),
        stats: vec![
            Stat::new("calls", n.to_string()),
            Stat::new("slow", loud.to_string()).warn(loud > 0),
            Stat::new("held open", if v == 0 { "2.1 s" } else { "2.6 s" }),
        ],
    }
}

/// Forty tool calls' timings, a bell-ish body with a slow tail (two in variant 1 past the limit).
pub fn latency(v: u32) -> Latency {
    let samples_ms = (0..40)
        .map(|i| {
            if (v == 0 && i == 31) || (v == 1 && (i == 7 || i == 29)) {
                1700.0 + 900.0 * noise(i, 71)
            } else {
                380.0 * (1.0 + 0.9 * bell(i, 70 + v)).max(0.08)
            }
        })
        .collect();
    Latency {
        title: "Tool latency".into(),
        subtitle: "the last 40 calls".into(),
        samples_ms,
        limit_ms: 1500.0,
        noun: "call".into(),
    }
}

/// A day of events per hour, a morning and an evening peak, errors in two hours.
pub fn hours(v: u32) -> Hours {
    let counts: Vec<u32> = (0..24u32)
        .map(|h| {
            let morning = (-((h as f32 - 8.0 - v as f32) / 2.2).powi(2)).exp();
            let evening = (-((h as f32 - 19.0) / 2.6).powi(2)).exp();
            (2.0 + 22.0 * morning + 30.0 * evening + 6.0 * noise(h, 80 + v)) as u32
        })
        .collect();
    let mut flagged = vec![0; 24];
    flagged[(5 + v as usize) % 24] = 1;
    flagged[21] = 2;
    Hours {
        title: "Events by hour".into(),
        subtitle: "last 24 h".into(),
        counts,
        flagged,
        noun: "event".into(),
        ago: "h ago".into(),
    }
}

/// Thirty settled turns' is-a-command scores, acted above about 0.5, two labeled wrong; variant 1 crosses.
pub fn address(v: u32) -> Address {
    let items = (0..30u32)
        .map(|i| {
            let score = noise(i, 90 + v);
            let acted = if v == 1 && (i == 4 || i == 17) {
                score < 0.5
            } else {
                score >= 0.5
            };
            Item {
                score,
                acted,
                flagged: i == 9 || i == 22,
            }
        })
        .collect();
    Address {
        title: "Addressed".into(),
        subtitle: "the last 30 settled turns".into(),
        items,
        yes: "acted".into(),
        no: "dropped".into(),
        score: "is a command".into(),
    }
}

/// Five hosts' probe times and loads, one silent; variant 1 has one slow.
pub fn peers(v: u32) -> Peers {
    let names = ["gateway", "host-a", "build-a", "build-b", "host-b"];
    let peers = (0..names.len() as u32)
        .map(|i| {
            let ms = match (i, v) {
                (4, _) => None,
                (3, 1) => Some(1860.0),
                _ => Some(12.0 + 340.0 * noise(i, 95 + v)),
            };
            Peer {
                name: names[i as usize].into(),
                ms,
                load: noise(i, 96),
            }
        })
        .collect();
    Peers {
        title: "Reach".into(),
        subtitle: "probe round trips".into(),
        peers,
        limit_ms: 1000.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_repeatable_and_in_range() {
        assert_eq!(noise(3, 4), noise(3, 4));
        assert!((0..500).all(|i| (0.0..=1.0).contains(&noise(i, 7))));
        assert!((0..500).all(|i| (-1.0..=1.0).contains(&bell(i, 2))));
    }

    #[test]
    fn the_variants_differ_where_the_cards_animate() {
        assert_ne!(metrics(0).value, metrics(1).value);
        assert_ne!(budget(0).p50_ms, budget(1).p50_ms);
        assert_ne!(fleet(0).score, fleet(1).score);
        assert_ne!(fanout(0).calls.len(), fanout(1).calls.len());
        assert_ne!(week(0).counts, week(1).counts);
        assert!(fanout(0).calls.iter().any(|c| c.loud));
    }
}
