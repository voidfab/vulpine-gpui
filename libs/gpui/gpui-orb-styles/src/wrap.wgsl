// Orbkit WRAPPER_SPECS, MIT, Copyright (c) 2026 zzzzshawn (LICENSE-orbkit).
// The two-dimensional layers below are analytical. A single sample of the
// transparent stage separates the underlay from the glass and scale marks.
struct Optics {
    size: vec2f,
    kind: f32,
    seconds: f32,
    ink: vec3f,
    grade: f32,
    deep: vec3f,
    px: f32,
}
@group(0) @binding(0) var<uniform> lens: Optics;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var linear_filter: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i<<1u)&2u),f32(i&2u));
    return vec4f(2.*p-1.,0.,1.);
}

fn over(base: vec4f, ink: vec3f, alpha: f32) -> vec4f {
    let a = clamp(alpha,0.,1.);
    return base*(1.-a) + vec4f(ink,1.)*a;
}

fn disc(r: f32, radius: f32, aa: f32) -> f32 {
    return 1. - smoothstep(radius-aa,radius+aa,r);
}

fn rule(distance: f32, width: f32, aa: f32) -> f32 {
    return clamp(0.5+(width*0.5-abs(distance))/(2.*aa),0.,1.);
}

fn glass(source_pixel: vec4f, p: vec2f, r: f32, aa: f32) -> vec4f {
    // The mask leaves a hair of clear glass between the image and the rim.
    let rim = disc(r,0.985,aa);
    let key = normalize(vec2f(-0.49,-0.87));
    let side = dot(p,key);
    let light = max(0.,side);
    let bounce = max(0.,-side);
    let fresnel = pow(min(r,1.),8.);
    let white = vec3f(1.);
    let blue = mix(white,lens.ink,0.28);
    let pane = vec4f(vec3f(0.004,0.007,0.011),0.08+0.12*fresnel);
    var col = source_pixel + (1.-source_pixel.a)*pane;
    col = over(col,white,0.056*light + 0.12*fresnel);
    col = over(col,vec3f(0.),0.37*smoothstep(0.82,0.976,r));
    let d = p - vec2f(-0.31,-0.56);
    let ellipse = vec2f(dot(d,vec2f(0.873,-0.488))/0.36,
                        dot(d,vec2f(0.488,0.873))/0.135);
    let window = dot(ellipse,ellipse);
    col = over(col,white,0.25*exp(-0.72*window)+0.21*disc(window,0.72,0.42));
    let glint = pow(light,12.) + 0.82*pow(bounce,7.);
    let arc = exp(-abs(r-0.916)*39.);
    col = over(col,blue,(0.28+0.7*glint)*arc + 0.38*bounce*fresnel);
    col = over(col,white,(0.29+0.85*glint)*rule(r-0.970,max(0.011,lens.px),aa));
    col = over(col,vec3f(0.),0.30*rule(r-0.982,lens.px,aa));
    return col*rim;
}

