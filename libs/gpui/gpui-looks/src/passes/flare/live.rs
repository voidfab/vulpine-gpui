//! A flare for a light that moves: the bake off the caller's thread, so a pointer can carry the source and no frame
//! waits for a bake.
//!
//! - [`Baker`]: one worker thread that bakes what it is asked ([`Ask`]) with [`super::mesh::bake_mesh`]. The newest ask
//!   wins: an ask that arrives while a bake runs replaces any ask still waiting, so the worker never falls behind the
//!   hand by more than one bake. The worker sleeps on a condition variable between asks: at rest it wakes nothing
//!   (0 frames, 0 wakeups). [`Baker::inline`] has no thread and bakes inside [`Baker::ask`], for a capture or a test
//!   that must draw the same frames every run.
//! - [`Follow`]: the policy for a hand. While the light moves each new place is baked coarse ([`Quality::COARSE`]); once
//!   the place stops changing the same place is baked fine ([`Quality::FINE`]) and the follow is [`Follow::settled`].
//!   A host draws whatever [`Follow::poll`] hands it, newest last, and asks for frames only until it is settled.
//!
//! No GPUI type and no GPU type: the sprite is CPU data, a host puts it on screen ([`super::pass::FlarePass`]).

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Instant;

use super::mesh::{bake_mesh, MeshOptions};
use super::{FlareSprite, Iris, Lens};

/// How a bake samples and how large its sprite is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// The sprite's side, pixels.
    pub px: u32,
    pub opts: MeshOptions,
}

impl Quality {
    /// While the light moves: a small grid into a small sprite with its edges left as the grid cuts them (a moving
    /// ghost's rim is not looked at). A bake of the three lenses here took 7 to 26 ms on a MacBook Pro, the most for
    /// the lens with the most surfaces, and several times that on a busy laptop: the picture then trails the hand by
    /// about one bake, and no frame waits for it.
    pub const COARSE: Quality = Quality {
        px: 256,
        opts: MeshOptions {
            grid: 24,
            sensor_half: 18.0,
            gain: 10_000.0,
            soften: 2,
            iris: Iris::ROUND,
            edge: 1,
            widest: f32::INFINITY,
        },
    };
    /// At rest: a finer grid whose edge cells are cut four ways again, into a sprite twice the side: a ghost's rim is
    /// a line.
    pub const FINE: Quality = Quality {
        px: 512,
        opts: MeshOptions {
            grid: 64,
            sensor_half: 18.0,
            gain: 10_000.0,
            soften: 1,
            iris: Iris::ROUND,
            edge: 4,
            widest: f32::INFINITY,
        },
    };

    /// This quality with only the ghosts under `widest` of the sprite kept ([`MeshOptions::widest`]).
    pub fn with_widest(mut self, widest: f32) -> Quality {
        self.opts.widest = widest;
        self
    }

    /// This quality through `iris`.
    pub fn with_iris(mut self, iris: Iris) -> Quality {
        self.opts.iris = iris;
        self
    }
}

/// One bake asked of a [`Baker`].
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub lens: Arc<Lens>,
    /// The source's angles off the axis, radians, across and up.
    pub src_dir: [f32; 2],
    pub quality: Quality,
}

/// A finished bake.
#[derive(Clone, Debug, PartialEq)]
pub struct Baked {
    pub ask: Ask,
    pub sprite: FlareSprite,
    /// The level 99 in 100 of the sprite's lit channel values lie under (0 for a dark sprite): what an exposure is set
    /// from, worked out on the worker so the caller's thread never sorts a sprite.
    pub p99: f32,
    /// How long the bake took, milliseconds.
    pub ms: f32,
}

/// The level `share` (0..1) of a sprite's lit channel values lie under; 0 when nothing is lit.
pub fn percentile(sprite: &FlareSprite, share: f32) -> f32 {
    let mut lit: Vec<f32> = sprite
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]].map(super::f16_to_f32))
        .filter(|v| *v > 0.0)
        .collect();
    if lit.is_empty() {
        return 0.0;
    }
    let at = ((lit.len() - 1) as f32 * share.clamp(0.0, 1.0)) as usize;
    *lit.select_nth_unstable_by(at, f32::total_cmp).1
}

fn bake_now(ask: Ask) -> Option<Baked> {
    let started = Instant::now();
    let sprite = bake_mesh(&ask.lens, ask.src_dir, ask.quality.px, ask.quality.opts).ok()?;
    let p99 = percentile(&sprite, 0.99);
    Some(Baked {
        ask,
        sprite,
        p99,
        ms: started.elapsed().as_secs_f32() * 1000.0,
    })
}

#[derive(Debug, Default)]
struct State {
    waiting: Option<Ask>,
    baking: bool,
    done: Option<Baked>,
    bakes: usize,
    dropped: usize,
    closed: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    /// The state, whatever a panicked holder left (every write to it is whole).
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The bake's worker: one thread, asleep between asks.
#[derive(Debug)]
pub struct Baker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Baker {
    /// A baker on its own thread. If the thread cannot be started it bakes inline, as [`Baker::inline`] does.
    pub fn new() -> Baker {
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("flare-bake".into())
            .spawn(move || work(&worker))
            .ok();
        Baker { shared, thread }
    }

