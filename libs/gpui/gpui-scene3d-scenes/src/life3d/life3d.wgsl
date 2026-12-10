// The living lattice: a 3D cellular automaton stepped in packed bits and drawn as instanced points on a dot-matrix
// board. After the technique of cellular_automata_3d (GPL-3.0): technique only, written fresh; no code and no rule
// table copied. The CPU mirror of every pass is src/life3d/lattice.rs.

// `pcg`, PCG's output function over one LCG step, is vulpine-gpui-motion's (noise.wgsl, put before this text);
// lattice.rs `pcg` is its CPU twin.

fn wrap(c: i32, n: i32) -> u32 {
    return u32(((c % n) + n) % n);
}

// ------------------------------------------------------------------------------------------------ one generation

struct StepU {
    side: u32,
    survive: u32,
    birth: u32,
    total: u32,
};
@group(0) @binding(0) var<uniform> su: StepU;
@group(0) @binding(1) var<storage, read> cur: array<u32>;
@group(0) @binding(2) var<storage, read_write> next: array<atomic<u32>>;

fn live(x: i32, y: i32, z: i32) -> u32 {
    let n = i32(su.side);
    let i = wrap(x, n) + su.side * (wrap(y, n) + su.side * wrap(z, n));
    return (cur[i >> 5u] >> (i & 31u)) & 1u;
}

// One thread a cell: its 26 neighbours counted, the rule's mask for its state read at that count, and a live result
// set in the next generation's word with atomicOr (32 cells share a word; the word was cleared before the pass).
@compute @workgroup_size(64)
fn cs_step(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= su.total) {
        return;
    }
    let n = su.side;
    let x = i32(i % n);
    let y = i32((i / n) % n);
    let z = i32(i / (n * n));
    var count = 0u;
    for (var dz = -1; dz <= 1; dz++) {
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if (dx != 0 || dy != 0 || dz != 0) {
                    count += live(x + dx, y + dy, z + dz);
                }
            }
        }
    }
    let me = (cur[i >> 5u] >> (i & 31u)) & 1u;
    let mask = select(su.birth, su.survive, me == 1u);
    if (((mask >> count) & 1u) == 1u) {
        atomicOr(&next[i >> 5u], 1u << (i & 31u));
    }
}

// ------------------------------------------------------------------------------------------------ seeds

// head: seeds, the largest edge, the side, unused; each seed two vec4s: (x, y, z, radius), (threshold, hashed key,
// edge, unused).
struct SeedU {
    head: vec4u,
    seeds: array<vec4u, 16>,
};
@group(0) @binding(3) var<uniform> sd: SeedU;
@group(0) @binding(4) var<storage, read_write> cells: array<atomic<u32>>;

@compute @workgroup_size(64)
fn cs_seed(@builtin(global_invocation_id) id: vec3u) {
    let t = id.x;
    let side = sd.head.z;
    let n = i32(side);
    for (var s = 0u; s < sd.head.x; s++) {
        let a = sd.seeds[2u * s];
        let b = sd.seeds[2u * s + 1u];
        let edge = b.z;
        if (t >= edge * edge * edge) {
            continue;
        }
        let r = i32(a.w);
        let d = vec3i(i32(t % edge) - r, i32((t / edge) % edge) - r, i32(t / (edge * edge)) - r);
        if (dot(d, d) > r * r) {
            continue;
        }
        let i = wrap(i32(a.x) + d.x, n) + side * (wrap(i32(a.y) + d.y, n) + side * wrap(i32(a.z) + d.z, n));
        if ((pcg(i ^ b.y) >> 8u) < b.x) {
            atomicOr(&cells[i >> 5u], 1u << (i & 31u));
        }
    }
}

// ------------------------------------------------------------------------------------------------ a fade

