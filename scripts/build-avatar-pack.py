#!/usr/bin/env python3
"""Generate the original local GLB character pack, with a uniform facial animation contract.

Geometry (Agent2 scope): smooth high-resolution bodies, a kidney-indented
Bean (not an egg), a lobed Cloud built from overlapping puffs, inset eyes
with a raised glint, and three nested cheek layers (cheek / cheek_mid /
cheek_core) so materials can gradient the blush. Animation clips are the Agent4 eased contract (idle/talking/happy/
thinking, 280ms crossfade); palette/material factors belong to the
materials lane.
"""
import json, math, struct
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]/"assets"/"avatars"
ROOT.mkdir(exist_ok=True)
NAMES=["pebble","cloud","bean","star","droplet","cube","triangle","frog","heart"]
PALETTES=[[239,235,226],[244,191,52],[237,91,106],[241,135,55],[97,190,121],[71,147,221],[171,104,211],[116,112,131]]
# Per-shape body radii; also used to seat the face on the front surface so
# eyes/cheeks/mouth sit inset instead of floating proud of the body.
RADII={
    "pebble":(.84,.72,.62),"cloud":(.68,.58,.48),"bean":(.70,.88,.58),
    "star":(.80,.84,.60),"droplet":(.76,.88,.60),"cube":(.78,.82,.62),
    "triangle":(.82,.84,.60),"frog":(.86,.72,.60),"heart":(.80,.82,.60),
}
def smoothstep(a,b,x):
    t=min(1.,max(0.,(x-a)/(b-a)))
    return t*t*(3-2*t)
# Animation contract (Agent4, 2026-12-14): clip names idle/talking/happy/
# thinking, morph order blink/mouthOpen/smile on every face mesh. Clips are
# authored as eased analytic curves and sampled densely (30-70ms) into
# LINEAR keys, so the native CPU sampler and Three.js both reproduce the
# easing without CUBICSPLINE tangent support. Every clip loops seamlessly
# (first frame == last frame). Crossfade between poses is 280ms and the
# reduced-motion freeze frame is FROZEN_TIME[pose]; both are mirrored in
# src/avatar3d.rs and prototypes/avatar-webgpu/avatar-animations.js.
TAU=2*math.pi
CLIP_DURATION={"idle":3.6,"talking":0.9,"happy":1.2,"thinking":2.8}
CLIP_STEP={"idle":0.06,"talking":0.03,"happy":0.04,"thinking":0.07}
FROZEN_TIME={"idle":0.9,"talking":0.09,"happy":0.3,"thinking":1.26}
CROSSFADE_MS=280
def _clamp01(x): return min(1.,max(0.,x))
def _smooth(a,b,x):
    t=_clamp01((x-a)/(b-a)); return t*t*(3-2*t)
def _bump(u,center,width):
    # Raised-cosine pulse, wrap-aware so pulses on the loop seam stay smooth.
    d=abs(u-center); d=min(d,1-d)/(width/2)
    return 0. if d>=1 else .5+.5*math.cos(math.pi*d)
def _plateau(u,a,b,c,d): return _smooth(a,b,u)*(1-_smooth(c,d,u))
def _quat(yaw,pitch,roll):
    # q = qy(yaw) * qx(pitch) * qz(roll), glTF [x,y,z,w] order.
    cy,sy=math.cos(yaw/2),math.sin(yaw/2)
    cx,sx=math.cos(pitch/2),math.sin(pitch/2)
    cz,sz=math.cos(roll/2),math.sin(roll/2)
    return [cy*sx*cz+sy*cx*sz, sy*cx*cz-cy*sx*sz,
            cy*cx*sz-sy*sx*cz, cy*cx*cz+sy*sx*sz]
