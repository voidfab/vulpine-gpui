// Liquid: adapted from orb's effect.wgsl (MIT, Copyright (c) 2026 LerSent001,
// LICENSE-orb). The field is shared across the layers; the outer plate,
// dispersion, state choreography and voice modulation are new.
fn liquid_siri(q: vec2f, t: f32, lift: f32, blur: f32) -> vec3f {
    let window = cos(1.5707963 * min(abs(q.x)*0.9, 1.0));
    let amp = (0.24 + 0.075*P_ridge() + 0.23*lift) * window * window;
    let crest = amp * sin(q.x*1.1 + 2.4*t);
    let separation = (1.85 + 0.2*P_warp() + 0.28*sin(t*0.51)) * P_fold();
    let lines = amp * sin(vec4f(q.x + 2.4*t) + vec4f(-1.,0.34,-0.34,1.)*separation);
    let d = vec4f(q.y) - lines;
    let soft = max(0.006, P_width() + blur);
    let band = max(vec4f(0.), max(vec4f(q.y)-max(lines,vec4f(crest)),min(lines,vec4f(crest))-vec4f(q.y)));
    let w = 0.018 / (sqrt(d*d+vec4f(soft*soft))+0.017) + 0.015 / (band+0.072);
    let power = w*w;
    let ink = (C_a()*power.x+C_b()*power.y+C_c()*power.z+C_d()*power.w) / max(0.0001,dot(power,vec4f(1.)));
    let core = exp(-pow(abs(q.y - crest),2.0) / (0.00038 + soft*soft));
    return (ink*(1.0-exp(-0.75*dot(w,vec4f(1.)))) + 0.42*C_high()*core) * window;
}

fn liquid_spectrum(p: vec2f, t: f32, lift: f32, blur: f32) -> vec3f {
    let x = p.x*2.15;
    let bell = pow(4.0/(4.0+x*x),4.0);
    let offset = vec3f(-1.2,0.45,2.05);
    let breathing = 0.82 + 0.18*sin(vec3f(t*0.48)+offset*0.7);
    let wave = abs(sin(vec3f(0.82,1.,1.17)*x*(0.72+0.095*P_warp())-1.36*t+offset));
    let h = bell*(0.27+0.29*P_ridge()+0.4*lift)*breathing*vec3f(0.72,1.,0.82)*(0.28+0.72*wave);
    let d = vec3f(abs(p.y)) - h;
    let width = P_width() + blur;
    let l = (1.-smoothstep(vec3f(-width),vec3f(width),d))*smoothstep(vec3f(0.),vec3f(0.05),h);
    let line = exp(-abs(d)*min(80.,1./width))*l;
    let light = l*0.63 + line*0.73;
    return C_b()*light.x+C_c()*light.y+C_d()*light.z+C_a()*bell*exp(-p.y*p.y/0.00072);
}

fn liquid_aurora(p: vec2f, t: f32, lift: f32, field: vec2f) -> vec3f {
    let offset = vec3f(-0.72,0.,0.72);
    let drift = t*0.18 + offset*2.5;
    let sweep = sin(p.x*(2.+P_warp()*0.13)+drift+offset*6.)*0.25
        + sin(p.x*3.7+drift*1.3+offset*4.)*0.12 + sin(p.x*7.2+drift*0.7+offset*8.)*0.055;
    let dist = p.y - (offset*0.46 + sweep*(1.+0.65*lift) + (field.x-0.5)*0.38);
    let glow = exp(-dist*dist*(13.-5.*P_ridge()))*(0.44+0.56*field.x);
    let stream = 0.25 + 0.75*ridge_s(field,P_sharp());
    return C_a()*(0.22+0.11*p.y) + (C_b()*glow.x + C_c()*glow.y + C_d()*glow.z)*stream;
}

