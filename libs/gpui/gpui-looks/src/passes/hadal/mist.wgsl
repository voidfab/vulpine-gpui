@group(0) @binding(0) var cells: texture_2d<f32>;
@group(0) @binding(1) var<uniform> cue: vec4f;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1., 3., i==1u), select(-1., 3., i==2u), 0., 1.);
}
fn ink(p: vec2i) -> vec3f {
    return textureLoad(cells, clamp(p, vec2i(0), vec2i(textureDimensions(cells))-1), 0).rgb;
}

@fragment fn fs_hadal(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let dims = vec2f(textureDimensions(cells));
    let uv = pos.xy/dims;
    let p = vec2i(pos.xy);
    let base = ink(p);
    let phase = cue.x * (6.2831853 / 24.);
    let q = uv-0.5;
    let air = sin(uv.y*28. + sin(phase*2. + uv.x*14.) + phase*3.);
    let bank = exp(-19.*abs(q.y - 0.023*air - 0.035));
    let v = clamp(1.0-dot(q,q)*1.7,0.,1.);
    // A short radial scatter and a long horizontal filament, both in
    // letter ink. No screen-space hot spot when the eye is occluded.
    var light = vec3f(0.);
    var leak = 0.;
    for (var i=0; i<12; i++) {
        let a = f32(i)*2.39996;
        let d = f32(i+1)*dims.y/720.;
        let sampleInk = ink(p+vec2i(vec2f(sin(a),cos(a))*d));
        light += sampleInk*sampleInk;
        let fire = ink(p+vec2i(i32((f32(i)-5.5)*dims.x/125.),i%3-1));
        leak += max(0.,fire.r-1.4*fire.b);
    }
    let gold = vec3f(1.,0.32,0.08);
    var c = base + light*vec3f(0.086,0.054,0.064) + gold*leak*0.034;
    c += vec3f(0.21,0.46,0.56)*bank*(0.22+0.09*air+0.14*q.x+0.28*cue.y);
    c *= 0.45 + 0.65*v;
    c *= 1. - 0.23*smoothstep(14.,15.2,cue.x)*(1.-smoothstep(15.3,16.9,cue.x));
    c += gold*cue.z*0.05*exp(-13.*abs(q.x))*smoothstep(0.35,0.52,uv.y)*(1.-smoothstep(0.55,0.97,uv.y));
    c = clamp(c, vec3f(0.), vec3f(1.));
    if cue.w>0. {
        c = select(c/12.92, pow((c+0.055)/1.055,vec3f(2.4)), c>vec3f(0.04045));
    }
    return vec4f(c,1.);
}
