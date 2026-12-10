//! The profile mode: every pass a frame draws, timed on the GPU and named, behind the kit's `profile` feature (off in
//! shipped builds: the timer queries cost a little each pass, and the profiler's crate is not linked).
//!
//! The timing is wgpu-profiler 0.28 (Wumpf, MIT OR Apache-2.0), the version ruffle runs on this wgpu (30.0.1;
//! ruffle's render/wgpu/src/backend.rs:255-268 and :591-618). A scene opens its passes with [`Profiled`]'s
//! `profiled_render_pass` and `profiled_compute_pass` instead of the encoder's own calls, the pass's label its name;
//! in an unprofiled build they ARE the encoder's calls (inlined), and in a profiled one, while a `Profiler` is
//! current on the thread, the pass carries the profiler's timestamp writes. The producer makes each frame of a view
//! current (`Profiler::scoped`, the frame nested under the view's name), waits for the GPU to finish the frame,
//! resolves the stamps in a submission of their own (`Profiler::resolve_after`) and reads them back a frame or two
//! later ([`super::Surface3d::pass_profile`]); `Offscreen::draw_profiled` does the same off screen.
//!
//! Apple's GPUs write timestamps only at a pass's start and end (wgpu-types 30 features.rs:733-737: no
//! `TIMESTAMP_QUERY_INSIDE_ENCODERS`, no `..._INSIDE_PASSES`), so each pass is one time and nothing finer: a draw
//! inside a pass is not timed apart from the pass, and a group ([`group`]: a scene under the glyph pass, a view's
//! frame) is a name with no time of its own on Apple, its passes nested under it. On a Mac whose GPU can stamp an
//! encoder (AMD, Intel) the group gets its own span. A pass's start stamp may land while the pass before it still
//! shades (a tile-based GPU overlaps them), so each row has its span and its own time ([`PassTime::own_ms`]); the
//! frame's total sums the own times, its span is the first pass's start to the last one's end.
//!
//! A pass takes one set of timestamp writes, so a profiled pass's stamps are the profiler's: the quality ladder's
//! own frame timer (`gpu_timer::GpuTimer`) skips a frame drawn under the profiler ([`active`]) and its rung holds.

use super::wgpu;

/// Whether this build profiles (the kit's `profile` feature).
pub const ENABLED: bool = cfg!(feature = "profile");

/// What a profiled build asks of every device it opens (a device gets the ones its adapter offers): pass
/// timestamps, and an encoder's where the GPU has them. Empty in an unprofiled build.
pub const FEATURES: wgpu::Features = if ENABLED {
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
} else {
    wgpu::Features::empty()
};

/// One row of a profiled frame: a pass (or a group, where the GPU can time one) by its path of names, its GPU time
/// summed over the times it was drawn in the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct PassTime {
    /// The names from the frame's outermost group to the pass, joined by " / ".
    pub path: String,
    /// The pass's start stamp to its end stamp, ms.
    pub ms: f64,
    /// What the pass adds past the passes before it: its end less the later of its start and the previous pass's
    /// end, ms. On Apple's GPUs a pass starts (its vertex work, its start stamp) while the pass before it is still
    /// shading, so a light pass after a heavy one spans most of the heavy one's time (measured: the showcase's
    /// labels over the thinking lattice, 6.5 ms of span for well under 1 ms of their own); `own_ms` is its cost.
    /// Where two passes' stamps interleave (the shape mode's match and the composite after it), the one that ends
    /// later takes the shared time, so read such a pair together.
    pub own_ms: f64,
    /// How many times the frame drew it (a scene that steps three times draws its step pass three times).
    pub count: u32,
    /// A pass (or a group none of whose passes was timed): what [`FrameProfile::total_ms`] sums.
    pub leaf: bool,
}

/// One frame's passes, in the order it first drew each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameProfile {
    pub passes: Vec<PassTime>,
    /// The first timed pass's start to the last one's end, ms.
    pub span_ms: f64,
    /// Frames read back so far (this one the latest).
    pub frames: u64,
}