// A 60-division chapter ring with an engraved scale and long hour marks.
fn ticks(p: vec2f, r: f32, aa: f32) -> f32 {
    let angle = atan2(p.x,-p.y+0.000001)/6.2831853;
    let unit = abs(fract(angle*vec2f(60.,12.)+0.5)-0.5)*vec2f(0.10472,0.523599)*r;
    let cap = disc(r,0.967,aa);
    let small = rule(unit.x,max(0.006,lens.px*0.72),aa)*smoothstep(0.894-aa,0.894+aa,r);
    let major = rule(unit.y,max(0.013,lens.px*1.2),aa)*smoothstep(0.812-aa,0.812+aa,r);
    return max(0.65*small,0.96*major)*cap + 0.32*rule(r-0.982,lens.px,aa);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let side = min(lens.size.x,lens.size.y);
    let aa = 1./side;
    let p = (2.*pos.xy-lens.size)/side;
    let r = length(p);
    let kind = u32(lens.kind);
    let radius = array<f32,9>(1.,1.13,0.84,0.82,0.76,0.74,0.84,0.92,1.)[kind];
    let uv = 0.5 + p*(side*0.5/radius)/lens.size;
    var col = textureSampleLevel(source,linear_filter,uv,0.);
    if kind != 0u { col *= disc(r, min(radius,0.947),aa); }
    if lens.grade > 0. && col.a > 0. {
        // Fixed-color fragments (and faces with dedicated drivers) still
        // read the pair. Preserve specular whites and premultiplication.
        let light = clamp(dot(col.rgb,vec3f(0.213,0.715,0.072))/col.a,0.,1.);
        let dye = mix(lens.deep,lens.ink,smoothstep(0.,0.76,light));
        let dyed = mix(dye,vec3f(1.),smoothstep(0.66,1.,light))*col.a;
        col = vec4f(mix(col.rgb,dyed,lens.grade*smoothstep(0.,0.12,light)),col.a);
    }
    // Keep the stroke's chroma, but give pale themes a darker lower edge.
    let ink = mix(lens.ink,lens.deep,0.23);
    let hair = lens.px;
    switch kind {
        case 1u: { return glass(col,p,r,aa); }
        case 2u: {
            let a = 0.64*rule(r-0.972,hair,aa) + 0.28*rule(r-0.874,hair,aa);
            return over(col,ink,a);
        }
        case 3u: {
            let angle = atan2(p.y,p.x+0.000001)/6.2831853-lens.seconds/48.;
            let unit = (fract(angle*64.+0.5)-0.5)*0.09228;
            let dot_r = length(vec2f(unit,r-0.94));
            let gleam = pow(0.5+0.5*cos(angle*6.2831853),4.);
            return over(col,ink,disc(dot_r,max(0.017,hair*0.67),aa)*(0.73+0.27*gleam));
        }
        case 4u: { return over(col,ink,ticks(p,r,aa)); }
        case 5u: {
            let hi = max(abs(p.x),abs(p.y));
            let lo = min(abs(p.x),abs(p.y));
            let bracket = rule(hi-0.69,1.45*hair,aa)*smoothstep(0.48-aa,0.48+aa,lo);
            let aim = rule(lo,1.35*hair,aa)*(disc(hi,0.97,aa)-disc(hi,0.78,aa));
            let track = rule(r-0.88,hair,aa);
            return over(col,ink,0.97*bracket + 0.93*aim + 0.41*track);
        }
        case 6u: {
            let xy = abs(fract(p*4.+0.5)-0.5)/4.;
            let shadow = max(rule(xy.x,hair,aa),0.39*rule(xy.y,hair,aa))*0.35*disc(r,0.915,0.07);
            let under = col + (1.-col.a)*vec4f(ink,1.)*shadow;
            return over(under,ink,0.48*rule(r-0.972,hair,aa));
        }
        case 7u: {
            let pitch = max(0.034, hair*6.);
            let lattice = mat2x2f(0.866,0.5,-0.5,0.866)*p;
            let d = length(fract(lattice/pitch+0.5)-0.5)*pitch;
            let screen = smoothstep(0.58,0.86,r)*disc(r,0.943,0.045);
            return over(col,ink,0.8*disc(d,0.195*pitch,aa)*screen);
        }
        case 8u: {
            let pitch = max(0.035,hair*4.);
            let gap = abs(fract(p.y/pitch)-0.5)*pitch;
            let band = p.y+1.35-2.7*fract(lens.seconds/7.);
            let mask = disc(r,0.915,0.08);
            col = over(col,vec3f(0.),(0.52*rule(gap,pitch*0.32,aa)+0.44*pow(min(r,1.),4.))*mask);
            col = over(col,ink,0.44*rule(r-0.944,hair,aa));
            return over(col,vec3f(1.),0.23*mask*exp(-band*band*28.));
        }
        default: { return col; }
    }
}
