// surface3d's lit path for static glTF models: metallic-roughness GGX with KHR_materials_ior and
// KHR_materials_specular, one key light, a sky/ground ambient with an analytic environment BRDF, Khronos PBR Neutral.
//
// What was taken, and from where (ideas and math, re-typed here, not copied files):
// - the ior/specular mapping (dielectric F0 = min(((ior - 1) / (ior + 1))^2 * specularColor, 1) * specularWeight,
//   F90 = mix(specularWeight, 1, metallic)): nanoraster's rust/render-core/src/shader.wgsl:151-169 (Apache-2.0,
//   Copyright 2026 Richard Fontein), after the Khronos KHR_materials_ior / KHR_materials_specular specifications;
// - Schlick's Fresnel with F90, GGX's D and the height-correlated Smith visibility: nanoraster's shader.wgsl:91-107
//   (its three.js r184 routines, MIT, Copyright 2010-2026 three.js authors);
// - the PBR Neutral display transform: nanoraster's lighting.wgsl tone_map, the Khronos PBR Neutral specification;
// - the analytic environment BRDF (in place of nanoraster's DFG lookup texture): Karis's mobile approximation as
//   three.js's DFGApprox has it (MIT);
// - the per-pixel tangent frame from screen derivatives (no tangent attribute needed): Schuler's cotangent frame,
//   as nanoraster's tangent_frame (physical.wgsl:78-94) does without tangents.
// Textures are bound as real textures with hardware sampling and mips, not nanoraster's storage
// buffer.

struct Camera {
    view_proj: mat4x4f,
    // xyz: the eye; w: exposure
    eye: vec4f,
    // xyz: toward the key light; w: its intensity
    light_dir: vec4f,
    // rgb: the key light's color; w: 1 when the target wants sRGB-encoded bytes
    light_color: vec4f,
    // rgb: the sky's ambient; w: the ambient's strength
    sky: vec4f,
    // rgb: the ground's ambient; w: 1 draws the file's ior/specular, 0 core glTF (ior 1.5, specular 1)
    ground: vec4f,
    // x: the emissive's scale over the file's strength; y: 1 adds the emissive after the tone map (linear light past
    // SDR white, for an EDR pass)
    hdr: vec4f,
}

struct Material {
    base: vec4f,
    // rgb: emissive (strength applied); w: the normal map's scale
    emissive: vec4f,
    // metallic, roughness, occlusion strength, alpha cutoff (negative: no cutout)
    mr: vec4f,
    // rgb: KHR_materials_specular's color; w: its factor
    spec: vec4f,
    // x: KHR_materials_ior's ior; y: 1 for a blended material
    ior: vec4f,
}

@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var<uniform> mat: Material;
@group(1) @binding(1) var t_base: texture_2d<f32>;
@group(1) @binding(2) var t_mr: texture_2d<f32>;
@group(1) @binding(3) var t_normal: texture_2d<f32>;
@group(1) @binding(4) var t_occlusion: texture_2d<f32>;
@group(1) @binding(5) var t_emissive: texture_2d<f32>;
@group(1) @binding(6) var t_specular: texture_2d<f32>;
@group(1) @binding(7) var t_specular_color: texture_2d<f32>;
@group(1) @binding(8) var samp: sampler;

struct VertexIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = cam.view_proj * vec4f(v.position, 1.0);
    out.world = v.position;
    out.normal = v.normal;
    out.uv = v.uv;
    return out;
}

const PI: f32 = 3.14159265;

fn fresnel(f0: vec3f, f90: vec3f, cosine: f32) -> vec3f {
    return f0 + (f90 - f0) * pow(1.0 - clamp(cosine, 0.0, 1.0), 5.0);
}

