// SiriWave mirrored curves, src/ios9-curve.ts. MIT, Copyright (c) 2020
// Flavio Maria De Stefano (LICENSE-siriwave). The ribbon optics are new.
fn silk_attenuate(x: f32) -> f32 {
    let a = 4.0 / (4.0 + x*x);
    return (a*a)*(a*a);
}

// Five slots per curve after the six settings. Empty lanes have zero gain.
fn silk_word(i: u32) -> f32 {
    return u.p[i / 4u][i % 4u];
}

// x: mirrored trace, y: its local envelope before the zero crossings.
fn silk_height(x: f32) -> vec2f {
    var height = vec2f(0.);
    for (var i = 6u; i < 31u; i += 5u) {
        let gain = silk_word(i + 4u);
        if gain > 0.0 {
            let p = x * silk_word(i) - silk_word(i + 1u);
            let wave = abs(sin(p * silk_word(i + 2u) - silk_word(i + 3u)));
            height += gain * vec2f(wave,1.) * silk_attenuate(p);
        }
    }
    return height * silk_attenuate(x * 0.08);
}

// Opposite threads cross over and under one another while thinking.
// This is independent of the voice trace, which sleeps at silence.
fn silk_knot(q: vec2f, phase: f32, px: f32) -> vec3f {
    let window = sstep(0.8,0.18,abs(q.x));
    let a = q.x*7.2 - phase;
    let path = 0.38 * sin(a) * window;
    let d = abs(vec2f(q.y) - vec2f(path,-path));
    let front = 0.5 + 0.5*cos(a);
    let thread = exp(-d / max(0.013,px*0.88));
    let highlight = thread * vec2f(0.7+front,1.7-front);
    let glow = exp(-9.*d);
    let folds = exp(-abs(abs(q.y)-0.64*abs(path))*50.);
    return window*(C_thread()*(highlight.x+highlight.y)
        + 0.78*(C_ink()*glow.x+C_fold()*glow.y)+0.27*folds*C_fold());
}

fn orb(fc: vec2f) -> vec4f {
    let live = min(1.0, P_listen() * u.input_level + P_talk() * u.output_level);
    let p = orb_uv(fc) / (0.885 + 0.024 * live + 0.014 * P_kick());
    let r = length(p);
    let px = 2.3 / max(1.0, min(u.res.x, u.res.y));
    let cover = 1.0 - sstep(1.0-px,1.0+px,r);
    if cover <= 0.0 { return vec4f(0.0); }
    // A quiet enamel plate is still visible without a trace. A moving
    // glint shows thinking without inventing a voice signal.
    let z = sqrt(max(0.0,1.0-r*r));
    let rim = pow(r, 9.0);
    let light = clamp(0.5 + 0.5*dot(p, vec2f(cos(P_orbit()),sin(P_orbit()))),0.0,1.0);
    var col = C_deep() * (0.35 + 0.7*z) + C_ink() * (0.055 + 0.16*live) * z;
    col += C_ink() * rim * (0.27 + 0.6*light*light);
    let lens = exp(-abs(r-0.925)*68.0);
    col += C_thread() * lens * (0.18 + 0.23 * P_think() + 0.22 * light);
    // A reflection moves across the enamel, not the audio trace. The voice
    // can be silent for a whole turn; the support line must then stay flat.
    if P_listen() > 0. {
        let drift = 0.52*sin(1.71*u.time) + 0.14*sin(3.13*u.time);
        let pane = p.x + 0.48*p.y + 0.37*(1.-z) - drift;
        let fold = exp(-pane*pane*12.) + 0.53*exp(-abs(pane-0.36)*29.);
        let glaze = (0.32+0.68*z)*(1.-smoothstep(0.74,0.94,r));
        col += C_fold() * P_listen() * (1.-0.70*live) * glaze * 0.205*fold;
    }
    let q = p * (1.0 - 0.16*z);
    let edge = 1.0 - sstep(0.66,0.985,abs(p.x));
    col += C_thread() * (0.46 - 0.38*P_think()) * edge * exp(-abs(q.y)*min(150.0, 1.15/px));
    if P_think() > 0.0 {
        col += P_think()*silk_knot(q,P_orbit()*4.2,px);
    }
    let band = silk_height(q.x * (19.0 - 3.0*P_talk())) * P_height() * edge;
    if band.y > 0.00001 {
        // Delicate overlaid folds, one contour for each side of the line.
        let h = 0.71 * (1.0 - exp(-band.x));
        let d = abs(q.y - h*P_talk()*0.26*sin(5.0*q.x + P_orbit()));
        let line = abs(d-h);
        let ink = mix(C_ink(), C_fold(), sstep(-0.12,0.12,q.y));
        let fill = 1.0 - sstep(h-px,h+px,d);
        let folds = 0.5 + 0.5*cos(18.0*d/(0.1+h) - 2.0*q.x);
        // Tying the glow to the instantaneous height cut a dark vertical
        // seam through a ringing lobe each time it crossed the support.
        let wake = exp(-line*14.0);
        let bridge = exp(-d*12.)*(1.-sstep(0.,0.08,h));
        let wire = 1.0 - sstep(0.0,px+0.01,line);
        col += sstep(0.0,0.10,band.y) * (ink * (fill*(0.45+0.3*folds) + 0.48*wake)
            + C_thread()*(wire*0.74 + 0.29*bridge));
    }
    return vec4f(min(col,vec3f(1.0))*cover,cover);
}
