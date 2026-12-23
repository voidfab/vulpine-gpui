// PELT: the mark regrown as a short dense coat. An instance is one rooted hair (its root baked once: the place, the
// lay, the mark's colours there), a tapered strip that leaves its lay in a curve. The voice travels through the coat
// from the mouth as a wave that lifts and brightens the hairs (a ring a syllable); a loud word raises the hackles at
// the rim.

struct Root {
    // the place and the lay
    at: vec4f,
    // ear, visor, seam, rim
    mark: vec4f,
    // facing the key, two hashes, guard hair
    look: vec4f,
    // the pull to its lock, the distance to the mouth, a phase
    more: vec4f,
};
@group(0) @binding(1) var<storage, read> roots: array<Root>;

const WAVE_SPEED: f32 = 2.9;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) col: vec3f,
    @location(1) dist: f32,
    @location(2) half: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let r = roots[ii];
    let root = r.at.xy;
    let lay = r.at.zw;
    let rim = r.mark.w;
    let h = r.look.y;
    let guard = r.look.w;
    let dist = r.more.z;

    // the voice as it was when it left the mouth for this root
    let hv = heard(dist / WAVE_SPEED);
    let band = hv.x;
    let up = clamp(0.75 * band + 0.65 * max(hv.w, 0.0), 0.0, 1.7);
    let loud = hv.z;
    // the entry: the coat grows out from the nose
    let grown = smoothstep(dist * 0.42, dist * 0.42 + 0.30, u.grow * 1.25);

    var length_ = (0.030 + 0.030 * h) * (1.0 + 0.5 * rim) * (1.0 + 0.9 * guard) * grown * u.lscale;
    length_ *= 1.0 + 0.55 * up + 2.0 * loud * rim;

    let s = f32(vi / 2u) / u.segs;
    let side = f32(vi % 2u) * 2.0 - 1.0;
    // lifted, a hair leaves its lay: outward, loosened by the air; loud, the rim bristles straight out
    let out_dir = normalize(root - vec2f(0.0, -0.20) + vec2f(1e-4));
    let ph = r.more.w * TAU;
    let air = vec2f(sin(ph + u.time * 5.1 + root.y * 9.0), cos(ph * 1.7 - u.time * 4.3 + root.x * 9.0));
    let still_air = vec2f(sin(ph * 3.0), cos(ph * 2.0));
    let first = lay + out_dir * up * 0.25;
    let bend = out_dir * (up * 0.45 + loud * rim * 0.9) + r.more.xy * 3.2 + still_air * 0.05 + air * up * 0.16;
    // The quadratic stays inside the hull of root, control and tip. Ease only the
    // long hairs into the space available; clipping individual vertices would
    // flatten the tufts against the frame. Vary the clearance by lock.
    let room = max(vec2f(0.01), vec2f(0.96 - 0.05 * r.look.z) - abs(to_clip(root)));
    let extent = max(abs(first * 0.5), abs(first + bend)) * length_;
    let fill = extent * fit() * vec2f(u.res.y / u.res.x, 1.0) / room;
    let extra = max(max(fill.x, fill.y) - 0.75, 0.0);
    length_ *= (0.75 + extra / (1.0 + 4.0 * extra)) / (0.75 + extra);
    let p = root + (first * s + bend * s * s) * length_;
    let tangent = normalize(first + bend * 2.0 * s);

    let a = to_clip(p);
    let b = to_clip(p + tangent * 0.01);
    let half = max(mix(1.0, 0.22, s) * max(u.px, 0.55) * (1.0 + 0.4 * guard) * u.wscale, 0.12);
    let reach = half + 0.75;
    var o: VOut;
    o.pos = vec4f(a + across(a, b) * side * reach * 2.0 / u.res, 0.0, 1.0);
    o.dist = side * reach;
    o.half = half;

    // the mark's colours, in hair
    var base = mix(ROYAL * 1.4, LIFT, 0.25 + 0.75 * r.look.z);
    base = mix(base, CYAN, r.mark.x);
    base = mix(base, ICE, r.mark.y);
    base = mix(base, ORANGE * 1.4, r.mark.z);
    base = mix(base, mix(base, ICE, 0.35) * 1.9, guard);
    // a strand's light (Kajiya-Kay): the lay against the key, a sheen where it turns through the half vector
    let key = normalize(vec3f(-0.42, 0.62, 0.66));
    let t3 = normalize(vec3f(tangent, 0.20 + 1.2 * up));
    let half_v = normalize(key + vec3f(0.0, 0.0, 1.0));
    let along_key = dot(t3, key);
    let along_half = dot(t3, half_v);
    let diffuse = sqrt(max(1.0 - along_key * along_key, 0.0));
    let sheen = pow(sqrt(max(1.0 - along_half * along_half, 0.0)), 30.0);
    let facing = r.look.x;
    var col = base * mix(0.10, 1.0, pow(s, 1.1)) * (0.22 + 0.95 * diffuse * facing) * (0.45 + 1.1 * h);
    col += mix(base, ICE, 0.6) * sheen * 1.1 * s * facing;
    // the wave's crest burns; a loud word whitens the rim's tips
    let crest = smoothstep(0.10, 0.50, band);
    col *= 0.80 + 2.0 * crest + 0.5 * up;
    col += ICE * crest * band * s * s * 0.6;
    col += ICE * loud * rim * s * 1.4;
    o.col = col * u.gain * grown / max(u.px, 0.55);
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    let core = clamp(i.half + 0.5 - abs(i.dist), 0.0, 1.0);
    return vec4f(i.col * core, 0.0);
}
