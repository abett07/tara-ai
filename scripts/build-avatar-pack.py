#!/usr/bin/env python3
"""Generate the original local GLB character pack, with a uniform facial animation contract.

Geometry (Agent2 scope): smooth high-resolution bodies, a kidney-indented
Bean (not an egg), a lobed Cloud built from overlapping puffs, inset eyes
with a raised glint, and three nested cheek layers (cheek / cheek_mid /
cheek_core) so materials can gradient the blush. Palette, material factors
and animation clips are intentionally unchanged here; they belong to the
materials/animation lanes.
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
    face_nodes=[]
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
    for name,duration,weights,yaws in [
        ("idle",4.,[[0,0,0],[0,0,.1],[1,0,.1],[0,0,.1],[0,0,0]],[-.12,.12,.08,-.04,-.12]),
        ("talking",1.,[[0,.1,.2],[0,.9,.1],[0,.25,.2],[0,.7,.2],[0,.1,.2]],[-.08,.08,-.04,.04,-.08]),
        ("happy",2.,[[0,.15,.3],[.35,.2,1],[0,.2,1],[.35,.2,1],[0,.15,.3]],[-.1,.1,0,-.1,-.1]),
        ("thinking",3.,[[0,0,0],[0,.03,0],[.85,0,0],[0,0,0],[0,0,0]],[-.18,.18,.18,.08,-.18])
    ]:
        times=accessor([0,duration*.38,duration*.43,duration*.49,duration],1,limits=True)
        w=accessor([v for row in weights for v in row],1)
        rotations=accessor([[0,math.sin(a/2),0,math.cos(a/2)] for a in yaws],4)
        samplers=[{"input":times,"output":w,"interpolation":"LINEAR"},{"input":times,"output":rotations,"interpolation":"LINEAR"}]
        channels=[{"sampler":0,"target":{"node":node,"path":"weights"}} for node in face_nodes]+[{"sampler":1,"target":{"node":0,"path":"rotation"}}]
        animations.append({"name":name,"samplers":samplers,"channels":channels})
    doc={"asset":{"version":"2.0","generator":"T.A.R.A original procedural avatar pack"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":nodes,"meshes":meshes,"materials":materials,"animations":animations,"accessors":access,"bufferViews":views,"buffers":[{"byteLength":len(bin)}]}
    js=json.dumps(doc,separators=(",",":")).encode()
    js+=b" "*((-len(js))%4);bin.extend(b"\0"*((-len(bin))%4))
    content=struct.pack("<4sII",b"glTF",2,12+8+len(js)+8+len(bin))+struct.pack("<I4s",len(js),b"JSON")+js+struct.pack("<I4s",len(bin),b"BIN\0")+bin
    (ROOT/(shape+".glb")).write_bytes(content)
    print(shape,len(content))
for i,shape in enumerate(NAMES):make(shape,i)