    /// A baker with no thread: [`Baker::ask`] bakes before it returns. The same sprites as the threaded one, in the
    /// caller's time: for a capture or a test whose frames must repeat.
    pub fn inline() -> Baker {
        Baker {
            shared: Arc::default(),
            thread: None,
        }
    }

    /// Asks for a bake. An ask still waiting behind a running bake is replaced: the newest wins.
    pub fn ask(&self, ask: Ask) {
        if self.thread.is_none() {
            let baked = bake_now(ask);
            let mut state = self.shared.lock();
            state.bakes += usize::from(baked.is_some());
            state.done = baked.or(state.done.take());
            return;
        }
        let mut state = self.shared.lock();
        state.dropped += usize::from(state.waiting.is_some());
        state.waiting = Some(ask);
        drop(state);
        self.shared.wake.notify_one();
    }

    /// The newest finished bake, once.
    pub fn take(&self) -> Option<Baked> {
        self.shared.lock().done.take()
    }

    /// Whether an ask is waiting or being baked.
    pub fn busy(&self) -> bool {
        let state = self.shared.lock();
        state.waiting.is_some() || state.baking
    }

    /// How many bakes it has finished.
    pub fn bakes(&self) -> usize {
        self.shared.lock().bakes
    }

    /// How many asks were replaced before the worker reached them (the hand moved on).
    pub fn dropped(&self) -> usize {
        self.shared.lock().dropped
    }
}

impl Default for Baker {
    fn default() -> Self {
        Baker::new()
    }
}

impl Drop for Baker {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(shared: &Shared) {
    loop {
        let ask = {
            let mut state = shared.lock();
            loop {
                if state.closed {
                    return;
                }
                if let Some(ask) = state.waiting.take() {
                    state.baking = true;
                    break ask;
                }
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let baked = bake_now(ask);
        let mut state = shared.lock();
        state.baking = false;
        state.bakes += usize::from(baked.is_some());
        if baked.is_some() {
            state.done = baked;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Nothing aimed yet.
    Unaimed,
    /// The aimed place's coarse bake is asked.
    Coarse,
    /// Its fine bake is asked.
    Fine,
    /// Its fine bake has been handed over.
    Settled,
}

/// Where a [`Follow`] is aimed: the lens's prescription and the direction's bits.
type Aim = (u64, [u32; 2]);

/// A flare kept on a light a hand carries: coarse while it moves, fine once it rests.
#[derive(Debug)]
pub struct Follow {
    baker: Baker,
    coarse: Quality,
    fine: Quality,
    aimed: Option<(Aim, Arc<Lens>, [f32; 2])>,
    stage: Stage,
}

impl Follow {
    /// A follow on `baker` with the two qualities ([`Quality::COARSE`], [`Quality::FINE`]). Give the same quality twice
    /// for one bake a place.
    pub fn new(baker: Baker, coarse: Quality, fine: Quality) -> Follow {
        Follow {
            baker,
            coarse,
            fine,
            aimed: None,
            stage: Stage::Unaimed,
        }
    }

    fn key(lens: &Lens, src_dir: [f32; 2]) -> Aim {
        (lens.digest(), src_dir.map(f32::to_bits))
    }

    /// The light is at `src_dir` behind `lens` now. The same place again asks nothing; a new place asks its coarse bake.
    pub fn aim(&mut self, lens: &Arc<Lens>, src_dir: [f32; 2]) {
        let key = Self::key(lens, src_dir);
        if self.aimed.as_ref().is_some_and(|(aim, ..)| *aim == key) {
            return;
        }
        self.aimed = Some((key, lens.clone(), src_dir));
        self.stage = Stage::Coarse;
        self.baker.ask(Ask {
            lens: lens.clone(),
            src_dir,
            quality: self.coarse,
        });
    }

    /// The newest bake that has finished since the last call, if any: the host shows it. A bake of a place the light
    /// has left is still handed over (it is nearer the light than the picture before it).
    pub fn poll(&mut self) -> Option<Baked> {
        let baked = self.baker.take()?;
        let Some((key, lens, src_dir)) = &self.aimed else {
            return Some(baked);
        };
        if Self::key(&baked.ask.lens, baked.ask.src_dir) != *key {
            return Some(baked);
        }
        match self.stage {
            Stage::Coarse if baked.ask.quality == self.fine => self.stage = Stage::Settled,
            Stage::Coarse if baked.ask.quality == self.coarse => {
                self.stage = Stage::Fine;
                self.baker.ask(Ask {
                    lens: lens.clone(),
                    src_dir: *src_dir,
                    quality: self.fine,
                });
            }
            Stage::Fine if baked.ask.quality == self.fine => self.stage = Stage::Settled,
            _ => {}
        }
        Some(baked)
    }

    /// Whether the aimed place's fine bake has been handed over (or nothing was ever aimed): nothing more will come
    /// until the light moves, so a host stops asking for frames.
    pub fn settled(&self) -> bool {
        matches!(self.stage, Stage::Settled | Stage::Unaimed)
    }

    pub fn baker(&self) -> &Baker {
        &self.baker
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