// side, cells, the hashed key, the threshold (24 bits; 2^24 clears every live cell)
struct FadeU {
    side: u32,
    total: u32,
    key: u32,
    threshold: u32,
};
@group(0) @binding(9) var<uniform> fu: FadeU;
@group(0) @binding(10) var<storage, read_write> fading: array<atomic<u32>>;

// One step of a fade: a live cell whose hash is under the threshold is cleared (atomicAnd), so each step's larger
// threshold clears another share of what is left and the last clears the rest (lattice.rs `fade`).
@compute @workgroup_size(64)
fn cs_fade(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= fu.total) {
        return;
    }
    if ((pcg(i ^ fu.key) >> 8u) < fu.threshold) {
        atomicAnd(&fading[i >> 5u], ~(1u << (i & 31u)));
    }
}

// ------------------------------------------------------------------------------------------------ the shade

@group(0) @binding(11) var<storage, read_write> shade_out: array<f32>;

// How open each live cell is (1 less its live neighbours over 26), once a generation, so the points read one number a
// cell instead of counting 26 neighbours at every corner of every quad.
@compute @workgroup_size(64)
fn cs_shade(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= su.total) {
        return;
    }
    if (((cur[i >> 5u] >> (i & 31u)) & 1u) == 0u) {
        shade_out[i] = 0.5;
        return;
    }
    let n = su.side;
    let x = i32(i % n);
    let y = i32((i / n) % n);
    let z = i32(i / (n * n));
    var count = 0u;
    for (var dz = -1; dz <= 1; dz++) {
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if (dx != 0 || dy != 0 || dz != 0) {
                    count += live(x + dx, y + dy, z + dz);
                }
            }
        }
    }
    shade_out[i] = 1.0 - f32(count) / 26.0;
}

// ------------------------------------------------------------------------------------------------ the points

struct DrawU {
    rot: mat4x4f,     // the lattice's turn
    cam: vec4f,       // the eye's distance, the focal length (px), the view's width and height (px)
    grid: vec4f,      // the board's origin (px), its pitch (px), a dot's width (px)
    board: vec4f,     // the board's columns and rows, the lattice's side, encode (1: write display values)
    look: vec4f,      // a lit core's light, the halo's strength, a born cell's level, a dying cell's
    unlit: vec4f,     // a dark LED (rgb), the ramp's stops
    ramp: array<vec4f, 8>,
};
@group(0) @binding(5) var<uniform> du: DrawU;
@group(0) @binding(6) var<storage, read> now_cells: array<u32>;
@group(0) @binding(7) var<storage, read> was_cells: array<u32>;
@group(0) @binding(12) var<storage, read> shade_in: array<f32>;

struct PointOut {
    @builtin(position) pos: vec4f,
    // px from the LED's centre
    @location(0) q: vec2f,
    @location(1) color: vec3f,
    @location(2) level: f32,
};

fn ramp(t: f32) -> vec3f {
    let k = i32(du.unlit.w);
    if (k <= 1) {
        return du.ramp[0].rgb;
    }
    let x = clamp(t, 0.0, 1.0) * f32(k - 1);
    let a = min(i32(floor(x)), k - 1);
    let b = min(a + 1, k - 1);
    return mix(du.ramp[a].rgb, du.ramp[b].rgb, x - f32(a));
}

const CORNERS = array<vec2f, 6>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
);

