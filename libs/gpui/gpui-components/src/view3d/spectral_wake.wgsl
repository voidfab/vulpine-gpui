// One triangle. All distances are in fractions of the meter's height.
struct Uniforms {
    frame: vec4f,
    plot: vec4f,
    low: vec4f,
    mid: vec4f,
    high: vec4f,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> bins: array<f32>;

@vertex
fn vs_wake(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn read_bin(i: i32) -> vec3f {
    let n = 3 * clamp(i, 0, i32(u.frame.w) - 1);
    return vec3f(bins[n], bins[n+1], bins[n+2]);
}

// Cubic B-spline. Positive weights keep an interpolated ridge inside its
// neighbors' range. The actual discrete readings are drawn in front.
fn exposure(x: f32) -> vec3f {
    let a = x * u.frame.w - 0.5;
    let i = i32(floor(a));
    let f = fract(a);
    let g = 1.0 - f;
    return (read_bin(i-1)*g*g*g + read_bin(i)*(4.0-6.0*f*f+3.0*f*f*f)
        + read_bin(i+1)*(4.0-6.0*g*g+3.0*g*g*g) + read_bin(i+2)*f*f*f)/6.0;
}

fn hash(p: vec2f) -> f32 {
    let q = fract(vec3f(p.xyx)*vec3f(0.1031,0.11369,0.13787));
    let r = q + dot(q, q.yzx+19.19);
    return fract((r.x+r.y)*r.z);
}

@fragment
fn fs_wake(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let uv = position.xy/u.frame.xy;
    let p = (uv-u.plot.xy)/u.plot.zw;
    let y = 1.0-p.y;
    let t = u.frame.z;
    // A waterline below the last row: refraction affects only reflected light.
    let water = max(-y,0.0);
    let ripple = sin(180.0*water+3.0*t)*0.56 + sin(420.0*water-5.0*t)*0.44;
    let x = p.x + water*0.10*ripple;
    let e = exposure(x);
    let lift = max(e.x,max(e.y,e.z));
    let h = abs(y)*select(1.0,2.7,y<0.0);
    let hue = clamp(0.57*x+0.58*h+0.12*e.x,0.0,1.0);
    let base = mix(u.low.rgb,u.mid.rgb,smoothstep(0.04,0.56,hue));
    let tint = mix(base,u.high.rgb,smoothstep(0.51,0.96,hue));
    let head = e.x*0.87 + e.y*0.13;
    let bend = sin(x*14.0+t*2.7)*0.046 + sin(x*36.0-t*3.2)*0.023;
    let behind = e.z*0.86 + e.y*0.14;
    let gate = smoothstep(0.0,0.30,lift);
    let ray = 0.65+0.35*sin(279.0*x + 6.0*h + 2.1*t + 3.0*sin(68.0*x-t));
    var rgb = tint * (0.14 + 0.46*ray*ray) * exp(-4.1*abs(h-e.y)) * gate;
    // A fan of fine spectral contours peels away on a fast attack, then
    // converges back to one soft ribbon as the three exposures catch up.
    for (var j=0; j<6; j++) {
        let f = f32(j)/5.0;
        let ridge = mix(head,behind,f) + (0.06 + bend + f*0.11)*gate;
        let d = abs(h-ridge);
        let a = (1.0-0.68*f)*gate;
        let thread = mix(tint,u.low.rgb,0.38*f);
        rgb += thread*a*(0.10*exp(-18.0*d)+0.40*exp(-330.0*d));
        if j==0 {
            rgb += (thread+0.34)*a*(0.8*exp(-450.0*d)+0.36*exp(-48.0*d));
        }
    }
    // Drifting flecks are visible only where a peak has recently receded.
    let sky = vec2f(x*64.0,(h-0.18*t)*23.0);
    let seed = hash(floor(sky));
    let q = fract(sky) - vec2f(0.2+0.6*seed,0.2+0.6*fract(seed*37.0));
    let shed = smoothstep(0.0,0.20,e.z-e.x)*smoothstep(head,head+0.09,h);
    rgb += (tint+0.48)*shed*smoothstep(0.65,1.0,seed)*exp(-110.0*dot(q,q))
        * (1.0-smoothstep(behind+0.05,behind+0.40,h));
    rgb += u.low.rgb * (0.16+e.y*0.66)*gate*exp(-50.0*abs(y));
    let edge = min(uv,1.0-uv);
    let fade = smoothstep(0.0,0.09,edge.x)*smoothstep(0.0,0.16,edge.y);
    let power = fade * select(1.0,0.59+0.28*ripple,y<0.0);
    let ink = (1.0-exp(-rgb))*power;
    return vec4f(ink,max(ink.r,max(ink.g,ink.b)));
}
