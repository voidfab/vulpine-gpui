//! The tones a look colors (look.rs maps each): a change is good, bad or flat, and a state is one of six tones. The
//! drawer never names a color for data. Which change or state is which tone is the caller's to decide.

/// A change's tone: good, bad or flat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaTone {
    Good,
    Bad,
    Flat,
}

/// A state's tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateTone {
    Good,
    Warn,
    Bad,
    Quiet,
    Active,
    Pending,
}