impl FrameProfile {
    /// The frame's GPU busy time, ms: its passes' own times summed (at most the span; the gaps between passes are
    /// not in it).
    pub fn total_ms(&self) -> f64 {
        self.passes
            .iter()
            .filter(|p| p.leaf)
            .map(|p| p.own_ms)
            .sum()
    }

    /// The row whose path ends in `name`.
    pub fn pass(&self, name: &str) -> Option<&PassTime> {
        self.passes
            .iter()
            .find(|p| p.path == name || p.path.ends_with(&format!(" / {name}")))
    }

    /// One line: each pass's name and own ms, then the busy total (the showcase's row).
    pub fn line(&self) -> String {
        let mut out: Vec<String> = self
            .passes
            .iter()
            .filter(|p| p.leaf)
            .map(|p| {
                let name = p.path.rsplit(" / ").next().unwrap_or(&p.path);
                if p.count > 1 {
                    format!("{name} {:.3}x{}", p.own_ms, p.count)
                } else {
                    format!("{name} {:.3}", p.own_ms)
                }
            })
            .collect();
        out.push(format!("= {:.3} ms", self.total_ms()));
        out.join(" · ")
    }

    /// The frame as a table: path, own ms, span ms, count.
    pub fn table(&self) -> String {
        let width = self
            .passes
            .iter()
            .map(|p| p.path.len())
            .max()
            .unwrap_or(4)
            .max(4);
        let mut out = format!(
            "{:<width$}  {:>8}  {:>8}  {:>5}\n",
            "pass", "own ms", "span ms", "count"
        );
        for p in &self.passes {
            out += &format!(
                "{:<width$}  {:>8.3}  {:>8.3}  {:>5}\n",
                p.path, p.own_ms, p.ms, p.count
            );
        }
        out += &format!(
            "{:<width$}  {:>8.3}  (span {:.3} ms)\n",
            "total",
            self.total_ms(),
            self.span_ms
        );
        out
    }
}

/// The encoder's pass calls, profiled: a pass is timed under its descriptor's label while a `Profiler` is current
/// on this thread (the profiler's timestamp writes replace the descriptor's); otherwise, and always in an unprofiled
/// build, it is the encoder's own call.
pub trait Profiled {
    fn profiled_render_pass<'e>(
        &'e mut self,
        desc: &wgpu::RenderPassDescriptor<'_>,
    ) -> wgpu::RenderPass<'e>;
    fn profiled_compute_pass<'e>(
        &'e mut self,
        desc: &wgpu::ComputePassDescriptor<'_>,
    ) -> wgpu::ComputePass<'e>;
}

impl Profiled for wgpu::CommandEncoder {
    #[inline]
    fn profiled_render_pass<'e>(
        &'e mut self,
        desc: &wgpu::RenderPassDescriptor<'_>,
    ) -> wgpu::RenderPass<'e> {
        #[cfg(feature = "profile")]
        if live::active() {
            return live::render_pass(self, desc.label.unwrap_or("pass"), desc);
        }
        self.begin_render_pass(desc)
    }

    #[inline]
    fn profiled_compute_pass<'e>(
        &'e mut self,
        desc: &wgpu::ComputePassDescriptor<'_>,
    ) -> wgpu::ComputePass<'e> {
        #[cfg(feature = "profile")]
        if live::active() {
            return live::compute_pass(self, desc.label.unwrap_or("pass"), desc);
        }
        self.begin_compute_pass(desc)
    }
}

/// Runs `draw` with every pass it opens nested under `name` (a scene drawn under another's pass).
#[inline]
pub fn group<R>(
    encoder: &mut wgpu::CommandEncoder,
    name: &str,
    draw: impl FnOnce(&mut wgpu::CommandEncoder) -> R,
) -> R {
    #[cfg(feature = "profile")]
    if live::active() {
        return live::group(encoder, name, draw);
    }
    let _ = name;
    draw(encoder)
}

/// Whether a `Profiler` is current on this thread (always `false` in an unprofiled build): a scene whose own
/// timer stamps a pass leaves that pass's stamps to the profiler.
#[inline]
pub fn active() -> bool {
    #[cfg(feature = "profile")]
    {
        live::active()
    }
    #[cfg(not(feature = "profile"))]
    {
        false
    }
}

