//! The seam's named controls (knobs), what can drive them (bindings to an analysis bus) and the phase defaults.
//!
//! Ported from thinking-orbs-mega's `src/seam/knobs.ts` (MIT, Fox9 / voidfab; see LICENSE-thinking-orbs-mega beside the
//! crate). Camera knobs (yaw rate, tilt, hitch) stay at the starting pose whatever the phase; every other knob is 0 to
//! 1, set by the phase defaults ([`Knobs::for_phase`]) or bound to a bus reading ([`Bindings::resolve`]).

use super::Phase;

/// Every knob of the field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs {
    /// A 0 to 1 stand-in for how hard the model is working; it feeds the rift and the rails.
    pub thinking: f32,
    /// The rift: the bone and void seam down the middle.
    pub rift: f32,
    /// The ghost knot, a fainter (3,5) knot inside the trefoil.
    pub ghost: f32,
    /// The loose threads around the knot.
    pub filaments: f32,
    pub mote_density: f32,
    pub mote_speed: f32,
    pub mote_duration: f32,
    /// 0 is no rail beside the knot, 1 is six.
    pub rail_threads: f32,
    /// How fast the rails crawl around the tube (not the motes' speed).
    pub rail_speed: f32,
    /// The inner lattice's slow swell.
    pub breath: f32,
    /// Brightness sliding along the knot.
    pub travel: f32,
    /// The knot's thickness.
    pub tube: f32,
    /// Everything inflating together.
    pub pulse: f32,
    /// A radial wave walking along the knot: the reply's loudness by default.
    pub wave: f32,
    pub yaw_rate: f32,
    pub tilt: f32,
    /// An instant reverse of the spin (off by default).
    pub hitch: f32,
}

/// One knob by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KnobId {
    YawRate,
    Tilt,
    Hitch,
    Thinking,
    Rift,
    Ghost,
    Filaments,
    MoteDensity,
    MoteSpeed,
    MoteDuration,
    RailThreads,
    RailSpeed,
    Breath,
    Travel,
    Tube,
    Pulse,
    Wave,
}

/// The groups a knob board lists them under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Camera,
    Layers,
    Motes,
    Rails,
    Motion,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Camera,
        Group::Layers,
        Group::Motes,
        Group::Rails,
        Group::Motion,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Group::Camera => "Camera",
            Group::Layers => "Layers",
            Group::Motes => "Motes",
            Group::Rails => "Rails",
            Group::Motion => "Motion",
        }
    }
}

impl KnobId {
    /// Every knob, in the board's order.
    pub const ALL: [KnobId; 17] = [
        KnobId::YawRate,
        KnobId::Tilt,
        KnobId::Hitch,
        KnobId::Thinking,
        KnobId::Rift,
        KnobId::Ghost,
        KnobId::Filaments,
        KnobId::MoteDensity,
        KnobId::MoteSpeed,
        KnobId::MoteDuration,
        KnobId::RailThreads,
        KnobId::RailSpeed,
        KnobId::Breath,
        KnobId::Travel,
        KnobId::Tube,
        KnobId::Pulse,
        KnobId::Wave,
    ];

    /// Its words on a board.
    pub fn label(self) -> &'static str {
        match self {
            KnobId::YawRate => "yaw rate",
            KnobId::Tilt => "tilt",
            KnobId::Hitch => "hitch",
            KnobId::Thinking => "thinking",
            KnobId::Rift => "rift",
            KnobId::Ghost => "ghost knot",
            KnobId::Filaments => "filaments",
            KnobId::MoteDensity => "mote density",
            KnobId::MoteSpeed => "mote speed",
            KnobId::MoteDuration => "mote duration",
            KnobId::RailThreads => "rail threads",
            KnobId::RailSpeed => "rail speed",
            KnobId::Breath => "breath",
            KnobId::Travel => "travel",
            KnobId::Tube => "tube",
            KnobId::Pulse => "pulse",
            KnobId::Wave => "wave",
        }
    }

    pub fn group(self) -> Group {
        match self {
            KnobId::YawRate | KnobId::Tilt | KnobId::Hitch => Group::Camera,
            KnobId::Thinking | KnobId::Rift | KnobId::Ghost | KnobId::Filaments => Group::Layers,
            KnobId::MoteDensity | KnobId::MoteSpeed | KnobId::MoteDuration => Group::Motes,
            KnobId::RailThreads | KnobId::RailSpeed => Group::Rails,
            KnobId::Breath | KnobId::Travel | KnobId::Tube | KnobId::Pulse | KnobId::Wave => {
                Group::Motion
            }
        }
    }

    /// Its range: (lowest, highest, a slider's step).
    pub fn range(self) -> (f32, f32, f32) {
        match self {
            KnobId::YawRate => (0.0, 0.4, 0.005),
            KnobId::Tilt => (0.2, 1.2, 0.01),
            _ => (0.0, 1.0, 0.01),
        }
    }

    /// `value` held in range (not a number is the lowest).
    pub fn clamp(self, value: f32) -> f32 {
        let (lo, hi, _) = self.range();
        clamp(value, lo, hi)
    }
}

