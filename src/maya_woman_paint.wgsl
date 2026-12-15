struct Placement { rect:vec4<f32>, viewport:vec2<f32>, linear:f32, opacity:f32 }
var<immediate> p:Placement;
@group(0) @binding(0) var picture:texture_2d<f32>;
@group(0) @binding(1) var smp:sampler;
struct Out { @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> }
@vertex fn vs(@builtin(vertex_index) i:u32)->Out{
 let uv=vec2<f32>(f32(i&1u),f32(i>>1u));
 let v=(p.rect.xy+uv*p.rect.zw)/p.viewport*2.-1.;
 return Out(vec4<f32>(v.x,-v.y,0.,1.),uv);
}
@fragment fn fs(i:Out)->@location(0) vec4<f32>{
 let c=textureSample(picture,smp,i.uv);
 let a=(1.-smoothstep(.965,1.,length(i.uv*2.-1.)))*p.opacity;
 let rgb=c.rgb+vec3<f32>(.020,.017,.026)*(1.-c.a);
 let out=select(pow(max(rgb,vec3<f32>(0.)),vec3<f32>(1./2.2)),rgb,p.linear>.5);
 return vec4<f32>(out*a,a);
}
