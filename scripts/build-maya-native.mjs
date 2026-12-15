import fs from 'node:fs';
import * as T from '../prototypes/avatar-webgpu/vendor/three/build/three.module.js';
import {createMergedHairGeometry,createDrapedHoodieGeometry,createPipingGeometry,createMergedHoopsGeometry,createMergedBrowsGeometry,createHairShellGeometry,mergeGeometries} from '../assets/avatar-human/agent3/agent3-fix-geometry.js';
import {ICT_ANCHORS} from '../assets/avatar-human/agent3/agent3-tsl.js';
const root=new URL('../assets/avatar-human/ict/',import.meta.url);
const read=(name)=>fs.readFileSync(new URL(name,root));
const f32=(name)=>new Float32Array(Uint8Array.from(read(name)).buffer);
const u32=(name)=>new Uint32Array(Uint8Array.from(read(name)).buffer);
const lod=process.argv.includes('--studio')?'lod1':'lod2';
const manifest=JSON.parse(read('manifest.json')), ranges=JSON.parse(read(lod+'.morphRanges.json'));
const inter=f32(lod+'.vertices.bin'), ix=u32(lod+'.indices.bin'), mi=u32(lod+'.morphIndex.bin'), md=f32(lod+'.morphDelta.bin');
const scale=6.0, count=inter.length/12, pos=new Float32Array(count*3), nor=new Float32Array(count*3);
for(let i=0;i<count;i++){pos.set(inter.subarray(i*12,i*12+3),i*3);nor.set(inter.subarray(i*12+3,i*12+6),i*3);}
const morphs=[['eyeBlinkLeft','eyeBlinkRight'],['jawOpen'],['mouthSmileLeft','mouthSmileRight']].map(names=>{
 const out=new Float32Array(count*3);
 for(const name of names){const id=manifest.arkit52.indexOf(name);if(id<0)throw Error(name);const {offset,count}=ranges[id];for(let j=offset;j<offset+count;j++)for(let k=0;k<3;k++)out[mi[j]*3+k]+=md[j*3+k]*scale;}
 return out;
});
const head=new T.BufferGeometry();head.setAttribute('position',new T.BufferAttribute(pos,3));head.setAttribute('normal',new T.BufferAttribute(nor,3));head.setIndex(new T.BufferAttribute(ix,1));
const sphereAt=(centers,r,depth=1)=>mergeGeometries(T,centers.map(c=>({geometry:new T.SphereGeometry(r,16,12).scale(1,1,depth),matrix:new T.Matrix4().makeTranslation(...c)})));
// ICT eyelids sit at z~.094m. Fit the eyeball behind the lids, not on top.
const eyes=[ICT_ANCHORS.eyeLeft,ICT_ANCHORS.eyeRight];
const whites=eyes.map(([x,y,z])=>[x,y,z-.0065]);
const irisCenters=eyes.map(([x,y,z])=>[x,y,z+.0037]);
const pupilCenters=eyes.map(([x,y,z])=>[x,y,z+.00465]);
const glints=eyes.map(([x,y,z])=>[x-.0012,y+.0016,z+.00545]);
// Project brows onto the ACTUAL front facial surface, not a guessed plane.
const faceMesh=new T.Mesh(head,new T.MeshBasicMaterial({side:T.DoubleSide}));
faceMesh.updateMatrixWorld();
const ray=new T.Raycaster();
function frontZ(x,y){
 ray.set(new T.Vector3(x,y,.3),new T.Vector3(0,0,-1));
 return ray.intersectObject(faceMesh,false)[0]?.point.z??.085;
}
const brows=createMergedBrowsGeometry(T);
for(let i=0;i<brows.attributes.position.count;i++){
 const a=brows.attributes.position,x=a.getX(i),y=a.getY(i)+.003;
 a.setXYZ(i,x,y,frontZ(x,y)+.0020);
}
// Authored curved locks, fitted to scalp and bun; no image or billboard.
const locks=[];
function lock(points,r,segments=22){locks.push({geometry:new T.TubeGeometry(new T.CatmullRomCurve3(points.map(p=>new T.Vector3(...p))),segments,r,5,false)});}
for(const sign of [-1,1]){
 for(let i=0;i<7;i++){
  const q=i/6;
  lock([[sign*(.026+.008*q),.132,.051-.013*q],[sign*(.055+.015*q),.106,.078-.014*q],[sign*(.074+.010*q),.070,.065-.010*q],[sign*(.080+.009*q),.030,.042],[sign*(.073+.010*q),-.022,.052],[sign*(.065+.016*q),-.064+.011*q,.061]],.0010+.00025*Math.sin(i),24);
 }
 for(let i=0;i<12;i++){
  const t=i/11,theta=-.9+t*1.8;
  const x=sign*(.018+.046*t);
  lock([[x,.126,.069],[x*1.2,.143,.032],[sign*(.019+.037*t),.148,-.019],[sign*.012,.167,-.048]],.0011,16);
 }
}
for(let i=0;i<18;i++){
 const phi=i*Math.PI*2/18;
 const points=Array.from({length:9},(_,j)=>{
  const t=j/8*Math.PI,theta=phi+t*.7;
  return [Math.cos(theta)*Math.sin(t)*.041,.163+Math.cos(t)*.038,-.048+Math.sin(theta)*Math.sin(t)*.041];
 });
 lock(points,.0013,16);
}
const hairLocks=mergeGeometries(T,locks);
const shell=createHairShellGeometry(T);
const sa=shell.attributes.position;
for(let i=0;i<sa.count;i++){
 const x=sa.getX(i),y=sa.getY(i),z=sa.getZ(i);
 if(y>.073 && z>.018 && y<.151){
  const fade=Math.min(1,(y-.073)/.022)*Math.min(1,(.151-y)/.018);
  sa.setZ(i,Math.max(z,frontZ(x,y)+.003*fade));
 }
}
shell.computeVertexNormals();
const parts=[['skin',head,[0.78,0.55,0.45],morphs],['eye-white',sphereAt(whites,.0118),[.77,.73,.69]],['iris',sphereAt(irisCenters,.0046,.21),[.30,.16,.065]],['pupil',sphereAt(pupilCenters,.00215,.28),[.028,.018,.015]],['eye-glint',sphereAt(glints,.00085,.28),[.90,.92,.96]],['hair-shell',shell,[.075,.043,.03]],['hair-cards',createMergedHairGeometry(T,{cardTarget:110}),[.12,.068,.044]],['hair-locks',hairLocks,[.22,.125,.079]],['brows',brows,[.14,.074,.046]],['hoodie',createDrapedHoodieGeometry(T),[.11,.12,.16]],['piping',createPipingGeometry(T),[.48,.20,.87]],['hoops',createMergedHoopsGeometry(T),[.66,.32,.95]]];
const chunks=[], views=[], accessors=[], meshes=[], materials=[], nodes=[{name:'root',children:[]}];let size=0;
function accessor(values,dim,type=5126,limits=false){
 const a=type===5123?Uint16Array.from(values):Float32Array.from(values);const bytes=Buffer.from(a.buffer);const vi=views.length;views.push({buffer:0,byteOffset:size,byteLength:bytes.length});chunks.push(bytes);size+=bytes.length;const pad=(4-size%4)%4;if(pad){chunks.push(Buffer.alloc(pad));size+=pad;}
 const obj={bufferView:vi,componentType:type,count:a.length/dim,type:({1:'SCALAR',3:'VEC3',4:'VEC4'})[dim]};
 if(limits){obj.min=Array(dim).fill(Infinity);obj.max=Array(dim).fill(-Infinity);for(let i=0;i<a.length;i++){const k=i%dim;obj.min[k]=Math.min(obj.min[k],a[i]);obj.max[k]=Math.max(obj.max[k],a[i]);}}
 accessors.push(obj);return accessors.length-1;
}
for(const [name,g,color,morph] of parts){
 const p=Float32Array.from(g.attributes.position.array);for(let i=0;i<p.length;i++){p[i]*=scale;if(i%3===1)p[i]-=.13;}
 const n=g.attributes.normal.array, indices=g.index.array;if(g.attributes.position.count>65535 || [...indices].some(i=>i>=g.attributes.position.count))throw Error(name+' indices');
 const material=materials.length;materials.push({name,pbrMetallicRoughness:{baseColorFactor:[...color,1],metallicFactor:0,roughnessFactor:.75},doubleSided:true});
 const primitive={attributes:{POSITION:accessor(p,3,5126,true),NORMAL:accessor(n,3)},indices:accessor(indices,1,5123),material};
 // Reuse the original Agent 3 lip/cheek landmark bands as vertex tint.
 if(name==='skin'){
  const smooth=(a,b,x)=>{const t=Math.min(1,Math.max(0,(x-a)/(b-a)));return t*t*(3-2*t);};
  const tint=new Float32Array(pos.length);
  for(let i=0;i<count;i++){
   const [x,y,z]=pos.subarray(i*3,i*3+3);
   const front=smooth(.45,.75,nor[i*3+2]);
   const lipWidth=1-smooth(.019,.028,Math.abs(x));
   const lipShape=1-smooth(.004,.010,Math.abs(y+.036+.002*Math.cos(x*95)));
   const lip=lipWidth*lipShape*front;
   const cheek=smooth(-.03,-.005,y)*(1-smooth(.02,.045,y))*smooth(.018,.04,Math.abs(x))*(1-smooth(.05,.067,Math.abs(x)))*front;
   const eyeShadow=Math.exp(-((Math.abs(x)-.033)**2/.00022+(y-.045)**2/.000055))*front;
   const freckle=(Math.sin(x*2190+y*1793+z*777)*Math.sin(y*2401-z*3123)>.80?0.14:0)*cheek;
   tint.set([1-.06*lip-.15*eyeShadow-freckle,1-.35*lip-.16*cheek-.19*eyeShadow-freckle,1-.22*lip-.06*cheek-.16*eyeShadow-freckle],i*3);
  }
  primitive.attributes.COLOR_0=accessor(tint,3);
 }
 const mesh={name,primitives:[primitive]};
 if(morph){primitive.targets=morph.map(m=>({POSITION:accessor(m,3,5126,true)}));mesh.weights=[0,0,0];mesh.extras={targetNames:['blink','mouthOpen','smile']};}
 nodes[0].children.push(nodes.length);nodes.push({name,mesh:meshes.length});meshes.push(mesh);
}
const animations=[
 ['idle',4,[[0,0,0],[0,0,.08],[1,0,.08],[0,0,.08],[0,0,0]],[-.04,.04,.03,-.02,-.04]],
 ['talking',1,[[0,.1,.2],[0,.85,.1],[0,.25,.2],[0,.65,.2],[0,.1,.2]],[-.04,.04,-.02,.02,-.04]],
 ['happy',2,[[0,.1,.3],[.3,.15,1],[0,.15,1],[.3,.15,1],[0,.1,.3]],[-.04,.04,0,-.04,-.04]],
 ['thinking',3,[[0,0,0],[0,0,0],[.85,0,0],[0,0,0],[0,0,0]],[-.08,.08,.08,.04,-.08]]
].map(([name,d,weights,yaw])=>{
 const input=accessor([0,d*.38,d*.43,d*.49,d],1,5126,true);
 const samplers=[{input,output:accessor(weights.flat(),1),interpolation:'LINEAR'},{input,output:accessor(yaw.flatMap(a=>[0,Math.sin(a/2),0,Math.cos(a/2)]),4),interpolation:'LINEAR'}];
 return {name,samplers,channels:[{sampler:0,target:{node:1,path:'weights'}},{sampler:1,target:{node:0,path:'rotation'}}]};
});
const doc={asset:{version:'2.0',generator:'TARA Maya native preview from ICT and existing Agent 3 geometry'},scene:0,scenes:[{nodes:[0]}],nodes,meshes,materials,animations,accessors,bufferViews:views,buffers:[{byteLength:size}]};
let j=Buffer.from(JSON.stringify(doc));j=Buffer.concat([j,Buffer.alloc((4-j.length%4)%4,32)]);
const bin=Buffer.concat(chunks), h=Buffer.alloc(12), jh=Buffer.alloc(8), bh=Buffer.alloc(8);
h.write('glTF');h.writeUInt32LE(2,4);h.writeUInt32LE(28+j.length+bin.length,8);jh.writeUInt32LE(j.length);jh.write('JSON',4);bh.writeUInt32LE(bin.length);bh.write('BIN\0',4);
const out=Buffer.concat([h,jh,j,bh,bin]);fs.writeFileSync(new URL('../assets/avatars/'+(lod==='lod1'?'maya-studio':'maya')+'.glb',import.meta.url),out);
console.log(JSON.stringify({bytes:out.length,parts:parts.length,triangles:parts.reduce((sum,p)=>sum+p[1].index.count/3,0),faceTriangles:ix.length/3,morphs:3}));