/// The starting pose of the camera, which no phase moves: (yaw rate, tilt, hitch).
pub const LOCKED_CAMERA: (f32, f32, f32) = (0.11, 0.72, 0.0);

impl Default for Knobs {
    fn default() -> Self {
        Knobs {
            thinking: 0.0,
            rift: 0.0,
            ghost: 0.0,
            filaments: 0.16,
            mote_density: 0.08,
            mote_speed: 0.35,
            mote_duration: 0.45,
            rail_threads: 0.0,
            rail_speed: 0.0,
            breath: 0.16,
            travel: 0.12,
            tube: 0.34,
            pulse: 0.0,
            wave: 0.0,
            yaw_rate: LOCKED_CAMERA.0,
            tilt: LOCKED_CAMERA.1,
            hitch: LOCKED_CAMERA.2,
        }
    }
}

impl Knobs {
    /// The knobs a phase sets, at the voice's `input` and the reply's `output` level (0 to 1).
    pub fn for_phase(phase: Phase, input: f32, output: f32) -> Knobs {
        let base = Knobs::default();
        match phase {
            Phase::Idle => base,
            Phase::Listening => Knobs {
                filaments: 0.14,
                mote_density: 0.12 + input * 0.55,
                mote_speed: 0.3 + input * 0.4,
                mote_duration: 0.4,
                breath: 0.2 + input * 0.35,
                travel: 0.08,
                wave: output,
                ..base
            },
            Phase::Thinking => {
                let thinking = 0.8;
                Knobs {
                    thinking,
                    rift: thinking,
                    ghost: thinking * 0.7,
                    filaments: 0.22 + thinking * 0.35,
                    mote_density: 0.18,
                    mote_speed: 0.28,
                    mote_duration: 0.55,
                    rail_threads: thinking,
                    rail_speed: thinking * 0.75,
                    breath: 0.18,
                    travel: 0.16,
                    wave: output,
                    ..base
                }
            }
            Phase::Speaking => Knobs {
                filaments: 0.18,
                mote_density: 0.08 + output * 0.22,
                mote_speed: 0.3 + output * 0.35,
                mote_duration: 0.4,
                breath: 0.12,
                travel: 0.12,
                wave: output,
                ..base
            },
        }
    }

    pub fn get(&self, knob: KnobId) -> f32 {
        match knob {
            KnobId::YawRate => self.yaw_rate,
            KnobId::Tilt => self.tilt,
            KnobId::Hitch => self.hitch,
            KnobId::Thinking => self.thinking,
            KnobId::Rift => self.rift,
            KnobId::Ghost => self.ghost,
            KnobId::Filaments => self.filaments,
            KnobId::MoteDensity => self.mote_density,
            KnobId::MoteSpeed => self.mote_speed,
            KnobId::MoteDuration => self.mote_duration,
            KnobId::RailThreads => self.rail_threads,
            KnobId::RailSpeed => self.rail_speed,
            KnobId::Breath => self.breath,
            KnobId::Travel => self.travel,
            KnobId::Tube => self.tube,
            KnobId::Pulse => self.pulse,
            KnobId::Wave => self.wave,
        }
    }

