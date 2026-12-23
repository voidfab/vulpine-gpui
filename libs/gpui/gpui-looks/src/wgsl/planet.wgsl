// After Adolanium's Horizon, MIT (c) 2026 Adolanium. See LICENSE-horizon.
// A five-ink print. Weather is attached to the globe, not to screen space.
struct Ephemeris {
    viewport: vec4f, // width, height, cell pitch, central meridian
    sun: vec4f,      // direction and apparent diameter of companion
    calm: vec4f,
    ink: array<vec4f,5>,
    orbit: vec4f,
}
@group(0) @binding(0) var<uniform> e: Ephemeris;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var linear: sampler;
@group(0) @binding(3) var companion: texture_2d<f32>;

@vertex fn vs_planet(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(2.*p-1.,0.,1.);
}

fn grain(p: vec2f) -> f32 {
    var v = fract(p.xyx * vec3f(.1031,.1030,.0973));
    v += dot(v, v.yzx+33.33);
    return fract((v.x+v.y)*v.z);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f*f*(3.-2.*f);
    return mix(mix(grain(i),grain(i+vec2f(1,0)),u.x),
               mix(grain(i+vec2f(0,1)),grain(i+1.),u.x),u.y);
}

fn world(n: vec3f) -> vec3f {
    let lon = e.viewport.w;
    let s = sin(lon);
    let c = cos(lon);
    let v = mat2x2f(.95233357,-.30505864,.30505864,.95233357)*n.yz;
    return vec3f(n.x*c+v.y*s, v.x, v.y*c-n.x*s);
}

fn weather(p: vec3f) -> f32 {
    // Continuous across the date line. A curl bends the bright bands at their tips.
    let q = p.xy*vec2f(6.,13.) + p.z*vec2f(-2.,3.);
    let a = noise(q*.64);
    let b = q + 1.7*vec2f(cos(a*6.),sin(a*6.));
    return smoothstep(.49,.82,.52*noise(b)+.28*noise(b*2.6)+.2*noise(q*9.));
}

fn surface(n: vec3f, day_edge: f32) -> f32 {
    let p = world(n);
    let uv = vec2f(.5+atan2(p.x,p.z)/6.2831853, .5-asin(clamp(p.y,-1.,1.))/3.14159265);
    let earth = textureSampleLevel(atlas,linear,uv,0.).rg;
    let relief = noise(uv*vec2f(240,120));
    let land = smoothstep(.16,.84,earth.r+.23*(relief-.5));
    let city = smoothstep(.03,.7,earth.g);
    let clouds = weather(p);
    let light = dot(p,e.sun.xyz);
    let day = smoothstep(-.13,.28,light);
    let ground = mix(.062+.024*relief,.37+.175*relief,land);
    let glints = smoothstep(.59,.88,noise(uv*vec2f(1760,880)));
    let lights = city*(.21+1.25*glints)*(.33+.67*land);
    let dusk = 1.-smoothstep(.0,.12,abs(light));
    let tone = (.15+.85*day)*(ground+.18*clouds)
        + lights*(1.-day)*(1.-.65*clouds) + dusk*.078;
    let limb = pow(1.-n.z,6.)*(.4+.69*day_edge);
    return tone+limb;
}

fn sky(q: vec2f, alt: f32, cell: vec2f, radius: f32, day_edge: f32) -> f32 {
    let rim = (.49+.6*day_edge)*exp(-alt*radius*.44);
    let a = atan2(q.x,-q.y);
    let fold = noise(vec2f(a*8.,alt*4.));
    let stream = noise(vec2f(a*170.+fold*3.,alt*4.));
    let rays = smoothstep(.31,.81,fold)*(.21+.79*stream)*exp(-alt*12.);
    let veil = rays*smoothstep(.0,.015,alt)*(.95-.64*day_edge);
    let halo = (.067+.2*day_edge)*exp(-alt*24.);
    let star = smoothstep(.9984,1.,grain(cell)) * smoothstep(.03,.17,alt);
    return rim + max(0.,veil+halo-.033) + star;
}

@fragment fn fs_planet(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let pitch = e.viewport.z;
    let dims = e.viewport.xy/pitch;
    let cell = floor(pos.xy/pitch);
    let short = min(dims.x,dims.y);
    let radius = min(.84*dims.y,.59*dims.x);
    let centre = vec2f(.71*dims.x, .18*dims.y+radius);
    let q = (cell+.5-centre)/radius;
    let r = length(q);
    let edge = world(vec3f(q.x,-q.y,0.)/max(.00001,r));
    let day_edge = smoothstep(-.4,.44,dot(edge,e.sun.xyz));
    let rank = bayer_unit(vec2i(cell),3u)+.5/64.;
    var tone = 0.;
    var moon = vec4f(0.);
    if r < 1. {
        tone = surface(vec3f(q.x,-q.y,sqrt(max(0.,1.-r*r))),day_edge);
    } else {
        tone = sky(q,r-1.,cell,radius,day_edge);
        if e.sun.w > 0. {
            // Track the limb rather than a fraction of the desktop. Clamp
            // the trajectory before the visible disc hits a narrow bezel.
            let direction = normalize(vec2f(-.76,-.65));
            let travel = radius+mix(-.065,.325,e.orbit.x)*short;
            let place = max(vec2f(.215*short),centre+travel*direction);
            let uv = (pos.xy/pitch-place)/(short*e.sun.w)+.5;
            if all(uv>=vec2f(0.)) && all(uv<vec2f(1.)) {
                moon = textureSampleLevel(companion,linear,uv,0.);
                let rim = smoothstep(.32,.45,length(uv-.5));
                let reflected = rim * smoothstep(.07,.44,dot(uv-.5,-direction));
                let glint = mix(e.ink[3].rgb,e.ink[4].rgb,rank);
                moon = vec4f(mix(moon.rgb,glint*moon.a,.44*reflected)*(1.02-.06*rank),moon.a);
            }
        }
    }
    var open = 1.;
    if all(e.calm.zw > e.calm.xy) {
        let away = max(e.calm.xy-cell,cell-e.calm.zw);
        open = smoothstep(0.,short*.12,max(away.x,away.y));
    }
    let level = min(4u,u32(floor(clamp(tone*open,0.,1.)*4.+1.-rank)));
    let ink = e.ink[level];
    return vec4f(ink.rgb*(1.-moon.a*open)+moon.rgb*open,1.);
}