/// What a scene's own frame timer would stamp (`gpu_timer::GpuTimer`'s slot), dropped while a profiler is current: a
/// pass takes one set of timestamp writes, and under the profiler they are its.
#[inline]
pub fn unless_profiled<T>(stamp: Option<T>) -> Option<T> {
    stamp.filter(|_| !active())
}

#[cfg(feature = "profile")]
pub use live::Profiler;

#[cfg(feature = "profile")]
mod live {
    use std::cell::RefCell;
    use std::rc::Rc;

    use wgpu_profiler::{GpuProfiler, GpuProfilerQuery, GpuProfilerSettings, GpuTimerQueryResult};

    use super::super::{wgpu, Gpu};
    use super::{FrameProfile, PassTime};

    struct Current {
        profiler: Rc<RefCell<GpuProfiler>>,
        /// The open groups, innermost last.
        parents: Vec<GpuProfilerQuery>,
    }

    thread_local! {
        static CURRENT: RefCell<Option<Current>> = const { RefCell::new(None) };
    }

    pub(super) fn active() -> bool {
        CURRENT.with(|c| c.borrow().is_some())
    }

    pub(super) fn render_pass<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        name: &str,
        desc: &wgpu::RenderPassDescriptor<'_>,
    ) -> wgpu::RenderPass<'e> {
        CURRENT.with(move |c| {
            let c = c.borrow();
            let Some(c) = c.as_ref() else {
                return encoder.begin_render_pass(desc);
            };
            let profiler = c.profiler.borrow();
            let query = profiler
                .begin_pass_query(name, encoder)
                .with_parent(c.parents.last());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                timestamp_writes: query.render_pass_timestamp_writes(),
                ..desc.clone()
            });
            // a pass query's stamps are the pass's own: closing it writes nothing
            profiler.end_query(&mut pass, query);
            pass
        })
    }

    pub(super) fn compute_pass<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        name: &str,
        desc: &wgpu::ComputePassDescriptor<'_>,
    ) -> wgpu::ComputePass<'e> {
        CURRENT.with(move |c| {
            let c = c.borrow();
            let Some(c) = c.as_ref() else {
                return encoder.begin_compute_pass(desc);
            };
            let profiler = c.profiler.borrow();
            let query = profiler
                .begin_pass_query(name, encoder)
                .with_parent(c.parents.last());
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                timestamp_writes: query.compute_pass_timestamp_writes(),
                ..desc.clone()
            });
            profiler.end_query(&mut pass, query);
            pass
        })
    }

    pub(super) fn group<R>(
        encoder: &mut wgpu::CommandEncoder,
        name: &str,
        draw: impl FnOnce(&mut wgpu::CommandEncoder) -> R,
    ) -> R {
        let opened = CURRENT.with(|c| {
            let mut c = c.borrow_mut();
            let c = c.as_mut()?;
            let query = c
                .profiler
                .borrow()
                .begin_query(name, encoder)
                .with_parent(c.parents.last());
            c.parents.push(query);
            Some(c.profiler.clone())
        });
        let out = draw(encoder);
        if let Some(profiler) = opened {
            let query = CURRENT.with(|c| c.borrow_mut().as_mut().and_then(|c| c.parents.pop()));
            if let Some(query) = query {
                profiler.borrow().end_query(encoder, query);
            }
        }
        out
    }

    /// One view's (or one off-screen run's) profiler: its frames' passes timed on its device. Not `Send`: it lives on
    /// the thread that draws (a view's producer).
    pub struct Profiler {
        inner: Rc<RefCell<GpuProfiler>>,
        frames: std::cell::Cell<u64>,
    }

    impl Profiler {
        /// A profiler on `gpu`'s device; `None` when the device has no timestamps (its adapter offers none).
        pub fn new(gpu: &Gpu) -> Option<Profiler> {
            if !gpu.caps.has(wgpu::Features::TIMESTAMP_QUERY) {
                return None;
            }
            let settings = GpuProfilerSettings {
                enable_timer_queries: true,
                enable_debug_groups: false,
                max_num_pending_frames: 4,
            };
            match GpuProfiler::new(&gpu.device, settings) {
                Ok(p) => Some(Profiler {
                    inner: Rc::new(RefCell::new(p)),
                    frames: std::cell::Cell::new(0),
                }),
                Err(e) => {
                    eprintln!("surface3d: no pass profiler: {e}");
                    None
                }
            }
        }

        /// Runs `draw` (a frame's `Scene3d::draw`) with this profiler current on the thread: every pass it opens
        /// through [`super::Profiled`] is timed.
        pub fn scoped<R>(&self, draw: impl FnOnce() -> R) -> R {
            struct Reset;
            impl Drop for Reset {
                fn drop(&mut self) {
                    CURRENT.with(|c| c.borrow_mut().take());
                }
            }
            CURRENT.with(|c| {
                *c.borrow_mut() = Some(Current {
                    profiler: self.inner.clone(),
                    parents: Vec::new(),
                })
            });
            let _reset = Reset;
            draw()
        }

        /// After the frame's submit (`frame`, its submission): waits for the GPU to finish it (at most a second), then
        /// resolves its stamps in a submission of their own and closes the frame (its read-back is asked for). Apple's
        /// GPUs write a pass's stamps when its work is done, and a sample buffer is not a tracked resource, so a
        /// resolve in the same submit, even in a later command buffer, read end stamps not yet written (measured here:
        /// negative pass times; 230 of 241 frames without their end stamp). A profiled view
        /// therefore draws no frame ahead of the GPU: a dev build's cost, never a shipped one's.
        pub fn resolve_after(&self, gpu: &Gpu, frame: wgpu::SubmissionIndex) {
            let _ = gpu.device.poll(wgpu::PollType::Wait {
                submission_index: Some(frame),
                timeout: Some(std::time::Duration::from_secs(1)),
            });
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("surface3d profile"),
                });
            let mut inner = self.inner.borrow_mut();
            inner.resolve_queries(&mut encoder);
            {
                let _submit = gpu.submitting();
                gpu.queue.submit([encoder.finish()]);
            }
            if let Err(e) = inner.end_frame() {
                eprintln!("surface3d: the profiled frame did not close: {e}");
            }
        }

        /// The oldest closed frame whose stamps are read back (the device polled since), if any.
        pub fn finished(&self, queue: &wgpu::Queue) -> Option<FrameProfile> {
            let results = self
                .inner
                .borrow_mut()
                .process_finished_frame(queue.get_timestamp_period())?;
            self.frames.set(self.frames.get() + 1);
            let mut profile = flatten(&results);
            profile.frames = self.frames.get();
            Some(profile)
        }
    }

    /// The tree as rows (a path a row; a pass drawn twice is one row with its times summed), each pass's own time
    /// (in the order the GPU started them) and the frame's span.
    pub(super) fn flatten(results: &[GpuTimerQueryResult]) -> FrameProfile {
        type Stamps = Vec<(String, f64, f64)>;
        fn walk(
            nodes: &[GpuTimerQueryResult],
            prefix: &str,
            rows: &mut Vec<PassTime>,
            span: &mut Option<(f64, f64)>,
            leaves: &mut Stamps,
        ) -> bool {
            let mut timed = false;
            for n in nodes {
                let path = if prefix.is_empty() {
                    n.label.clone()
                } else {
                    format!("{prefix} / {}", n.label)
                };
                let at = rows.len();
                let below = walk(&n.nested_queries, &path, rows, span, leaves);
                if let Some(t) = &n.time {
                    timed = true;
                    let ms = (t.end - t.start) * 1e3;
                    *span = Some(
                        span.map_or((t.start, t.end), |(a, b)| (a.min(t.start), b.max(t.end))),
                    );
                    if !below {
                        leaves.push((path.clone(), t.start, t.end));
                    }
                    let row = PassTime {
                        path: path.clone(),
                        ms,
                        own_ms: 0.0,
                        count: 1,
                        leaf: !below,
                    };
                    match rows.iter_mut().find(|r| r.path == path) {
                        Some(r) => {
                            r.ms += ms;
                            r.count += 1;
                        }
                        // a group before the passes it holds
                        None => rows.insert(at, row),
                    }
                }
                timed |= below;
            }
            timed
        }
        let mut rows = Vec::new();
        let mut span = None;
        let mut leaves = Stamps::new();
        walk(results, "", &mut rows, &mut span, &mut leaves);
        // each pass's own time: past the later of its start and the latest end before it
        leaves.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut done = f64::NEG_INFINITY;
        for (path, start, end) in leaves {
            let own = (end - start.max(done)).max(0.0) * 1e3;
            done = done.max(end);
            if let Some(r) = rows.iter_mut().find(|r| r.path == path) {
                r.own_ms += own;
            }
        }
        FrameProfile {
            passes: rows,
            span_ms: span.map_or(0.0, |(a, b)| (b - a) * 1e3),
            frames: 0,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn node(
            label: &str,
            time: Option<(f64, f64)>,
            nested: Vec<GpuTimerQueryResult>,
        ) -> GpuTimerQueryResult {
            GpuTimerQueryResult {
                label: label.into(),
                pid: 0,
                tid: std::thread::current().id(),
                time: time.map(|(a, b)| a..b),
                nested_queries: nested,
            }
        }

        #[test]
        fn a_tree_flattens_to_one_row_a_path_with_repeats_summed() {
            // Apple's shape: the group has no time, its passes do; the step pass is drawn twice
            let tree = vec![node(
                "view",
                None,
                vec![
                    node("step", Some((1.000, 1.001)), vec![]),
                    node("step", Some((1.001, 1.003)), vec![]),
                    node("tone", Some((1.003, 1.0035)), vec![]),
                ],
            )];
            let p = flatten(&tree);
            let paths: Vec<_> = p.passes.iter().map(|r| r.path.as_str()).collect();
            assert_eq!(paths, ["view / step", "view / tone"]);
            assert_eq!(p.passes[0].count, 2);
            assert!((p.passes[0].ms - 3.0).abs() < 1e-6, "{}", p.passes[0].ms);
            assert!((p.total_ms() - 3.5).abs() < 1e-6);
            assert!((p.span_ms - 3.5).abs() < 1e-6);
            assert_eq!(p.pass("tone").map(|r| r.count), Some(1));
        }

        #[test]
        fn a_light_pass_that_starts_under_a_heavy_one_owns_only_its_tail() {
            // the showcase's thinking tile: the labels' start stamp lands while the lattice still shades
            let tree = vec![
                node("lattice", Some((1.0, 1.006)), vec![]),
                node("labels", Some((1.0005, 1.0062)), vec![]),
            ];
            let p = flatten(&tree);
            let labels = p.pass("labels").expect("a row");
            assert!((labels.ms - 5.7).abs() < 1e-6, "{}", labels.ms);
            assert!((labels.own_ms - 0.2).abs() < 1e-6, "{}", labels.own_ms);
            assert!((p.total_ms() - 6.2).abs() < 1e-6);
            assert!((p.span_ms - 6.2).abs() < 1e-6);
        }

        #[test]
        fn a_timed_group_is_a_row_but_not_counted_twice() {
            // an AMD or Intel Mac stamps the encoder: the group has its own span
            let tree = vec![node(
                "view",
                Some((2.0, 2.004)),
                vec![
                    node("a", Some((2.0, 2.001)), vec![]),
                    node("b", Some((2.002, 2.004)), vec![]),
                ],
            )];
            let p = flatten(&tree);
            assert_eq!(p.passes[0].path, "view");
            assert!(!p.passes[0].leaf);
            assert!((p.total_ms() - 3.0).abs() < 1e-6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_says_whether_it_profiles() {
        // An unprofiled build asks no device for timestamps and no pass is ever profiled
        // (`cargo tree -i wgpu-profiler` without the feature has nothing to print; the receipt counts its symbols)
        assert_eq!(ENABLED, cfg!(feature = "profile"));
        assert_eq!(FEATURES.is_empty(), !ENABLED);
        assert!(!active(), "no profiler is current outside a frame");
    }
}