def clip_frame(name,u):
    """One eased frame at loop phase u in [0,1]: morph weights
    [blink,mouthOpen,smile], root translation/rotation/scale, gaze offset."""
    s=math.sin
    if name=="idle":  # 3.6s breath: bob + sway + one ~200ms blink
        blink=_bump(u,.74,.055)
        weights=[blink,.02,.14+.05*s(TAU*u+.4)]
        trans=[.020*s(TAU*u+.9),.030*s(TAU*u),0.]
        rot=_quat(.10*s(TAU*u+.5),.018*s(2*TAU*u),.028*s(TAU*u+1.2))
        sy=1+.016*s(TAU*u-.6); scale=[1-.009*s(TAU*u-.6),sy,1-.009*s(TAU*u-.6)]
        gaze=[.018*s(TAU*u+.5),.008*s(2*TAU*u),0.]
    elif name=="talking":  # 0.9s, four uneven syllable mouth pulses
        mouth=min(.95,.14+.78*_bump(u,.10,.16)+.48*_bump(u,.32,.14)
                  +.68*_bump(u,.54,.16)+.38*_bump(u,.76,.14))
        weights=[.9*_bump(u,.90,.07),mouth,.30+.06*s(2*TAU*u)]
        trans=[.008*s(TAU*u),.014*s(2*TAU*u),0.]
        rot=_quat(.055*s(TAU*u),.040*s(2*TAU*u),.020*s(2*TAU*u+1.))
        sy=1+.010*s(2*TAU*u); scale=[2-sy,sy,2-sy]
        gaze=[.012*s(TAU*u),0.,0.]
    elif name=="happy":  # 1.2s, two hops: squash on landing, stretch at apex
        land=min(1.,_bump(u,0,.18)+_bump(u,.5,.18))
        apex=_bump(u,.25,.22)+_bump(u,.75,.22)
        weights=[.38*apex,.22+.18*apex,.88]
        trans=[.015*s(TAU*u),.17*s(TAU*u)**2,0.]
        rot=_quat(.10*s(TAU*u+.7),.02*land-.03*apex,.085*s(TAU*u))
        scale=[1+.10*land-.05*apex,1-.15*land+.09*apex,1+.10*land-.05*apex]
        gaze=[0.,.015*apex,0.]
    else:  # thinking 2.8s: eased tilt + gaze up-side, hold, slow blink, return
        env=_plateau(u,.10,.30,.78,.96)
        weights=[_bump(u,.58,.09),.06*env,.04*(1-env)]
        trans=[.025*env,.012*s(TAU*u)-.015*env,0.]
        rot=_quat(.30*env,-.11*env,.17*env)
        sy=1+.008*s(TAU*u); scale=[2-sy,sy,2-sy]
        gaze=[.050*env,.032*env,0.]
    return weights,trans,rot,scale,gaze
def body(shape,x,y,z):
    a=math.atan2(y,x); r=math.hypot(x,y)
    rx,ry,rz=RADII[shape]
    f=1
    if shape=="cloud": f=1+.04*math.cos(5*a)*r
    elif shape=="star": f=1+.16*math.cos(5*a-math.pi/2)*r**1.5
    elif shape=="triangle": f=1+.15*math.cos(3*a-math.pi/2)*r**1.5
    elif shape=="cube":
        f=1/max(.62,(abs(math.cos(a))**4+abs(math.sin(a))**4)**.25)
    elif shape=="heart": f=1+(.10*math.sin(a)-.10*math.cos(2*a))*r
    xx=x*rx*f; yy=y*ry*f; zz=z*rz
    if shape=="cloud":
        zz*=1+.05*math.cos(5*a)*r
        if yy<-.42: yy=-.42+(yy+.42)*.55  # soft flat base under the puffs
    if shape=="bean":
        # De-egg: narrower top lobe, fuller bottom lobe, curved centreline,
        # and a smooth concave kidney indent on the +x side at mid-height.
        width=1-.13*smoothstep(0,1,y)+.04*smoothstep(0,-1,y)
        xx=xx*width+.15*y*y-.03
        xx-=.24*math.exp(-((y-.03)/.38)**2)*max(0.,x)**2
        zz*=1-.08*smoothstep(0,1,y)
    if shape=="droplet":
        xx*=1-.28*smoothstep(-.2,1,y); yy*=1.05
        zz*=1-.15*smoothstep(0,1,y)
    if shape=="pebble" and yy<-.45: yy=-.45+(yy+.45)*.55
    return (xx,yy,zz)
def face_z(shape,x,y):
    """Approximate front-surface z of the body ellipsoid at (x,y)."""
    rx,ry,rz=RADII[shape]
    return rz*math.sqrt(max(.05,1-(x/rx)**2-(y/ry)**2))
