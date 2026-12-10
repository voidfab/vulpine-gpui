//! The gaze split ("Gaze"): one aim, shared out over the spine, the chest, the neck, the head and the eyes, so a glance
//! is the eyes first and a turn the whole upper body.
//!
//! The numbers are bevy_vrm1's body tracking defaults (https://github.com/not-elm/bevy_vrm1 at commit 380076d13b,
//! MIT OR Apache-2.0, `src/vrm/body_tracking.rs`):
//! four bone weights that sum to 1 (head .40, neck .25, chest .20, spine .15), a yaw and a pitch limit per bone (the
//! chest and spine only turn), an input smoothing of 10 a second and an output smoothing of 25. The eyes are this
//! contract's: they aim at the raw target at once and take what the smoothed body has not turned yet, within their
//! reach, so the eyes lead and the head catches up (the eyes then re-center).
//!
//! Angles are degrees in the character's frame: yaw positive toward the character's left (+X, the viewer's right when
//! it faces the camera), pitch positive up. A [`GazePick`] comes from avatar-action.v1's `focus` targets.

/// The bones the body's share goes to, root first.
pub const BODY: [&str; 4] = ["spine", "chest", "neck", "head"];

/// How the gaze is shared out.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Share {
    /// Each bone's share of the smoothed aim, in [`BODY`] order.
    pub weights: [f32; 4],
    /// Each bone's yaw limit, degrees.
    pub yaw_max: [f32; 4],
    /// Each bone's pitch limit, degrees (0: the bone only turns).
    pub pitch_max: [f32; 4],
    /// The eyes' reach, degrees (yaw, pitch).
    pub eyes_max: (f32, f32),
    /// How fast the body's aim follows the target, a second (exponential; 0: at once).
    pub smoothing: f32,
    /// How fast each bone follows its share, a second (damps a jump; 0: at once).
    pub output_smoothing: f32,
}

/// The contract's split.
pub const SPLIT: Share = Share {
    weights: [0.15, 0.20, 0.25, 0.40],
    yaw_max: [15.0, 20.0, 25.0, 40.0],
    pitch_max: [0.0, 0.0, 20.0, 30.0],
    eyes_max: (12.0, 10.0),
    smoothing: 10.0,
    output_smoothing: 25.0,
};

/// How far a `focus` target is from straight ahead, degrees.
pub const AWAY_YAW_DEG: f32 = 30.0;
/// How far `up` and `down` look, degrees.
pub const UP_DOWN_PITCH_DEG: f32 = 18.0;
/// The yaw a `point` at x = ±1 asks for, degrees (the rig's frame edge).
pub const POINT_YAW_DEG: f32 = 45.0;
/// The pitch a `point` at y = ±1 asks for, degrees.
pub const POINT_PITCH_DEG: f32 = 30.0;
/// Within this many degrees an angle is at its target (and snaps to it).
const SNAP_DEG: f32 = 0.02;

/// Where to look: avatar-action.v1's `focus` targets.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum GazePick {
    /// At the person (straight ahead).
    User,
    /// Aside (toward the character's left: thinking, avoiding).
    Away,
    Down,
    Up,
    /// A point in the rig's frame, each axis `-1..=1` (0, 0 the center; x right, y up).
    Point {
        x: f32,
        y: f32,
    },
}

