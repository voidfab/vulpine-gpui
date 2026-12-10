//! 12-bit pitch-class scale masks and scale-degree arithmetic.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PitchSet(pub u16);

impl PitchSet {
    pub const CHROMATIC: Self = Self(0b1111_1111_1111);
    pub const MAJOR: Self = Self(0b1010_1011_0101);
    pub const NATURAL_MINOR: Self = Self(0b0101_1010_1101);
    pub const DORIAN: Self = Self(0b0110_1010_1101);
    pub const PHRYGIAN: Self = Self(0b0101_1010_1011);
    pub const LYDIAN: Self = Self(0b1010_1101_0101);
    pub const MIXOLYDIAN: Self = Self(0b0110_1011_0101);
    pub const LOCRIAN: Self = Self(0b0101_0110_1011);
    pub const HARMONIC_MINOR: Self = Self(0b1001_1010_1101);
    pub const MELODIC_MINOR: Self = Self(0b1010_1010_1101);
    pub const PENTATONIC_MAJOR: Self = Self(0b0010_1001_0101);
    pub const PENTATONIC_MINOR: Self = Self(0b0100_1010_1001);
    pub const WHOLE_TONE: Self = Self(0b0101_0101_0101);
    pub const HIRAJOSHI: Self = Self(0b0001_1000_1101);

    pub const ALL_NAMED: [(&'static str, Self); 14] = [
        ("major", Self::MAJOR),
        ("natural_minor", Self::NATURAL_MINOR),
        ("dorian", Self::DORIAN),
        ("phrygian", Self::PHRYGIAN),
        ("lydian", Self::LYDIAN),
        ("mixolydian", Self::MIXOLYDIAN),
        ("locrian", Self::LOCRIAN),
        ("harmonic_minor", Self::HARMONIC_MINOR),
        ("melodic_minor", Self::MELODIC_MINOR),
        ("pentatonic_major", Self::PENTATONIC_MAJOR),
        ("pentatonic_minor", Self::PENTATONIC_MINOR),
        ("whole_tone", Self::WHOLE_TONE),
        ("hirajoshi", Self::HIRAJOSHI),
        ("chromatic", Self::CHROMATIC),
    ];

    pub const fn mask(self) -> u16 {
        self.0 & 0x0fff
    }

    pub const fn from_mask(mask: u16) -> Self {
        Self(mask & 0x0fff)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL_NAMED
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
    }

    pub fn name(self) -> Option<&'static str> {
        let m = self.mask();
        Self::ALL_NAMED
            .iter()
            .find(|(_, s)| s.mask() == m)
            .map(|(n, _)| *n)
    }

    /// Returns true if `midi` (relative to pitch class 0) lies in this scale mask.
    pub const fn contains(self, midi: i32) -> bool {
        let pc = midi.rem_euclid(12) as u16;
        ((self.0 & 0x0fff) & (1u16 << pc)) != 0
    }

    /// Returns true if `midi` lies in this scale rooted at `root`.
    pub const fn contains_in_key(self, root: i32, midi: i32) -> bool {
        self.contains(midi - root)
    }

    /// Rotates the 12-bit mask to be rooted at `root` (so `transposed(root).contains(m) == contains_in_key(root, m)`).
    pub const fn transposed(self, root: i32) -> Self {
        let m = self.0 & 0x0fff;
        let shift = root.rem_euclid(12) as u32;
        if shift == 0 {
            return Self(m);
        }
        let rotated = ((m << shift) | (m >> (12 - shift))) & 0x0fff;
        Self(rotated)
    }

    pub fn intervals(self) -> Vec<i32> {
        let m = self.mask();
        (0..12).filter(|&pc| (m & (1u16 << pc)) != 0).collect()
    }

    pub const fn degree_count(self) -> usize {
        self.mask().count_ones() as usize
    }

    /// Maps a signed scale degree (`0` = `root`) to its MIDI note in this scale.
    pub fn degree_midi(self, root: i32, degree: i32) -> i32 {
        let ivs = self.intervals();
        if ivs.is_empty() {
            return root;
        }
        let len = ivs.len() as i32;
        let oct = degree.div_euclid(len);
        let idx = degree.rem_euclid(len) as usize;
        root + oct * 12 + ivs[idx]
    }

    /// Snaps `midi` to the nearest MIDI note belonging to `self` rooted at `root`.
    pub fn quantize(self, midi: i32, root: i32) -> i32 {
        if self.mask() == 0 {
            return root;
        }
        if self.contains_in_key(root, midi) {
            return midi;
        }
        for delta in 1..=6 {
            if self.contains_in_key(root, midi - delta) {
                return midi - delta;
            }
            if self.contains_in_key(root, midi + delta) {
                return midi + delta;
            }
        }
        root
    }

    /// Returns true if the chord built on `degree` has a minor third (3 semitones) in this scale.
    pub fn degree_is_minor(self, degree: i32) -> bool {
        let r = self.degree_midi(0, degree);
        let third = self.degree_midi(0, degree + 2) - r;
        third == 3
    }
}
