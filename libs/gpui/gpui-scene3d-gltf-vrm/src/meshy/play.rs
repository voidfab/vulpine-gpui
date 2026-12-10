//! Playing a model's own clips: the clock ([`Player`]) and the posed vertices ([`Animator`]). A clip that is not
//! playing costs nothing: the scene draws its pose once and rests.

use vulpine_gpui_scene3d::anim::{Pose, Rig};

/// How the selected clip plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Playback {
    /// Plays through once, then holds its last pose and rests ([`Playback::Paused`] after).
    #[default]
    Once,
    /// Plays round and round until paused (a frame every display refresh).
    Loop,
    /// Holds the current pose: 0 frames.
    Paused,
}

impl Playback {
    pub(super) fn from_u8(v: u8) -> Playback {
        match v {
            1 => Playback::Loop,
            2 => Playback::Paused,
            _ => Playback::Once,
        }
    }

    pub(super) fn to_u8(self) -> u8 {
        match self {
            Playback::Once => 0,
            Playback::Loop => 1,
            Playback::Paused => 2,
        }
    }
}

/// Where a step left the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The clip time to pose, seconds.
    pub t: f32,
    /// Whether the next display frame moves it (the scene asks for another frame).
    pub moving: bool,
    /// A [`Playback::Once`] that reached its end on this step.
    pub finished: bool,
}

/// A clip's clock on the scene's time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    /// When clip time 0 was, on the scene's clock, while playing.
    start: Option<f64>,
    /// The clip time last posed.
    at: f32,
}

impl Player {
    /// Back to the clip's start (a new clip, a new model).
    pub fn reset(&mut self) {
        *self = Player::default();
    }

    /// The clip time at `now` under `playback`. `restart` is a fresh play command: a clip at its end starts over.
    pub fn step(&mut self, now: f64, playback: Playback, restart: bool, duration: f32) -> Step {
        let duration = duration.max(0.0);
        if restart {
            self.start = None;
            if self.at >= duration {
                self.at = 0.0;
            }
        }
        let still = |at: f32| Step {
            t: at,
            moving: false,
            finished: false,
        };
        if playback == Playback::Paused || duration <= 0.0 {
            self.start = None;
            return still(self.at);
        }
        if playback == Playback::Once && self.start.is_none() && self.at >= duration {
            return still(duration);
        }
        let start = *self.start.get_or_insert(now - f64::from(self.at));
        let mut t = (now - start).max(0.0) as f32;
        if playback == Playback::Loop {
            t = t.rem_euclid(duration);
        } else if t >= duration {
            self.at = duration;
            self.start = None;
            return Step {
                t: duration,
                moving: false,
                finished: true,
            };
        }
        self.at = t;
        Step {
            t,
            moving: true,
            finished: false,
        }
    }
}

/// A rig and where its deforms sit in the model's vertex array (`[position, normal, uv]`, 8 floats each).
#[derive(Debug)]
pub struct Animator {
    rig: Rig,
    /// Each deform's index and its first vertex in the array.
    ranges: Vec<(usize, usize)>,
    pose: Pose,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl Animator {
    pub fn new(rig: Rig, ranges: Vec<(usize, usize)>) -> Animator {
        Animator {
            rig,
            ranges,
            pose: Pose::default(),
            positions: Vec::new(),
            normals: Vec::new(),
        }
    }

    pub fn rig(&self) -> &Rig {
        &self.rig
    }

    /// Poses `clip` at its time (`None`: the rest pose) and writes every deform's positions and normals into
    /// `vertices`, leaving the UVs.
    pub fn write(&mut self, clip: Option<(usize, f32)>, vertices: &mut [[f32; 8]]) {
        self.rig.pose(clip, &mut self.pose);
        for &(deform, base) in &self.ranges {
            self.rig
                .deform(&self.pose, deform, &mut self.positions, &mut self.normals);
            for ((v, p), n) in vertices[base..]
                .iter_mut()
                .zip(&self.positions)
                .zip(&self.normals)
            {
                v[..3].copy_from_slice(p);
                v[3..6].copy_from_slice(n);
            }
        }
    }
}
