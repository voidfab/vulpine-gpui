// The moon is a reflection in the water, never a second layer over the fish.
struct Light {
    screen: vec4f,
    sky: vec4f,
    horizon: vec4f,
    optics: vec4f,
    warmth: vec4f,
    bank: vec4f,
}
@group(0) @binding(0) var cells: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: Light;
@group(0) @binding(2) var reflection: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1.,3.,i==1u), select(-1.,3.,i==2u), 0., 1.);
}

fn tap(p: vec2i) -> vec3f {
    return textureLoad(cells,clamp(p,vec2i(0),vec2i(textureDimensions(cells))-1),0).rgb;
}

// Dimensionless reflected light only; no color or grading at this stage.
@fragment fn fs_sky(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let dims = ceil(u.screen.xy/4.);
    let uv = pos.xy/dims;
    let aspect = dims.x/dims.y;
    let t = u.screen.z;
    let row = uv.y*dims.y;
    let wind = sin(row*0.53+t*1.3+uv.x*7.)+0.5*sin(row*1.7-t*2.4+uv.x*21.);
    let x = (uv.x-0.66)*aspect + (0.003+0.048*uv.y)*wind;
    let reflected = vec2f(x, uv.y-0.20);
    let halo = exp(-6.5*length(reflected));
    let path = exp(-abs(x)*12.)*exp(-abs(reflected.y)*2.8);
    let facets = smoothstep(0.66,1.43,wind)*path;
    let disc = 1.-smoothstep(0.053,0.063,length(reflected));
    let cloud = 0.5+0.5*sin(uv.x*9.+wind*0.2+uv.y*5.+t*0.17);
    return vec4f(halo,facets,disc,cloud);
}

@fragment fn fs_pond(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    let uv = pos.xy/u.screen.xy;
    let ink = tap(p);
    let near = (tap(p+vec2i(2,0))+tap(p-vec2i(2,0))+tap(p+vec2i(0,2))+tap(p-vec2i(0,2)))*0.25;
    let ground = u.bank.rgb;
    let dark = 1.-smoothstep(0.25,0.8,ground.g);
    let sky = mix(u.sky.rgb,u.horizon.rgb,uv.y);
    let mass = smoothstep(0.03,0.41,length(ink-ground));
    let field = textureLoad(reflection,p/4,0);
    let halo = field.r;
    let facets = field.g;
    let disc = field.b;
    let cloud = (field.a-0.5)*0.08;
    let fog = u.horizon.a*(0.27+cloud-0.19*uv.y);
    let mirror = u.sky.a*(0.05+0.14*(1.-uv.y)+0.32*halo+cloud);
    let glint = (facets*0.47+0.37*disc+0.16*halo)*(0.18+u.optics.x);
    let light = mix(sky*0.33,sky,dark);
    var water = mix(ground,light,mirror+fog);
    water += glint*mix(vec3f(0.42),sky,dark);
    var c = ink + (water-ground)*(1.-mass);
    c += (near-ground)*0.15*u.optics.y*(1.-mass);
    c = mix(c,vec3f(dot(c,vec3f(0.2126,0.7152,0.0722))),u.optics.z);
    c = (c-0.35)*u.warmth.a+0.35;
    let edge = uv-0.5;
    c *= mix(vec3f(1.),u.warmth.rgb*u.optics.w,0.48+dark*0.52);
    c *= 1.-u.bank.a*dot(edge,edge)*2.;
    c = clamp(c,vec3f(0.),vec3f(1.));
    if u.screen.w>0. {
        c = select(c/12.92,pow((c+0.055)/1.055,vec3f(2.4)),c>vec3f(0.04045));
    }
    return vec4f(c,1.);
}
