// Adapted from echolume, Renderer/Shaders.metal, renderRidgeline.
// MIT; Copyright (c) 2026 Jarl Lyng. See LICENSE-echolume.
// WGSL port: subpixel contours, rising fog, no beat clock or glitch pass.
struct Ink {
    frame: vec4f,
    crest: vec4f,
    near_ink: vec4f,
    far_ink: vec4f,
    ground: vec4f,
};
@group(0) @binding(0) var<uniform> u: Ink;
@group(0) @binding(1) var<storage, read> history: array<f32>;

@vertex
fn vs_ridge(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_ridge(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = vec2f(pos.x / u.frame.x, 1.0 - pos.y / u.frame.y);
    let paper = u.ground.rgb;
    var mist = vec3f(0.);
    for (var r = 0; r < 48; r++) {
        let z = f32(r) / 47.;
        let width = mix(1., 0.76, z);
        let x = (uv.x - 0.5) / width + 0.5;
        if x <= 0. || x >= 1. { continue; }
        let bin = 63. * x;
        // A positive cubic footprint cannot overshoot the four source
        // samples. Clamp at the row ends, never across the history seam.
        let j = min(i32(bin), 62);
        let k = j + r * 64;
        let values = vec4f(history[k-min(j,1)], history[k], history[k+1], history[k+min(2,63-j)]);
        let t = fract(bin);
        let v = 1.-t;
        let weights = vec4f(v*v*v, 4.-6.*t*t+3.*t*t*t, 4.-6.*v*v+3.*v*v*v, t*t*t);
        let amp = dot(weights,values) / 6.;
        let derivative = dot(vec4f(-v*v,3.*t*t-4.*t,4.*v-3.*v*v,t*t),values) * 0.5;
        let taper = smoothstep(0.,0.14,min(x,1.-x));
        let lift = 0.225 * (1. + 0.30 * u.frame.z * (1.-z));
        let base = mix(0.115,0.752,pow(z,0.92));
        let d = uv.y - (base + (0.014 + lift * amp) * taper);
        let slope = derivative * lift * taper * 63. / width * u.frame.y / u.frame.x;
        let pen = select(mix(0.004,0.0016,z),0.006,r == 0);
        let stroke = max(0.65/u.frame.y, pen) * sqrt(1.+slope*slope);
        let s = d / stroke;
        let light = mix(mix(u.near_ink.rgb,u.far_ink.rgb,z),u.crest.rgb,smoothstep(0.46,0.80,amp));
        let strength = select((1.-0.51*z) * (0.56+0.44*amp),1.2,r == 0) * smoothstep(0.,0.035,min(x,1.-x));
        let tint = (light - paper) * strength;
        // The first solid contour occludes every older sample below it.
        if d <= stroke {
            let fill = 0.085 * exp(min(0.,d)*36.) + 0.88 * exp(-s*s);
            let lip = select(0.,0.26*exp(-s*s*0.18),r == 0);
            return vec4f(clamp(paper + mist + tint * (fill+lip),vec3f(0.),vec3f(1.)),1.);
        }
        if s < 7. {
            mist += tint * (0.72 * exp(-s*s) + 0.14 * exp(-s*s*0.15));
        }
    }
    let horizon = exp(-abs(uv.y-0.78)*10.) * (0.05 + u.frame.z * 0.08);
    return vec4f(clamp(mix(paper,u.far_ink.rgb,horizon) + mist,vec3f(0.),vec3f(1.)),1.);
}
