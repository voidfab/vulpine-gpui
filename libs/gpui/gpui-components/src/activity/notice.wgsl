struct U {
    scale: vec4f,
    a: vec4f,
    b: vec4f,
    light: vec4f,
    stage: vec4f,
}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage,read> line: array<f32>;

@vertex fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let pos = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(pos*2.-1.,0.,1.);
}
fn rounded(p:vec2f,b:vec4f,r:f32)->f32 {
    let q = abs(p-b.xy)-b.zw+r;
    return length(max(q,vec2f(0.))) + min(max(q.x,q.y),0.) - r;
}
fn pill_card(p:vec2f)->f32 {
    return smin(rounded(p,u.a,u.a.w),rounded(p,u.b,min(19.,u.b.w)),u.scale.z);
}
fn trace(p:vec2f)->vec3f {
    let x = clamp((p.x-45.)/254.,0.,1.)*160.;
    let i = min(159u,u32(x))*2u;
    let point = mix(vec2f(line[i],line[i+1u]),vec2f(line[i+2u],line[i+3u]),x-f32(i/2u));
    let slope=(line[i+2u]-line[i])*(160./254.);
    let d = abs(p.y-93.-point.x)*inverseSqrt(1.+slope*slope);
    let trail = u.light.w-point.y;
    let gain = smoothstep(-0.012,0.,trail)*(1.-smoothstep(125.,128.,abs(p.x-172.)));
    let core = (1.-smoothstep(0.45,1.4,d))*gain;
    let glow = exp(-0.08*d*d)*gain;
    let lamp = exp(-abs(trail)*85.-0.12*d*d)*step(abs(p.x-172.),127.);
    let baseline = (1.-smoothstep(0.,1.,d))*step(abs(p.x-172.),127.);
    return u.light.rgb*(core*0.65+glow*0.35+baseline*0.16)+vec3f(lamp*0.63);
}
@fragment fn plate(@builtin(position) pixel:vec4f)->@location(0) vec4f {
    let p=pixel.xy*u.scale.xy;
    let d=pill_card(p);
    let tint=u.light.rgb;
    let aa=u.scale.y;
    let inside=1.-smoothstep(-aa,aa,d);
    let light=1.-smoothstep(0.,14.,max(d,0.));
    let rim=1.-smoothstep(0.,aa*2.,abs(d+aa));
    let depth=clamp((p.y-14.)/u.b.w,0.,1.);
    let surface=vec3f(0.045,0.05,0.085)+0.048*(1.-depth);
    let motion=smoothstep(0.74,0.98,u.scale.w);
    let sheen=exp(-0.03*abs(p.x-40.-u.scale.w*254.));
    var color=surface+tint*(0.11*light+0.16*sheen)*(1.-depth*0.65);
    color+=rim*(vec3f(0.13)+tint*(0.28+0.6*sheen));
    if motion>0. && inside>0. {
        let slot=clamp(round((p.x-286.)/12.+u.stage.y-1.),0.,u.stage.y-1.);
        let pos=vec2f(286.+12.*(slot-u.stage.y+1.),42.);
        let delta=length(p-pos);
        let value=select(0.12,0.94,slot<=u.stage.x);
        let lamp=tint*value*(1.-smoothstep(1.7,2.7,delta)+0.35*exp(-delta*delta*0.04));
        color+=motion*(lamp+trace(p));
    }
    let halo=0.26*light*light;
    return mix(vec4f(tint*halo,halo),vec4f(color,1.),inside);
}