def sphere(transform,n=22,m=32):
    pts=[]; idx=[]
    for i in range(n+1):
        t=math.pi*i/n
        for j in range(m+1):
            p=2*math.pi*j/m
            pts.append(transform(math.sin(t)*math.cos(p),math.cos(t),math.sin(t)*math.sin(p)))
    for i in range(n):
        for j in range(m):
            a=i*(m+1)+j;b=a+m+1
            idx.extend([a,b,a+1,a+1,b,b+1])
    # Smooth normals, including welded seam and poles. Orient outward.
    normals=[[0.,0.,0.] for _ in pts]
    center=[sum(p[k] for p in pts)/len(pts) for k in range(3)]
    for i in range(0,len(idx),3):
        ia,ib,ic=idx[i:i+3];a,b,c=[pts[j] for j in (ia,ib,ic)]
        u=[b[k]-a[k] for k in range(3)];v=[c[k]-a[k] for k in range(3)]
        w=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
        if sum(w[k]*(a[k]-center[k]) for k in range(3))<0:
            idx[i+1],idx[i+2]=ic,ib;w=[-v for v in w]
        for j in (ia,ib,ic):
            for k in range(3):normals[j][k]+=w[k]
    for i in range(n+1):
        a=i*(m+1);b=a+m
        if i in (0,n):
            total=[sum(normals[j][k] for j in range(a,b+1)) for k in range(3)]
            for j in range(a,b+1):normals[j]=total[:]
        else:
            total=[normals[a][k]+normals[b][k] for k in range(3)]
            normals[a]=total[:];normals[b]=total[:]
    for i,v in enumerate(normals):
        length=math.sqrt(sum(x*x for x in v));normals[i]=[x/length for x in v] if length>1e-9 else [0,1,0]
    return pts,normals,idx