// Two caustic folds roll in opposite directions through the liquid.
// The front surface pinches where the two currents meet.
fn eddy(q: vec2f, t: f32, grain: f32, side: f32, ink: vec3f) -> vec3f {
    let x = q.x*side;
    let taper = sstep(0.94,0.12,abs(x));
    let roll = sin(6.6*x + 2.1*t + side*0.65);
    let y = (0.375 + 0.095*roll + 0.085*(grain-0.5)) * taper;
    let d = side*q.y - y;
    let width = 0.022 + 0.015 * (1.+roll);
    let strand = exp(-d*d / (width*width));
    let fringe = exp(-abs(d - 0.064)*60.);
    let glow = exp(-abs(d)*8.);
    return taper*(C_high()*(0.84*strand+0.21*fringe) + ink*(0.69*glow+0.36*strand));
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let t = P_speed();
    let lift = clamp(P_listen()*u.input_level + P_talk()*u.output_level + P_kick()*0.4,0.,1.);
    let radius = P_radius() + lift*0.026;
    let radial = uv / max(0.00001,length(uv));
    let tangent = vec2f(-radial.y, radial.x);
    let angle = atan2(uv.y,uv.x+1e-8);
    let ripple = sin(angle*3.+t*0.83)+0.45*sin(angle*5.-t);
    let r = length(uv) / (radius * (1.+P_contour()*ripple));
    let aa = max(0.01, 1.1/min(u.res.x,u.res.y));
    if r >= 1.+aa { return vec4f(0.); }
    let cover = 1.-sstep(1.-aa,1.+aa,r);
    let frost = P_sigma() * (1.-0.92*P_talk()*u.output_level);
    let field = fbm_blurred(uv*P_density()+vec2f(0.17*t,-0.11*t),frost);
    let n = radial + tangent * ((field.x-0.5)*P_warp()*0.10+0.06*ripple);
    let edge = clamp(1.-(1.-r)/P_bezel(),0.,1.);
    let bend = (1.-sqrt(1.-edge*edge))*P_bend();
    let z = sqrt(max(0.,1.-r*r));
    let p = (uv/radius - n*bend + tangent*(field.x-0.5)*P_twist()*0.15) / (0.74 + P_zoom()*0.34);
    let q = vec2f(p.x,p.y*(1.+0.15*cos(t*0.67)*P_breath()));
    var body: vec3f;
    if P_program() < 0.5 {
        body = liquid_siri(q,t,lift,frost*0.4);
    } else if P_program() < 1.5 {
        body = liquid_spectrum(q,t,lift,frost*0.33);
    } else {
        body = liquid_aurora(q*1.28,t,lift,field);
    }
    let turn = P_think();
    let spiral = t*2.4;
    let roll = 0.34*sin(spiral) + 0.76*(1.-r);
    let vortex = mat2x2f(cos(roll),sin(roll),-sin(roll),cos(roll))*p;
    if turn > 0.0 {
        let caustics = eddy(vortex,spiral,field.x,1.,C_b()) + eddy(vortex,spiral,field.x,-1.,C_c());
        body = mix(body,body*0.36 + caustics*0.89,turn);
    }
    let shadow = mix(C_d(),C_glow(),sstep(-0.85,0.85,uv.y));
    let cloud = step_s(field,0.26,0.69);
    let veins = pow_s(field,2.6);
    let light = dot(n,vec2f(-0.66,0.75));
    let caustic = exp(-abs(r-0.86+0.045*cloud)*52.) * (0.15+0.62*pow(max(-light,0.),4.));
    let spec = pow(clamp(abs(light),0.,1.),6.+19.*P_shade());
    let rim = exp(-abs(r-0.975)*60.);
    let glint = exp(-abs(r-0.93)*24.)*spec;
    let dispersion = mix(C_b(),C_c(),0.5+0.5*sin(5.*angle+t))*P_chroma();
    let charge = 0.5 + 0.5*cos(2.*angle-t*1.7);
    var col = shadow*(0.028+0.18*frost + 0.08*cloud+0.12*veins) + body*(0.45+0.64*z)*P_exposure();
    col += C_glow()*P_edge()*(0.1 + 0.3*P_think()*charge + 0.23*lift)*pow(r,4.);
    col += (dispersion + C_high()*0.45)*(caustic + rim*(0.33+0.67*spec) + glint)*(1.-0.22*turn);
    col += C_high() * pow(max(0.,dot(vec3f(uv/radius,z),vec3f(-0.45,0.55,0.70))),45.)*0.19;
    let film = col / (1. + 0.27*col);
    return vec4f(clamp(film,vec3f(0.),vec3f(1.))*cover,cover);
}