// Cell `i` as one corner of its LED's quad, `reach` pitches from the LED's centre: the cell turned with the lattice,
// seen in perspective, and snapped to the board's LED under it, so it lights a dot the board already draws dark.
fn point(i: u32, corner: u32, reach: f32) -> PointOut {
    var o: PointOut;
    // outside the clip volume: nothing drawn
    o.pos = vec4f(2.0, 2.0, 2.0, 1.0);
    o.q = vec2f(0.0);
    o.color = vec3f(0.0);
    o.level = 0.0;
    let now = (now_cells[i >> 5u] >> (i & 31u)) & 1u;
    let was = (was_cells[i >> 5u] >> (i & 31u)) & 1u;
    if (now == 0u && was == 0u) {
        return o;
    }
    var state = 0.78;
    if (now == 1u && was == 0u) {
        state = du.look.z;
    }
    if (now == 0u) {
        state = du.look.w;
    }
    let n = u32(du.board.z);
    let cell = vec3f(f32(i % n), f32((i / n) % n), f32(i / (n * n)));
    let c = (cell + 0.5) / f32(n) * 2.0 - 1.0;
    let p = (du.rot * vec4f(c, 1.0)).xyz;
    let zv = du.cam.x - p.z;
    if (zv <= 0.05) {
        return o;
    }
    let px = vec2f(0.5 * du.cam.z + du.cam.y * p.x / zv, 0.5 * du.cam.w - du.cam.y * p.y / zv);
    let led = floor((px - du.grid.xy) / du.grid.z);
    if (led.x < 0.0 || led.y < 0.0 || led.x >= du.board.x || led.y >= du.board.y) {
        return o;
    }
    let centre = du.grid.xy + (led + 0.5) * du.grid.z;
    // the far side dimmer, over the lattice's own depth
    let depth = clamp((zv - (du.cam.x - 1.2)) / 1.8, 0.0, 1.0);
    // a cell open to the air (few live neighbours) lit, one in a crevice dim: the lattice's shape without a light
    let open = shade_in[i];
    let shade = clamp(1.8 * open - 0.1, 0.12, 1.0);
    var corners = CORNERS;
    let k = corners[corner];
    let at = centre + k * du.grid.z * reach;
    o.pos = vec4f(at.x / du.cam.z * 2.0 - 1.0, 1.0 - at.y / du.cam.w * 2.0, 0.01 + 0.98 * depth, 1.0);
    o.q = k * du.grid.z * reach;
    // the ramp by the cell's height in the lattice, the top first, drifting a little with depth
    o.color = ramp(0.5 - 0.5 * c.y + 0.12 * (depth - 0.5));
    o.level = state * shade * mix(1.0, 0.18, depth);
    return o;
}

@vertex
fn vs_core(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> PointOut {
    return point(i, v, 0.5);
}

@vertex
fn vs_halo(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> PointOut {
    // a dim cell throws no halo worth its quad
    var p = point(i, v, 1.2);
    if (p.level < 0.15) {
        p.pos = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    return p;
}

// display values for an 8-bit target that does not encode them itself (the dot matrix's rule)
fn out(col: vec3f, alpha: f32) -> vec4f {
    if (du.board.w > 0.5) {
        let c = clamp(col, vec3f(0.0), vec3f(1.0));
        let lo = c * 12.92;
        let hi = 1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055;
        return vec4f(select(hi, lo, c <= vec3f(0.0031308)), alpha);
    }
    return vec4f(col, alpha);
}

// The lit LED: the board's dot (the same whole pixels: `q` at a pixel's centre is the board's own offset), lit by the
// cell's level from the board's dark LED to its colour.
@fragment
fn fs_core(p: PointOut) -> @location(0) vec4f {
    if (length(p.q) > du.grid.w * 0.5) {
        discard;
    }
    return out(mix(du.unlit.rgb, p.color * du.look.x, p.level), 1.0);
}

// The light a lit LED throws on the board around it (added).
@fragment
fn fs_halo(p: PointOut) -> @location(0) vec4f {
    let d = length(p.q) / du.grid.z;
    let g = exp(-d * d * 2.2) * p.level * du.look.y * 0.22 * du.look.x;
    return out(p.color * g, 0.0);
}

// ------------------------------------------------------------------------------------------------ under a face

struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

@group(0) @binding(8) var cache: texture_2d<f32>;

// The lattice's last picture, put under what the target holds (premultiplied: the target's alpha covers it).
@fragment
fn fs_under(i: FullOut) -> @location(0) vec4f {
    return textureLoad(cache, vec2i(i.pos.xy), 0);
}