impl GazePick {
    /// The pick for a `focus` frame's target word and point (`None` for a word the contract does not have, or a
    /// `point` without both axes in `-1..=1`).
    pub fn from_focus(target: &str, x: Option<f32>, y: Option<f32>) -> Option<GazePick> {
        match target {
            "user" => Some(GazePick::User),
            "away" => Some(GazePick::Away),
            "down" => Some(GazePick::Down),
            "up" => Some(GazePick::Up),
            "point" => match (x, y) {
                (Some(x), Some(y)) if (-1.0..=1.0).contains(&x) && (-1.0..=1.0).contains(&y) => {
                    Some(GazePick::Point { x, y })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The aim, degrees (yaw, pitch).
    pub fn angles(self) -> (f32, f32) {
        match self {
            GazePick::User => (0.0, 0.0),
            GazePick::Away => (AWAY_YAW_DEG, -4.0),
            GazePick::Down => (0.0, -UP_DOWN_PITCH_DEG),
            GazePick::Up => (0.0, UP_DOWN_PITCH_DEG),
            GazePick::Point { x, y } => (
                x.clamp(-1.0, 1.0) * POINT_YAW_DEG,
                y.clamp(-1.0, 1.0) * POINT_PITCH_DEG,
            ),
        }
    }
}

/// A frame's gaze, degrees (yaw, pitch): each body bone's turn and the eyes'.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GazePose {
    /// In [`BODY`] order.
    pub body: [(f32, f32); 4],
    pub eyes: (f32, f32),
}

impl GazePose {
    /// The head's turn, as the whole chain turns it (the spine, chest and neck under it add up).
    pub fn head_total(&self) -> (f32, f32) {
        self.body
            .iter()
            .fold((0.0, 0.0), |(y, p), (by, bp)| (y + by, p + bp))
    }

    /// Where the eyes end up looking: the body's whole turn and the eyes' own.
    pub fn aim(&self) -> (f32, f32) {
        let (y, p) = self.head_total();
        (y + self.eyes.0, p + self.eyes.1)
    }
}

/// The gaze as it moves.
#[derive(Clone, Debug)]
pub struct Gaze {
    pub split: Share,
    target: (f32, f32),
    smoothed: (f32, f32),
    out: [(f32, f32); 4],
}

impl Default for Gaze {
    fn default() -> Gaze {
        Gaze {
            split: SPLIT,
            target: (0.0, 0.0),
            smoothed: (0.0, 0.0),
            out: [(0.0, 0.0); 4],
        }
    }
}

/// `x` moved toward `to` by the share an exponential at `speed` a second covers in `dt` (at once when `speed` is 0),
/// snapped within [`SNAP_DEG`]; and whether it still moves.
fn follow(x: &mut f32, to: f32, speed: f32, dt: f32) -> bool {
    let k = if speed <= 0.0 {
        1.0
    } else {
        1.0 - (-speed * dt).exp()
    };
    *x += (to - *x) * k;
    if (to - *x).abs() <= SNAP_DEG {
        *x = to;
        false
    } else {
        true
    }
}

impl Gaze {
    /// Aims at `pick` (the body follows on the next steps; the eyes at once).
    pub fn aim(&mut self, pick: GazePick) {
        self.target = pick.angles();
    }

    /// The aim, degrees.
    pub fn target(&self) -> (f32, f32) {
        self.target
    }

    /// Steps `dt` seconds; whether a bone still moves.
    pub fn step(&mut self, dt: f32) -> bool {
        let s = self.split;
        let mut moving = follow(&mut self.smoothed.0, self.target.0, s.smoothing, dt);
        moving |= follow(&mut self.smoothed.1, self.target.1, s.smoothing, dt);
        for (i, out) in self.out.iter_mut().enumerate() {
            let yaw = (self.smoothed.0 * s.weights[i]).clamp(-s.yaw_max[i], s.yaw_max[i]);
            let pitch = (self.smoothed.1 * s.weights[i]).clamp(-s.pitch_max[i], s.pitch_max[i]);
            moving |= follow(&mut out.0, yaw, s.output_smoothing, dt);
            moving |= follow(&mut out.1, pitch, s.output_smoothing, dt);
        }
        moving
    }

    /// The frame's gaze: the body as smoothed; the eyes on what the body has not turned yet, within their reach.
    pub fn pose(&self) -> GazePose {
        let mut pose = GazePose {
            body: self.out,
            eyes: (0.0, 0.0),
        };
        let (y, p) = pose.head_total();
        let (ey, ep) = self.split.eyes_max;
        pose.eyes = (
            (self.target.0 - y).clamp(-ey, ey),
            (self.target.1 - p).clamp(-ep, ep),
        );
        pose
    }
}