fn d_ggx(nh: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

fn v_smith(nl: f32, nv: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    return 0.5 / max(gv + gl, 1e-5);
}

// (scale, bias) of F0 and F90 for an environment's specular at this roughness and view angle.
fn env_brdf(roughness: f32, nv: f32) -> vec2f {
    let c0 = vec4f(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4f(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    return vec2f(-1.04, 1.04) * a004 + r.zw;
}

fn tone_map(color: vec3f, exposure: f32) -> vec3f {
    var c = color * exposure;
    let x = min(min(c.r, c.g), c.b);
    c -= select(0.04, x - 6.25 * x * x, x < 0.08);
    let peak = max(max(c.r, c.g), c.b);
    if (peak < 0.76) {
        return c;
    }
    let compressed = 1.0 - 0.0576 / (peak - 0.52);
    c *= compressed / peak;
    let desaturation = 1.0 - 1.0 / (0.15 * (peak - compressed) + 1.0);
    return mix(c, vec3f(compressed), desaturation);
}

fn srgb_encode(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(x, vec3f(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3f(0.0031308));
}

// The normal map's normal in a tangent frame built from screen derivatives (no tangent attribute).
fn mapped_normal(n: vec3f, world: vec3f, uv: vec2f, sampled: vec3f, scale: f32) -> vec3f {
    let dp1 = dpdx(world);
    let dp2 = dpdy(world);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-20));
    var m = sampled * 2.0 - 1.0;
    m = vec3f(m.xy * scale, m.z);
    let mapped = t * inv * m.x + b * inv * m.y + n * m.z;
    return normalize(select(n, mapped, dot(mapped, mapped) > 1e-12));
}

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    // every sample and derivative first, in uniform control flow
    let base_s = textureSample(t_base, samp, in.uv);
    let mr_s = textureSample(t_mr, samp, in.uv);
    let normal_s = textureSample(t_normal, samp, in.uv).xyz;
    let occlusion_s = textureSample(t_occlusion, samp, in.uv).r;
    let emissive_s = textureSample(t_emissive, samp, in.uv).rgb;
    let specular_s = textureSample(t_specular, samp, in.uv).a;
    let specular_color_s = textureSample(t_specular_color, samp, in.uv).rgb;
    var geometric = normalize(in.normal);
    geometric = select(-geometric, geometric, front);
    let n = mapped_normal(geometric, in.world, in.uv, normal_s, mat.emissive.w);

    let base = mat.base * base_s;
    if (mat.mr.w >= 0.0 && base.a < mat.mr.w) {
        discard;
    }
    let metal = clamp(mat.mr.x * mr_s.b, 0.0, 1.0);
    let rough = clamp(mat.mr.y * mr_s.g, 0.045, 1.0);
    let alpha = rough * rough;

    // KHR_materials_ior + KHR_materials_specular (core glTF when the camera says so: ior 1.5, specular 1, white)
    let file = cam.ground.w > 0.5;
    let ior = select(1.5, mat.ior.x, file);
    let spec_weight = select(1.0, mat.spec.w * specular_s, file);
    let spec_color = select(vec3f(1.0), mat.spec.rgb * specular_color_s, file);
    let ratio = (ior - 1.0) / (ior + 1.0);
    let dielectric_f0 = min(vec3f(ratio * ratio) * spec_color, vec3f(1.0)) * spec_weight;
    let f0 = mix(dielectric_f0, base.rgb, metal);
    let f90 = vec3f(mix(spec_weight, 1.0, metal));
    let diffuse_color = base.rgb * (1.0 - metal);

    let v = normalize(cam.eye.xyz - in.world);
    let nv = max(dot(n, v), 1e-4);
    let l = normalize(cam.light_dir.xyz);
    let h = normalize(l + v);
    let nl = max(dot(n, l), 0.0);
    let nh = max(dot(n, h), 0.0);
    let vh = max(dot(v, h), 0.0);

    let f = fresnel(f0, f90, vh);
    let specular = f * d_ggx(nh, alpha) * v_smith(nl, nv, alpha);
    let diffuse = (vec3f(1.0) - f) * diffuse_color / PI;
    let radiance = cam.light_color.rgb * cam.light_dir.w;
    let direct = (diffuse + specular) * radiance * nl;

    let dfg = env_brdf(rough, nv);
    let env_specular = f0 * dfg.x + f90 * dfg.y;
    let r = reflect(-v, n);
    let sky_n = mix(cam.ground.rgb, cam.sky.rgb, n.y * 0.5 + 0.5) * cam.sky.w;
    let sky_r = mix(cam.ground.rgb, cam.sky.rgb, r.y * 0.5 + 0.5) * cam.sky.w;
    let occlusion = mix(1.0, occlusion_s, mat.mr.z);
    let ambient = (diffuse_color * sky_n * (vec3f(1.0) - env_specular) + env_specular * sky_r) * occlusion;

    let emitted = mat.emissive.rgb * emissive_s * cam.hdr.x;
    var mapped = tone_map(direct + ambient + emitted, cam.eye.w);
    if (cam.hdr.y > 0.5) {
        mapped = tone_map(direct + ambient, cam.eye.w) + emitted;
    }
    if (cam.light_color.w > 0.5) {
        mapped = srgb_encode(mapped);
    }
    let a = select(1.0, base.a, mat.ior.y > 0.5);
    return vec4f(mapped * a, a);
}