    /// Sets `knob`, held in its range.
    pub fn set(&mut self, knob: KnobId, value: f32) {
        let v = knob.clamp(value);
        let slot = match knob {
            KnobId::YawRate => &mut self.yaw_rate,
            KnobId::Tilt => &mut self.tilt,
            KnobId::Hitch => &mut self.hitch,
            KnobId::Thinking => &mut self.thinking,
            KnobId::Rift => &mut self.rift,
            KnobId::Ghost => &mut self.ghost,
            KnobId::Filaments => &mut self.filaments,
            KnobId::MoteDensity => &mut self.mote_density,
            KnobId::MoteSpeed => &mut self.mote_speed,
            KnobId::MoteDuration => &mut self.mote_duration,
            KnobId::RailThreads => &mut self.rail_threads,
            KnobId::RailSpeed => &mut self.rail_speed,
            KnobId::Breath => &mut self.breath,
            KnobId::Travel => &mut self.travel,
            KnobId::Tube => &mut self.tube,
            KnobId::Pulse => &mut self.pulse,
            KnobId::Wave => &mut self.wave,
        };
        *slot = v;
    }
}

/// How many rails run beside the knot for a `rail threads` knob (0 to 6).
pub fn rail_count(threads: f32) -> usize {
    if !threads.is_finite() || threads <= 0.02 {
        return 0;
    }
    (threads * 6.0).round().clamp(0.0, 6.0) as usize
}

/// One bus's analysis: the readings a knob can be bound to, each 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bus {
    /// Smoothed energy.
    pub rms: f32,
    /// The crest.
    pub peak: f32,
    /// Loudness over a noise floor: someone is talking.
    pub vad: f32,
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    /// Spectral flux: syllables and hits.
    pub onset: f32,
    /// The spectrum's brightness.
    pub centroid: f32,
}

/// One reading of a bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reading {
    Rms,
    Peak,
    Vad,
    Bass,
    Mid,
    High,
    Onset,
    Centroid,
}

impl Reading {
    pub const ALL: [Reading; 8] = [
        Reading::Rms,
        Reading::Peak,
        Reading::Vad,
        Reading::Bass,
        Reading::Mid,
        Reading::High,
        Reading::Onset,
        Reading::Centroid,
    ];

    pub fn of(self, bus: &Bus) -> f32 {
        match self {
            Reading::Rms => bus.rms,
            Reading::Peak => bus.peak,
            Reading::Vad => bus.vad,
            Reading::Bass => bus.bass,
            Reading::Mid => bus.mid,
            Reading::High => bus.high,
            Reading::Onset => bus.onset,
            Reading::Centroid => bus.centroid,
        }
    }

    /// Its words (a board's).
    pub fn word(self) -> &'static str {
        match self {
            Reading::Rms => "loudness",
            Reading::Peak => "peaks",
            Reading::Vad => "speech",
            Reading::Bass => "low tones",
            Reading::Mid => "middle tones",
            Reading::High => "high tones",
            Reading::Onset => "syllables",
            Reading::Centroid => "brightness",
        }
    }
}

/// What drives a bound knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The thinking knob's own value.
    Thinking,
    /// A reading of the voice coming in (the microphone, speech to text).
    In(Reading),
    /// A reading of the reply going out (text to speech, the speakers).
    Out(Reading),
}

impl Source {
    /// Its value now, 0 to 1.
    pub fn read(self, thinking: f32, input: &Bus, output: &Bus) -> f32 {
        let v = match self {
            Source::Thinking => thinking,
            Source::In(r) => r.of(input),
            Source::Out(r) => r.of(output),
        };
        clamp(v, 0.0, 1.0)
    }

    /// Its words: "the reply's loudness", "your voice's syllables", "the model's work".
    pub fn words(self) -> String {
        match self {
            Source::Thinking => "the brain's work".into(),
            Source::In(r) => format!("your voice's {}", r.word()),
            Source::Out(r) => format!("the reply's {}", r.word()),
        }
    }
}

/// Knobs bound to sources (a knob not listed keeps its own value).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings(Vec<(KnobId, Source)>);

impl Bindings {
    /// None bound.
    pub fn none() -> Bindings {
        Bindings(Vec::new())
    }

    /// The bindings the field starts with: the wave follows the reply's loudness, the rails the model's work.
    pub fn auto() -> Bindings {
        Bindings::none()
            .bind(KnobId::RailThreads, Source::Thinking)
            .bind(KnobId::RailSpeed, Source::Thinking)
            .bind(KnobId::Wave, Source::Out(Reading::Rms))
    }

    /// `knob` bound to `source` (replacing an earlier binding of it).
    pub fn bind(mut self, knob: KnobId, source: Source) -> Bindings {
        self.0.retain(|(k, _)| *k != knob);
        self.0.push((knob, source));
        self.0.sort_by_key(|(k, _)| *k);
        self
    }