def make(shape,index):
    bin=bytearray(); views=[]; access=[]; meshes=[]; nodes=[{"name":"root","children":[]}]; materials=[]
    def accessor(data,components,kind="f",limits=False):
        while len(bin)%4:bin.append(0)
        off=len(bin); flat=[x for row in data for x in row] if components>1 else data
        fmt="<"+kind*len(flat); raw=struct.pack(fmt,*flat);bin.extend(raw)
        vi=len(views);views.append({"buffer":0,"byteOffset":off,"byteLength":len(raw)})
        ai=len(access);obj={"bufferView":vi,"componentType":5126 if kind=="f" else 5123,"count":len(data),"type":{1:"SCALAR",3:"VEC3",4:"VEC4"}[components]}
        if limits:
            rows=data if components>1 else [[x] for x in data]
            obj["min"]=[min(r[k] for r in rows) for k in range(components)];obj["max"]=[max(r[k] for r in rows) for k in range(components)]
        access.append(obj);return ai
    face_nodes=[]; eye_nodes=[]
    def add(name,transform,material,color,face=None,n=12,m=20):
        pos,norm,indices=sphere(transform,n,m)
        p=accessor(pos,3,limits=True);q=accessor(norm,3);ix=accessor(indices,1,"H")
        mi=len(materials);materials.append({"name":material,"pbrMetallicRoughness":{"baseColorFactor":[c/255 for c in color]+[1],"metallicFactor":0,"roughnessFactor":.8}})
        prim={"attributes":{"POSITION":p,"NORMAL":q},"indices":ix,"material":mi}
        mesh={"name":name,"primitives":[prim]}
        node={"name":name,"mesh":len(meshes)}
        if face:
            cx,cy,cz=face[1]; role=face[0]
            targets=[]
            for morph in ("blink","mouthOpen","smile"):
                delta=[]
                for x,y,z in pos:
                    dx=dy=0.
                    if role=="eye" and morph=="blink":dy=-(y-cy)*.94
                    if role=="mouth" and morph=="mouthOpen":dy=(y-cy)*2.0;dx=-(x-cx)*.12
                    if role=="mouth" and morph=="smile":dx=(x-cx)*.22;dy=abs(x-cx)*.45
                    delta.append((dx,dy,0.))
                targets.append({"POSITION":accessor(delta,3,limits=True)})
            prim["targets"]=targets;mesh["weights"]=[0,0,0];mesh["extras"]={"targetNames":["blink","mouthOpen","smile"]}
            face_nodes.append(len(nodes))
            if role=="eye": eye_nodes.append(len(nodes))
        nodes[0]["children"].append(len(nodes));nodes.append(node);meshes.append(mesh)
    color=PALETTES[(index+1)%len(PALETTES)]
    add("body",lambda x,y,z:body(shape,x,y,z),"body",color,n=40,m=60)
    def ell(name,c,r,mat,col,face=None,n=12,m=20):
        add(name,lambda x,y,z:(c[0]+r[0]*x,c[1]+r[1]*y,c[2]+r[2]*z),mat,col,(face,c) if face else None,n=n,m=m)
    if shape=="cloud":
        # Overlapping puffs around a smaller core: the lobed silhouette.
        lobes=[(-.52,.16,0,.38,.34,.40),(-.30,.46,0,.42,.36,.42),
               (.16,.54,0,.46,.38,.44),(.55,.20,0,.38,.34,.40),
               (.40,-.28,0,.44,.34,.42),(-.36,-.30,0,.46,.35,.42)]
        for i,(cx,cy,cz,rx,ry,rz) in enumerate(lobes):
            ell("cloud_lobe_%d"%i,(cx,cy,cz),(rx,ry,rz),"body",color,n=16,m=24)
    if shape=="frog":
        for x in (-.43,.43):ell("ear_"+str(x),(x,.54,.02),(.27,.26,.28),"body",color,n=16,m=24)
    if shape=="heart":
        # Rounded lobes, not copied from any external artwork.
        for x in (-.32,.32):ell("lobe_"+str(x),(x,.40,.04),(.40,.36,.40),"body",color,n=16,m=24)
    for x,side in [(-.23,"left"),(.23,"right")]:
        # Inset eye: centre behind the front surface, only a shallow glossy
        # dome proud of it; glint raised just above the eye dome.
        ez=face_z(shape,x,.105)-.018
        ell("eye_"+side,(x,.105,ez),(.085,.118,.052),"eye",[25,29,37],"eye")
        ell("glint_"+side,(x-.022,.148,ez+.045),(.020,.026,.016),"glint",[247,250,255],"eye")
        # Gradient-ready blush: three nested thin layers, each a step proud.
        cx=x*1.62
        for suffix,scale,dz,mat in [("",1.,0.,"cheek"),("_mid",.68,.006,"cheek_mid"),("_core",.42,.012,"cheek_core")]:
            cz=face_z(shape,cx,-.105)-.010+dz
            ell("cheek_"+side+suffix,(cx,-.105,cz),(.095*scale,.050*scale,.020),mat,[244,143,159],n=8,m=14)
    ell("mouth",(0,-.16,face_z(shape,0,-.16)-.012),(.095,.026,.040),"mouth",[69,42,52],"mouth")
    for name,translation in [("eye_socket",[0,.10,.67]),("neck_socket",[0,-.55,0]),("top_socket",[0,.82,0])]:
        nodes[0]["children"].append(len(nodes));nodes.append({"name":name,"translation":translation})
    animations=[]
    for name in ("idle","talking","happy","thinking"):
        duration=CLIP_DURATION[name]; step=CLIP_STEP[name]
        count=round(duration/step)
        times=[round(i*step,6) for i in range(count+1)]
        frames=[clip_frame(name,i/count) for i in range(count+1)]
        t_acc=accessor(times,1,limits=True)
        samplers=[]; channels=[]
        # weights (face morphs), root rotation/translation/scale, eye gaze.
        outputs=[
            ([v for f in frames for v in f[0]],1,
             [(node,"weights") for node in face_nodes]),
            ([f[2] for f in frames],4,[(0,"rotation")]),
            ([f[1] for f in frames],3,[(0,"translation")]),
            ([f[3] for f in frames],3,[(0,"scale")]),
            ([f[4] for f in frames],3,[(node,"translation") for node in eye_nodes]),
        ]
        for data,components,targets in outputs:
            samplers.append({"input":t_acc,"output":accessor(data,components),
                             "interpolation":"LINEAR"})
            channels.extend({"sampler":len(samplers)-1,
                             "target":{"node":node,"path":path}}
                            for node,path in targets)
        animations.append({"name":name,"samplers":samplers,"channels":channels,
                           "extras":{"durationSeconds":duration,
                                     "frozenTimeSeconds":FROZEN_TIME[name],
                                     "crossfadeMs":CROSSFADE_MS}})
    doc={"asset":{"version":"2.0","generator":"T.A.R.A original procedural avatar pack"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":nodes,"meshes":meshes,"materials":materials,"animations":animations,"accessors":access,"bufferViews":views,"buffers":[{"byteLength":len(bin)}]}
    js=json.dumps(doc,separators=(",",":")).encode()
    js+=b" "*((-len(js))%4);bin.extend(b"\0"*((-len(bin))%4))
    content=struct.pack("<4sII",b"glTF",2,12+8+len(js)+8+len(bin))+struct.pack("<I4s",len(js),b"JSON")+js+struct.pack("<I4s",len(bin),b"BIN\0")+bin
    (ROOT/(shape+".glb")).write_bytes(content)
    print(shape,len(content))
for i,shape in enumerate(NAMES):make(shape,i)
