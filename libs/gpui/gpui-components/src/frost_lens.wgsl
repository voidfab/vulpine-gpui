// Linear table of Snell displacements, followed by the host's straight sRGB grid.
struct Lens {
    view: vec4f,
    pane: vec4f,
    grid: vec4f,
    average: vec4f,
    milk: vec4f,
    taps: array<vec4f, 12>,
}
@group(0) @binding(0) var<uniform> l: Lens;
@group(0) @binding(1) var<storage,read> data: array<f32>;

@vertex fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let pos = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(pos*2.-1.,0.,1.);
}

fn texel(p: vec2f) -> vec3f {
    let cell = vec2u(clamp(p/l.view.xy*l.grid.xy,vec2f(0.),l.grid.xy-1.));
    let at = 513u + 3u*(cell.y*u32(l.grid.x)+cell.x);
    return vec3f(data[at], data[at+1u], data[at+2u]);
}

// The capsule is the union of a strip and two mirrored semicircles.
// Only the thin annulus needs a lookup; interpolation keeps a subpixel edge.
fn rim_bend(depth: f32) -> f32 {
    if depth >= l.pane.z || l.pane.z <= 0. { return 0.; }
    let t = clamp(depth/l.pane.z,0.,1.)*512.;
    let i = min(u32(t),511u);
    return l.pane.z * mix(data[i], data[i+1u], t-f32(i));
}

fn grain(p: vec2f) -> f32 {
    return fract(52.9829189*fract(dot(p,vec2f(0.06711056,0.00583715))));
}

fn spiral(p: vec2f, radius: f32, seed: f32) -> vec3f {
    let a = seed * 6.2831853;
    let rotation = mat2x2f(cos(a),sin(a),-sin(a),cos(a));
    var sum = vec4f(0.);
    for (var i=0u;i<12u;i++) {
        let tap = l.taps[i];
        sum += vec4f(texel(p + rotation*tap.xy*radius),1.)*tap.z;
    }
    return sum.rgb / sum.a;
}

@fragment fn frost(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let p = pixel.xy / l.view.z;
    let base = texel(p);
    let q = p - l.view.xy*0.5;
    let radius = l.pane.y*0.5;
    let span = max(0.,l.pane.x*0.5-radius);
    let v = q - vec2f(clamp(q.x,-span,span),0.);
    let d = length(v);
    let n = v/max(0.0001,d);
    let depth = radius-d;
    if depth < -18. {return vec4f(base,1.);}
    let satin = l.milk.z == 1.;
    let chrome = l.milk.z == 2.;
    let sun = l.milk.w;
    let light = dot(n,normalize(vec2f(-0.68+0.52*sun,-1.)));
    let shine = pow(abs(light),6.);
    let air = 1.-smoothstep(0.,18.,-depth);
    let reflected = mix(l.average.rgb,vec3f(1.),0.46);
    let relief = select(0.,1.,l.pane.z>0.);
    let shadow = base*(1.-0.29*air*air*relief);
    let outside = mix(shadow,reflected,air*air*(0.07+0.55*shine)*l.grid.w*relief);
    if depth < -0.5/l.view.z {return vec4f(outside,1.);}

    let seed = grain(floor(pixel.xy));
    let rim = 1.-smoothstep(0.,max(l.pane.z,0.001),depth);
    let offset = n*rim_bend(depth);
    let bent = p-offset;
    var bed = spiral(bent,l.grid.z*(1.-0.85*rim),seed);
    if rim > 0. && l.pane.w > 0. {
        let red = texel(bent-offset*l.pane.w).r;
        let blue = texel(bent+offset*l.pane.w).b;
        bed = mix(bed,vec3f(red,bed.g,blue),rim);
    }
    let gray = dot(bed,vec3f(0.2126,0.7152,0.0722));
    let soft = mix(vec3f(gray),bed,l.average.a);
    let x = q.x/l.pane.x + 0.5;
    let y = q.y/l.pane.y;
    let slope = x + 0.14*y;
    let streak = slope - mix(-0.24,1.24,sun);
    // Colored transmitted light is bounded below, after the reflections.
    var tint = mix(soft,vec3f(l.milk.x),l.milk.y) + (seed-0.5)*l.view.w;
    tint = mix(tint,bed,0.27);
    if satin {
        let silk = exp(-15.*streak*streak);
        tint = mix(tint,l.average.rgb,0.24) + 0.09*silk - 0.1*y;
    }
    if chrome {
        let band = y - 0.085*cos(5.*slope+sun*2.);
        let gloss = 0.17*cos(band*11.) - 0.21*smoothstep(-0.06,-0.04,band)
            + 0.29*exp(-320.*streak*streak) + 0.18*smoothstep(0.,0.25,band);
        tint = mix(tint,vec3f(0.31,0.34,0.42)+l.milk.x*0.42,0.72)+gloss;
    }
    // Even a bright cell between meter points cannot burn through the label.
    let safe = select(min(tint,vec3f(0.45)),max(tint,vec3f(0.47)),l.milk.x>0.5);
    var pane = mix(safe,bed,rim*select(0.81,0.14,satin));
    let glint = (1.-smoothstep(0.,1.75,abs(depth*l.view.z-1.)))*relief;
    let gleam = mix(reflected,vec3f(1.),0.62);
    let specular = rim*(shine*0.69+light*0.18) + glint*(0.36+0.37*shine);
    pane = mix(pane,gleam,clamp(specular*select(1.,0.32,satin),-0.12,1.));
    return vec4f(mix(outside,pane,clamp(depth*l.view.z+0.5,0.,1.)),1.);
}