    /// `knob` back to its own value.
    pub fn unbind(mut self, knob: KnobId) -> Bindings {
        self.0.retain(|(k, _)| *k != knob);
        self
    }

    pub fn source(&self, knob: KnobId) -> Option<Source> {
        self.0.iter().find(|(k, _)| *k == knob).map(|(_, s)| *s)
    }

    pub fn iter(&self) -> impl Iterator<Item = (KnobId, Source)> + '_ {
        self.0.iter().copied()
    }

    /// `manual` with every bound knob read from its source.
    pub fn resolve(&self, manual: &Knobs, input: &Bus, output: &Bus) -> Knobs {
        let mut next = *manual;
        for (knob, source) in self.iter() {
            next.set(knob, source.read(manual.thinking, input, output));
        }
        next
    }
}

fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if !v.is_finite() {
        return lo;
    }
    v.clamp(lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phase_never_moves_the_camera() {
        for phase in Phase::ALL {
            let k = Knobs::for_phase(phase, 0.9, 0.9);
            assert_eq!((k.yaw_rate, k.tilt, k.hitch), LOCKED_CAMERA, "{phase:?}");
        }
    }

    #[test]
    fn thinking_raises_the_rift_and_the_rails_and_speaking_the_wave() {
        let think = Knobs::for_phase(Phase::Thinking, 0.0, 0.0);
        assert!((think.rift - 0.8).abs() < 1e-6 && rail_count(think.rail_threads) == 5);
        let idle = Knobs::for_phase(Phase::Idle, 0.0, 0.0);
        assert_eq!((idle.rift, rail_count(idle.rail_threads)), (0.0, 0));
        assert!((Knobs::for_phase(Phase::Speaking, 0.0, 0.6).wave - 0.6).abs() < 1e-6);
        let loud = Knobs::for_phase(Phase::Listening, 1.0, 0.0);
        assert!(loud.mote_density > Knobs::for_phase(Phase::Listening, 0.0, 0.0).mote_density);
    }

    #[test]
    fn a_knob_is_held_in_its_range() {
        let mut k = Knobs::default();
        k.set(KnobId::YawRate, 9.0);
        k.set(KnobId::Tilt, -1.0);
        k.set(KnobId::Rift, f32::NAN);
        assert_eq!((k.yaw_rate, k.tilt, k.rift), (0.4, 0.2, 0.0));
        for knob in KnobId::ALL {
            k.set(knob, 0.5);
            assert_eq!(k.get(knob), knob.clamp(0.5), "{knob:?}");
        }
    }

    #[test]
    fn rails_are_counted_from_the_threads_knob() {
        assert_eq!(rail_count(0.0), 0);
        assert_eq!(rail_count(0.02), 0);
        assert_eq!(rail_count(0.5), 3);
        assert_eq!(rail_count(1.0), 6);
        assert_eq!(rail_count(f32::INFINITY), 0);
    }

    #[test]
    fn a_bound_knob_reads_its_bus_and_the_rest_keep_their_value() {
        let manual = Knobs {
            thinking: 0.4,
            ..Knobs::default()
        };
        let out = Bus {
            rms: 0.7,
            ..Bus::default()
        };
        let input = Bus {
            onset: 2.0,
            ..Bus::default()
        };
        let b = Bindings::auto().bind(KnobId::Pulse, Source::In(Reading::Onset));
        let k = b.resolve(&manual, &input, &out);
        assert!((k.wave - 0.7).abs() < 1e-6);
        assert!((k.rail_threads - 0.4).abs() < 1e-6 && (k.rail_speed - 0.4).abs() < 1e-6);
        assert_eq!(k.pulse, 1.0, "a reading over 1 is held at 1");
        assert_eq!(k.breath, manual.breath);
        assert_eq!(b.clone().unbind(KnobId::Wave).source(KnobId::Wave), None);
        assert_eq!(b.source(KnobId::Wave), Some(Source::Out(Reading::Rms)));
        assert_eq!(Source::Out(Reading::Rms).words(), "the reply's loudness");
    }

    #[test]
    fn every_knob_has_one_group_and_the_groups_cover_them_all() {
        let counted: usize = Group::ALL
            .iter()
            .map(|g| KnobId::ALL.iter().filter(|k| k.group() == *g).count())
            .sum();
        assert_eq!(counted, KnobId::ALL.len());
    }
}
