struct Motion { a: vec4<f32> }
@group(0) @binding(0) var<uniform> m: Motion;
@group(0) @binding(1) var base: texture_2d<f32>;
@group(0) @binding(2) var normal_map: texture_2d<f32>;
@group(0) @binding(3) var mr: texture_2d<f32>;
@group(0) @binding(4) var smp: sampler;
struct Vout {
 @builtin(position) clip: vec4<f32>,
 @location(0) p: vec3<f32>,
 @location(1) n: vec3<f32>,
 @location(2) uv: vec2<f32>,
}
fn turn(v: vec3<f32>) -> vec3<f32> {
 let s=sin(m.a.x);let c=cos(m.a.x);
 let q=vec3<f32>(c*v.x+s*v.z,v.y,-s*v.x+c*v.z);
 let r=sin(m.a.y);let t=cos(m.a.y);
 return vec3<f32>(t*q.x-r*q.y,r*q.x+t*q.y,q.z);
}
@vertex fn vs(@location(0) p:vec3<f32>, @location(1) n:vec3<f32>, @location(2) uv:vec2<f32>, @location(3) head:f32)->Vout {
 let pivot=vec3<f32>(0.,1.36,0.);
 let q=mix(p,pivot+turn(p-pivot),head);
 let nn=normalize(mix(n,turn(n),head));
 let pos=vec2<f32>(q.x,q.y-1.455)/.245;
 return Vout(vec4<f32>(pos,.5-q.z*1.8,1.),q,nn,uv);
}
fn light(n:vec3<f32>,v:vec3<f32>,l:vec3<f32>,color:vec3<f32>,albedo:vec3<f32>,rough:f32,metal:f32)->vec3<f32>{
 let h=normalize(v+l);
 let nl=max(dot(n,l),0.);let nv=max(dot(n,v),.001);
 let nh=max(dot(n,h),.001);let vh=max(dot(v,h),0.);
 let a=rough*rough;let aa=a*a;let denom=nh*nh*(aa-1.)+1.;
 let d=aa/(3.14159*denom*denom);
 let k=(rough+1.)*(rough+1.)/8.;
 let geom=nl/(nl*(1.-k)+k)*nv/(nv*(1.-k)+k);
 let f0=mix(vec3<f32>(.04),albedo,metal);
 let f=f0+(1.-f0)*pow(1.-vh,5.);
 return color*nl*((1.-f)*(1.-metal)*albedo/3.14159+d*geom*f/max(4.*nl*nv,.001));
}
@fragment fn fs(i:Vout)->@location(0) vec4<f32>{
 let dp1=dpdx(i.p);let dp2=dpdy(i.p);let du1=dpdx(i.uv);let du2=dpdy(i.uv);
 let n0=normalize(i.n);
 let det=du1.x*du2.y-du1.y*du2.x;
 let tangent=dp1*du2.y-dp2*du1.y;
 let bitangent=dp2*du1.x-dp1*du2.x;
 var n=n0;
 let mapped=textureSample(normal_map,smp,i.uv).xyz*2.-1.;
 if abs(det)>1e-10 && dot(tangent,tangent)>1e-14 && dot(bitangent,bitangent)>1e-14 {
  let sign=select(-1.,1.,det>0.);
  let t=normalize(tangent*sign);
  let b=normalize(bitangent*sign);
  n=normalize(t*mapped.x*.55+b*mapped.y*.55+n0*mapped.z);
 }
 let c=textureSample(base,smp,i.uv).rgb;
 let material=textureSample(mr,smp,i.uv);
 let rough=clamp(material.g,.22,1.);let metal=material.b;
 let v=vec3<f32>(0.,0.,1.);
 let k=normalize(vec3<f32>(-.45,.55,.9));let fill=normalize(vec3<f32>(.7,.1,.8));
 var col=c*(.34+.12*max(n.y,0.));
 col+=light(n,v,k,vec3<f32>(2.4,2.05,1.8),c,rough,metal);
 col+=light(n,v,fill,vec3<f32>(.75,.85,1.1),c,rough,metal);
 col+=light(n,v,normalize(vec3<f32>(.4,.6,-.8)),vec3<f32>(.8,.35,1.3),c,rough,metal);
 return vec4<f32>(clamp(col,vec3<f32>(0.),vec3<f32>(1.)),1.);
}
