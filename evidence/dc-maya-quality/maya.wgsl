struct Params { motion: vec4<f32>, weights: vec4<f32> }
@group(0) @binding(0) var<uniform> u: Params;
struct Out {
 @builtin(position) clip: vec4<f32>,
 @location(0) normal: vec3<f32>,
 @location(1) color: vec3<f32>,
 @location(2) @interpolate(flat) kind: f32,
 @location(3) point: vec2<f32>,
}
fn yaw(v: vec3<f32>) -> vec3<f32> {
 let s=sin(u.motion.x); let c=cos(u.motion.x);
 return vec3<f32>(c*v.x+s*v.z,v.y,-s*v.x+c*v.z);
}
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) color: vec3<f32>,
 @location(3) kind: f32, @location(4) blink: vec3<f32>, @location(5) jaw: vec3<f32>, @location(6) smile: vec3<f32>) -> Out {
 let v=yaw(p+blink*u.weights.x+jaw*u.weights.y+smile*u.weights.z);
 var o: Out;
 o.point=vec2<f32>(v.x,v.y+u.motion.y)*.84;
 o.clip=vec4<f32>(o.point, .5-v.z*.25, 1.);
 o.normal=yaw(n); o.color=color; o.kind=kind;
 return o;
}
@fragment fn fs(o: Out)->@location(0) vec4<f32> {
 if dot(o.point,o.point)>1. { discard; }
 let n=normalize(o.normal);
 let key=normalize(vec3<f32>(-.42,.55,.72));
 let fill=normalize(vec3<f32>(.6,.18,.78));
 let nd=dot(n,key); let d=max(nd,0.);
 let skin=o.kind==1.; let hair=o.kind==2.;
 let wrap=select(d,max(nd+.28,0.)/1.28,skin);
 let ambient=select(.45,.66,hair);
 let rim=pow(1.-abs(n.z),3.);
 let gloss=pow(max(dot(n,normalize(vec3<f32>(-.2,.65,.73))),0.),select(45.,14.,hair))*select(.025,.10,hair);
 var col=o.color*(ambient+.55*wrap+.19*max(dot(n,fill),0.))+vec3<f32>(.07,.025,.13)*rim+gloss;
 if skin { col+=vec3<f32>(.035,.005,0.)*(1.-d); }
 return vec4<f32>(clamp(col,vec3<f32>(0.),vec3<f32>(1.)),1.);
}
