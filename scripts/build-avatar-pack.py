#!/usr/bin/env python3
"""Generate the original local GLB character pack (premium shapes regen).

Implements evidence/swarm2-1800-avatar-design/DESIGN.md: Bean kidney +
two-leaf sprout + cream belly + foot nubs; Cloud 7 unequal lobes as one
SDF smooth-union mesh (no intersection seams) with flat base and gold star
pin; Frog eye domes + cheek pouches in one SDF mesh, splayed feet with toe
beans, teal identity; Star rounded-tip profile, radial glow core, purple
bow. One face system: inset eyes with socket shadow ring, dual glint,
radial-gradient blush decal (vertex alpha + UV, no pill geometry), smile
arc mouth with open/tongue morph. Bodies carry a baked 3-stop vertex-color
gradient (COLOR_0); material factors are premium (body roughness 0.44,
eye 0.08, accessory 0.30, gold pin metallic 0.65) instead of flat 0.8.

Animation contract unchanged (Agent4): clips idle/talking/happy/thinking,
morph order blink/mouthOpen/smile, eased analytic curves sampled densely
into LINEAR keys, seamless loops, 280ms crossfade, FROZEN_TIME mirrored in
src/avatar3d.rs and prototypes/avatar-webgpu/avatar-animations.js.
Pack names unchanged so avatar_web.rs allowlist needs no change.
"""
import json, math, struct
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]/"assets"/"avatars"
ROOT.mkdir(parents=True,exist_ok=True)
NAMES=["pebble","cloud","bean","star","droplet","cube","triangle","frog","heart"]
# DESIGN.md palettes: (top, mid, shade, blush). Frog is teal-green, Bean sage.
def _rgb(h): return tuple(int(h[i:i+2],16) for i in (1,3,5))
PALETTES={
 "pebble":  ("#C9D2DC","#9AA3AD","#6E7885","#D9A6A6"),
 "cloud":   ("#FFFFFF","#F4F7FB","#B9C8E6","#FFB3C7"),
 "bean":    ("#B9D99A","#7FB069","#4E7D43","#FF9E9E"),
 "star":    ("#FFE9AE","#FFD166","#EE9F2E","#FF9E7A"),
 "droplet": ("#A8D8F0","#5FA8D3","#35719E","#DFA6B0"),
 "cube":    ("#A9BAD6","#7C8DB5","#52648C","#D9A0A8"),
 "triangle":("#B3A4D4","#7D6BA8","#54457E","#D9A0B4"),
 "frog":    ("#8FE0B4","#3FA97C","#256B4C","#FFA8A8"),
 "heart":   ("#E88A8D","#C44B50","#8E2F38","#FFB3B3"),
}
PALETTES={k:tuple(_rgb(c) for c in v) for k,v in PALETTES.items()}
RADII={
    "pebble":(.84,.72,.62),"cloud":(.78,.62,.50),"bean":(.68,.88,.58),
    "star":(.82,.86,.52),"droplet":(.76,.88,.60),"cube":(.78,.82,.62),
    "triangle":(.82,.84,.60),"frog":(.84,.74,.60),"heart":(.80,.82,.60),
}
# Face layout per shape: eye x, eye y, eye scale, mouth y. Star face stays
# inside the central pentagon; Frog eyes live in the domes, ~15% larger.
FACE={
 "pebble":(.24,.10,1.0,-.17),"cloud":(.25,.02,1.0,-.20),
 "bean":(.22,.16,1.0,-.14),"star":(.20,.08,.92,-.16),
 "droplet":(.23,.08,1.0,-.18),"cube":(.24,.10,1.0,-.17),
 "triangle":(.22,.02,1.0,-.20),"frog":(.38,.52,1.15,.02),
 "heart":(.23,.06,1.0,-.20),
}
def smoothstep(a,b,x):
    t=min(1.,max(0.,(x-a)/(b-a)))
    return t*t*(3-2*t)
def _clamp01(x): return min(1.,max(0.,x))
def _mix(c1,c2,t): return tuple(c1[k]+(c2[k]-c1[k])*t for k in range(3))
TAU=2*math.pi
CLIP_DURATION={"idle":3.6,"talking":0.9,"happy":1.2,"thinking":2.8}
CLIP_STEP={"idle":0.06,"talking":0.03,"happy":0.04,"thinking":0.07}
FROZEN_TIME={"idle":0.9,"talking":0.09,"happy":0.3,"thinking":1.26}
CROSSFADE_MS=280
def _smooth(a,b,x):
    t=_clamp01((x-a)/(b-a)); return t*t*(3-2*t)
def _bump(u,center,width):
    d=abs(u-center); d=min(d,1-d)/(width/2)
    return 0. if d>=1 else .5+.5*math.cos(math.pi*d)
def _plateau(u,a,b,c,d): return _smooth(a,b,u)*(1-_smooth(c,d,u))
def _quat(yaw,pitch,roll):
    cy,sy=math.cos(yaw/2),math.sin(yaw/2)
    cx,sx=math.cos(pitch/2),math.sin(pitch/2)
    cz,sz=math.cos(roll/2),math.sin(roll/2)
    return [cy*sx*cz+sy*cx*sz, sy*cx*cz-cy*sx*sz,
            cy*cx*sz-sy*sx*cz, cy*cx*cz+sy*sx*sz]
def clip_frame(name,u):
    s=math.sin
    if name=="idle":
        blink=_bump(u,.74,.055)
        weights=[blink,.02,.14+.05*s(TAU*u+.4)]
        trans=[.020*s(TAU*u+.9),.030*s(TAU*u),0.]
        rot=_quat(.10*s(TAU*u+.5),.018*s(2*TAU*u),.028*s(TAU*u+1.2))
        sy=1+.016*s(TAU*u-.6); scale=[1-.009*s(TAU*u-.6),sy,1-.009*s(TAU*u-.6)]
        gaze=[.018*s(TAU*u+.5),.008*s(2*TAU*u),0.]
    elif name=="talking":
        mouth=min(.95,.14+.78*_bump(u,.10,.16)+.48*_bump(u,.32,.14)
                  +.68*_bump(u,.54,.16)+.38*_bump(u,.76,.14))
        weights=[.9*_bump(u,.90,.07),mouth,.30+.06*s(2*TAU*u)]
        trans=[.008*s(TAU*u),.014*s(2*TAU*u),0.]
        rot=_quat(.055*s(TAU*u),.040*s(2*TAU*u),.020*s(2*TAU*u+1.))
        sy=1+.010*s(2*TAU*u); scale=[2-sy,sy,2-sy]
        gaze=[.012*s(TAU*u),0.,0.]
    elif name=="happy":
        land=min(1.,_bump(u,0,.18)+_bump(u,.5,.18))
        apex=_bump(u,.25,.22)+_bump(u,.75,.22)
        weights=[.38*apex,.22+.18*apex,.88]
        trans=[.015*s(TAU*u),.17*s(TAU*u)**2,0.]
        rot=_quat(.10*s(TAU*u+.7),.02*land-.03*apex,.085*s(TAU*u))
        scale=[1+.10*land-.05*apex,1-.15*land+.09*apex,1+.10*land-.05*apex]
        gaze=[0.,.015*apex,0.]
    else:
        env=_plateau(u,.10,.30,.78,.96)
        weights=[_bump(u,.58,.09),.06*env,.04*(1-env)]
        trans=[.025*env,.012*s(TAU*u)-.015*env,0.]
        rot=_quat(.30*env,-.11*env,.17*env)
        sy=1+.008*s(TAU*u); scale=[2-sy,sy,2-sy]
        gaze=[.050*env,.032*env,0.]
    return weights,trans,rot,scale,gaze

# --- SDF smooth union (polynomial smin) for seam-free Cloud/Frog/Heart ---
def _smin(a,b,k):
    h=_clamp01(.5+.5*(b-a)/k)
    return b+(a-b)*h-k*h*(1-h)
def _ell_sdf(p,c,r):
    # Approximate ellipsoid SDF (iq): good enough for smooth union shaping.
    q=((p[0]-c[0])/r[0],(p[1]-c[1])/r[1],(p[2]-c[2])/r[2])
    k0=math.sqrt(sum(v*v for v in q))
    q2=((p[0]-c[0])/(r[0]*r[0]),(p[1]-c[1])/(r[1]*r[1]),(p[2]-c[2])/(r[2]*r[2]))
    k1=math.sqrt(sum(v*v for v in q2))
    return k0*(k0-1)/k1 if k1>1e-9 else -min(r)
# Cloud: 7 lobes, radii spread 0.30..0.52 = 1.73:1 (>=1.6 design gate),
# controlled asymmetry, flat-ish base. Centres keep face off lobe seams.
CLOUD_LOBES=[(-.62,-.04,0,.34,.30,.36),(-.42,.38,0,.44,.38,.40),
             (-.02,.56,0,.52,.42,.44),(.44,.40,0,.40,.34,.38),
             (.66,.04,0,.30,.27,.32),(.36,-.28,0,.46,.32,.40),
             (-.36,-.30,0,.48,.33,.42)]
FROG_PARTS=[((0,-.08,0),(.84,.68,.60)),          # body
            ((-.38,.50,.04),(.30,.28,.30)),((.38,.50,.04),(.30,.28,.30)),  # eye domes
            ((-.62,-.28,.18),(.34,.30,.34)),((.62,-.28,.18),(.34,.30,.34))]  # cheek pouches
HEART_PARTS=[((0,-.10,0),(.74,.72,.58)),
             ((-.34,.38,.02),(.42,.38,.42)),((.34,.38,.02),(.42,.38,.42))]
def _sdf_body(shape,p):
    if shape=="cloud":
        # core ellipsoid fills the centre so the face sits on a convex
        # front, not in a valley between lobes; silhouette lobes stay 7.
        d=_ell_sdf(p,(0,-.02,0),(.52,.40,.45))
        for cx,cy,cz,rx,ry,rz in CLOUD_LOBES:
            d=_smin(d,_ell_sdf(p,(cx,cy,cz),(rx,ry,rz)),.10)
        # soft flat base: intersect with half-space y >= -0.50.
        # smax(a,b,k) = -smin(-a,-b,k)
        return -_smin(-d,.50+p[1],.16)
    parts=FROG_PARTS if shape=="frog" else HEART_PARTS
    d=9.
    for c,r in parts: d=_smin(d,_ell_sdf(p,c,r),.16)
    if shape=="heart":  # taper to a soft point at the bottom
        t=smoothstep(.1,-.85,p[1])
        d+=.30*t*abs(p[0])
    return d
def _sdf_surface(shape,dirv):
    # Bisect along the ray for the SDF zero crossing: one smooth mesh.
    lo,hi=0.,2.2
    for _ in range(28):
        mid=(lo+hi)/2
        if _sdf_body(shape,(dirv[0]*mid,dirv[1]*mid,dirv[2]*mid))<0: lo=mid
        else: hi=mid
    r=(lo+hi)/2
    return (dirv[0]*r,dirv[1]*r,dirv[2]*r)

def body(shape,x,y,z):
    a=math.atan2(y,x); r=math.hypot(x,y)
    rx,ry,rz=RADII[shape]
    if shape in ("cloud","frog","heart"):
        return _sdf_surface(shape,(x,y,z))
    f=1
    if shape=="star":
        # Rounded-tip star: outer:inner 1:0.60, broad spline-like tips
        # (t^0.62 fattens tips, tip radius >> 8% of outer), never clip-art.
        t=.5+.5*math.cos(5*a-math.pi/2)
        f=(.60+.40*t**.62)*1.18
    elif shape=="triangle": f=1+.15*math.cos(3*a-math.pi/2)*r**1.5
    elif shape=="cube":
        f=1/max(.62,(abs(math.cos(a))**4+abs(math.sin(a))**4)**.25)
    xx=x*rx*f; yy=y*ry*f; zz=z*rz
    if shape=="star": zz*=1-.35*smoothstep(.55,1.05,math.hypot(xx,yy))
    if shape=="bean":
        # Kidney: narrower top, fuller bottom, curved centreline, concave
        # dent ~12% of width on +x at 55% height, 6-degree baked lean.
        width=1-.15*smoothstep(0,1,y)+.05*smoothstep(0,-1,y)
        xx=xx*width+.13*y*y-.02
        xx-=.31*math.exp(-((y-.10)/.36)**2)*max(0.,x)**2
        zz*=1-.08*smoothstep(0,1,y)
        lean=math.radians(6); ca,sa=math.cos(lean),math.sin(lean)
        xx,yy=xx*ca-yy*sa,xx*sa+yy*ca
    if shape=="droplet":
        xx*=1-.28*smoothstep(-.2,1,y); yy*=1.05
        zz*=1-.15*smoothstep(0,1,y)
    if shape=="pebble" and yy<-.45: yy=-.45+(yy+.45)*.55
    return (xx,yy,zz)
def face_z(shape,x,y):
    """Front-surface z: exact SDF ray for cloud/frog/heart, ellipsoid else."""
    if shape in ("cloud","frog","heart"):
        lo,hi=0.,1.6
        for _ in range(26):
            mid=(lo+hi)/2
            if _sdf_body(shape,(x,y,mid))<0: lo=mid
            else: hi=mid
        return (lo+hi)/2
    rx,ry,rz=RADII[shape]
    zz=rz*math.sqrt(max(.05,1-(x/rx)**2-(y/ry)**2))
    if shape=="star": zz*=1-.35*smoothstep(.55,1.05,math.hypot(x,y))
    return zz
def gradient_color(shape,p):
    """3-stop vertical gradient + underside; Star radial glow core."""
    top,mid,shade,_=PALETTES[shape]
    t=_clamp01((p[1]+.85)/1.7)
    c=_mix(shade,mid,smoothstep(0.,.55,t)) if t<.55 else _mix(mid,top,smoothstep(.55,1.,t))
    if shape=="cloud" and p[1]<-.18:  # lavender underside form cue
        c=_mix(c,_rgb("#9FB2DC"),.55*smoothstep(-.18,-.52,p[1]))
    if shape=="star":  # warm core glow around the face
        d=math.hypot(p[0],p[1]-.02)
        c=_mix(_rgb("#FFF6D8"),c,smoothstep(.08,.62,d))
    return tuple(v/255 for v in c)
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
def _rot(p,ax,ay,az):
    x,y,z=p
    ca,sa=math.cos(ax),math.sin(ax); y,z=y*ca-z*sa,y*sa+z*ca
    ca,sa=math.cos(ay),math.sin(ay); x,z=x*ca+z*sa,-x*sa+z*ca
    ca,sa=math.cos(az),math.sin(az); x,y=x*ca-y*sa,x*sa+y*ca
    return (x,y,z)

def make(shape):
    bin=bytearray(); views=[]; access=[]; meshes=[]
    nodes=[{"name":"root","children":[]}]; materials=[]
    def accessor(data,components,kind="f",limits=False):
        while len(bin)%4:bin.append(0)
        off=len(bin); flat=[x for row in data for x in row] if components>1 else data
        fmt="<"+kind*len(flat); raw=struct.pack(fmt,*flat);bin.extend(raw)
        vi=len(views);views.append({"buffer":0,"byteOffset":off,"byteLength":len(raw)})
        ai=len(access);obj={"bufferView":vi,"componentType":5126 if kind=="f" else 5123,"count":len(data),"type":{1:"SCALAR",2:"VEC2",3:"VEC3",4:"VEC4"}[components]}
        if limits:
            rows=data if components>1 else [[x] for x in data]
            obj["min"]=[min(r[k] for r in rows) for k in range(components)]
            obj["max"]=[max(r[k] for r in rows) for k in range(components)]
        access.append(obj);return ai
    face_nodes=[]; eye_nodes=[]
    # material presets: (roughness, metallic, alpha or None)
    MAT={"body":(.44,0,None),"eye":(.08,0,None),"glint":(.08,0,None),
         "cheek":(.60,0,.55),"mouth":(.38,0,None),"tongue":(.35,0,None),
         "socket":(.55,0,None),"belly":(.50,0,None),"accessory":(.30,0,None),
         "gold":(.30,.65,None),"purple":(.32,0,None),"foot":(.48,0,None)}
    def add_mesh(name,pos,norm,indices,material,color,face=None,
                 colors=None,uvs=None):
        p=accessor(pos,3,limits=True);q=accessor(norm,3);ix=accessor(indices,1,"H")
        rough,metal,alpha=MAT[material]
        base=[c/255 for c in color]+[alpha if alpha is not None else 1]
        mat={"name":material,"pbrMetallicRoughness":{
            "baseColorFactor":base,"metallicFactor":metal,
            "roughnessFactor":rough}}
        if alpha is not None:
            mat["alphaMode"]="BLEND"
            mat["extras"]={"depthWrite":False,"gradientDecal":True}
        mi=len(materials);materials.append(mat)
        prim={"attributes":{"POSITION":p,"NORMAL":q},"indices":ix,"material":mi}
        if colors is not None:
            prim["attributes"]["COLOR_0"]=accessor(colors,len(colors[0]))
        if uvs is not None:
            prim["attributes"]["TEXCOORD_0"]=accessor(uvs,2)
        mesh={"name":name,"primitives":[prim]}
        node={"name":name,"mesh":len(meshes)}
        if face:
            role,c=face; cx,cy,cz=c
            targets=[]
            for morph in ("blink","mouthOpen","smile"):
                delta=[]
                for x,y,z in pos:
                    dx=dy=dz=0.
                    if role=="eye" and morph=="blink":dy=-(y-cy)*.94
                    if role=="mouth" and morph=="mouthOpen":
                        dy=(y-cy)*2.4-.035;dx=-(x-cx)*.18
                    if role=="mouth" and morph=="smile":
                        dx=(x-cx)*.22;dy=abs(x-cx)*.50
                    if role=="tongue" and morph=="mouthOpen":
                        dz=.20;dy=-.045
                    delta.append((dx,dy,dz))
                targets.append({"POSITION":accessor(delta,3,limits=True)})
            prim["targets"]=targets;mesh["weights"]=[0,0,0]
            mesh["extras"]={"targetNames":["blink","mouthOpen","smile"]}
            face_nodes.append(len(nodes))
            if role=="eye": eye_nodes.append(len(nodes))
        nodes[0]["children"].append(len(nodes));nodes.append(node);meshes.append(mesh)
    def add(name,transform,material,color,face=None,n=12,m=20,colors_fn=None):
        pos,norm,indices=sphere(transform,n,m)
        colors=[colors_fn(p) for p in pos] if colors_fn else None
        add_mesh(name,pos,norm,indices,material,color,face,colors)
    def ell(name,c,r,mat,col,face=None,n=14,m=22,rot=(0,0,0)):
        def tr(x,y,z):
            q=_rot((r[0]*x,r[1]*y,r[2]*z),*rot)
            return (c[0]+q[0],c[1]+q[1],c[2]+q[2])
        add(name,tr,mat,col,(face,c) if face else None,n=n,m=m)
    top,mid,shade,blush=PALETTES[shape]
    # Body: single smooth mesh, baked 3-stop vertex gradient, white base
    # factor so COLOR_0 is the authored color (renderer enables vertexColors).
    add("body",lambda x,y,z:body(shape,x,y,z),"body",(255,255,255),
        n=40,m=60,colors_fn=lambda p:gradient_color(shape,p))
    # --- signature accessories (one per character, purple <= 1) ---
    if shape=="bean":
        # cream belly offset toward the dent, foot nubs, two-leaf sprout
        ell("belly",(.07,-.46,face_z(shape,.07,-.46)-.14),(.21,.26,.17),
            "belly",_rgb("#F2E8C9"),n=14,m=22)
        for sx in (-1,1):
            ell("foot_%s"%("left" if sx<0 else "right"),
                (sx*.30,-.84,.16),(.17,.10,.20),"foot",shade)
        ell("sprout_stem",(-.10,.94,.02),(.035,.16,.035),"accessory",
            _rgb("#57A64B"),rot=(0,0,.28))
        ell("sprout_leaf_big",(-.26,1.10,.02),(.20,.075,.045),"accessory",
            _rgb("#57A64B"),rot=(0,.2,.55))
        ell("sprout_leaf_small",(.02,1.13,.02),(.14,.060,.040),"accessory",
            _rgb("#6FBF5E"),rot=(0,-.2,-.45))
    if shape=="cloud":
        # one gold star pin, upper right, flattened rounded star prism
        cx,cy=.52,.34; cz=face_z(shape,cx,cy)+.01
        def pin(x,y,z):
            a=math.atan2(y,x); t=.5+.5*math.cos(5*a-math.pi/2)
            f=(.62+.38*t**.62)*.13
            return (cx+x*f*1.6,cy+y*f*1.6,cz+z*.035)
        add("star_pin",pin,"gold",_rgb("#FFD166"),n=16,m=32)
    if shape=="frog":
        ell("belly",(0,-.48,face_z(shape,0,-.48)-.16),(.32,.24,.19),
            "belly",_rgb("#FFF3D6"),n=14,m=22)
        for sx in (-1,1):
            side="left" if sx<0 else "right"
            ell("foot_"+side,(sx*.58,-.72,.22),(.26,.11,.30),"foot",shade,
                rot=(0,sx*-.35,0))
            for ti,off in enumerate((-.16,0.,.16)):  # 3 toe beans per foot
                ell("toe_%s_%d"%(side,ti),
                    (sx*.58+off,-.66,.50-abs(off)*.35),(.075,.065,.075),
                    "belly",_rgb("#BFE8C8"))
    if shape=="star":
        # purple bow at top-point base (the single T.A.R.A. accent)
        bx,by=.20,.62; bz=face_z(shape,bx,by)+.03
        ell("bow_left",(bx-.11,by,bz),(.115,.075,.045),"purple",
            _rgb("#8B5CF6"),rot=(0,.25,.35))
        ell("bow_right",(bx+.11,by,bz),(.115,.075,.045),"purple",
            _rgb("#8B5CF6"),rot=(0,-.25,-.35))
        ell("bow_knot",(bx,by,bz+.02),(.055,.055,.05),"purple",_rgb("#7C4DE8"))
        for i,(fx,fy) in enumerate(((-.48,.30),(.52,-.05),(-.30,-.52),
                                    (.36,.48),(-.58,-.18))):  # <=5 sparkles
            ell("sparkle_%d"%i,(fx,fy,face_z(shape,fx,fy)+.005),
                (.018,.018,.010),"glint",_rgb("#FFF3C4"),n=8,m=12)
    # --- one face system ---
    ex,ey,es,my=FACE[shape]
    for sx,side in [(-1,"left"),(1,"right")]:
        x=sx*ex
        ez=face_z(shape,x,ey)
        # socket shadow ring: flattened dark torus-like ellipsoid behind eye
        ell("socket_"+side,(x,ey,ez-.035),(.105*es,.135*es,.045),
            "socket",_rgb("#2E2440"),n=12,m=20)
        # inset eye, plum gradient baked as vertex color
        def eye_tr(a,b,c,x=x,ey=ey,ez=ez,es=es):
            return (x+.082*es*a,ey+.118*es*b,ez-.012+.052*c)
        def eye_col(p,ey=ey,es=es):
            t=_clamp01((p[1]-(ey-.118*es))/(.236*es))
            c=_mix(_rgb("#0D0A14"),_rgb("#4A3566"),t)
            if t<.18: c=_mix(c,_rgb("#6B5588"),.35*(1-t/.18))  # lower bounce
            return tuple(v/255 for v in c)
        pos,norm,indices=sphere(eye_tr,16,24)
        add_mesh("eye_"+side,pos,norm,indices,"eye",(255,255,255),
                 ("eye",(x,ey,ez-.012)),colors=[eye_col(p) for p in pos])
        # dual glint: large upper-left + small lower-right, same direction
        ell("glint_"+side,(x-.026*es,ey+.045*es,ez+.038),
            (.021*es,.028*es,.016),"glint",(247,250,255),"eye",n=10,m=16)
        ell("glint2_"+side,(x+.030*es,ey-.052*es,ez+.036),
            (.011*es,.014*es,.010),"glint",(220,228,245),"eye",n=8,m=12)
        # blush: radial-gradient decal disc hugging the cheek, vertex alpha
        # falloff + UVs for the renderer alphaMap. No pill geometry.
        cx=sx*(ex+.17) if shape!="frog" else sx*.60
        cy=my+.07 if shape!="frog" else -.24
        if shape=="star": cx=sx*.34; cy=-.08
        cz=face_z(shape,cx,cy)+.006
        pos=[];norm=[];uvs=[];colors=[];indices=[]
        rings,sectors=6,28
        for i in range(rings+1):
            rr=i/rings
            for j in range(sectors+1):
                a=2*math.pi*j/sectors
                px=cx+math.cos(a)*.13*rr; py=cy+math.sin(a)*.065*rr
                pz=face_z(shape,px,py)+.006
                pos.append((px,py,pz));norm.append((0.,0.,1.))
                uvs.append((.5+.5*math.cos(a)*rr,.5+.5*math.sin(a)*rr))
                alpha=.55*max(0.,1-rr*rr)
                colors.append(tuple(v/255 for v in blush)+(alpha,))
        for i in range(rings):
            for j in range(sectors):
                a=i*(sectors+1)+j;b=a+sectors+1
                indices.extend([a,b,a+1,a+1,b,b+1])
        add_mesh("cheek_"+side,pos,norm,indices,"cheek",(255,255,255),
                 colors=colors,uvs=uvs)
    # mouth: smile arc tube (never a slit); tongue tucked behind, morphs out
    mz=face_z(shape,0,my)+.01
    pos=[];norm=[];indices=[];segs,tube=26,10
    for i in range(segs+1):
        t=i/segs; a=math.pi*(1.18+.64*t)  # lower arc
        cxm=.12*math.cos(a); cym=my+.06+ .085*math.sin(a)
        czm=face_z(shape,cxm,cym)+.012
        for j in range(tube+1):
            b=2*math.pi*j/tube
            pos.append((cxm+.017*math.cos(b)*math.cos(a),
                        cym+.017*math.cos(b)*math.sin(a),
                        czm+.017*math.sin(b)))
            norm.append((math.cos(b)*math.cos(a),math.cos(b)*math.sin(a),
                         math.sin(b)))
    for i in range(segs):
        for j in range(tube):
            a=i*(tube+1)+j;b=a+tube+1
            indices.extend([a,b,a+1,a+1,b,b+1])
    add_mesh("mouth",pos,norm,indices,"mouth",_rgb("#4A2A34"),
             ("mouth",(0,my,mz)))
    ell("tongue",(0,my-.04,mz-.18),(.055,.032,.02),"tongue",
        _rgb("#E87A8A"),"tongue",n=12,m=18)
    for name,translation in [("eye_socket",[0,.10,.67]),
                             ("neck_socket",[0,-.55,0]),
                             ("top_socket",[0,.82,0])]:
        nodes[0]["children"].append(len(nodes))
        nodes.append({"name":name,"translation":translation})
    animations=[]
    for name in ("idle","talking","happy","thinking"):
        duration=CLIP_DURATION[name]; step=CLIP_STEP[name]
        count=round(duration/step)
        times=[round(i*step,6) for i in range(count+1)]
        frames=[clip_frame(name,i/count) for i in range(count+1)]
        t_acc=accessor(times,1,limits=True)
        samplers=[]; channels=[]
        outputs=[
            ([v for f in frames for v in f[0]],1,
             [(node,"weights") for node in face_nodes]),
            ([f[2] for f in frames],4,[(0,"rotation")]),
            ([f[1] for f in frames],3,[(0,"translation")]),
            ([f[3] for f in frames],3,[(0,"scale")]),
            ([f[4] for f in frames],3,[(node,"translation") for node in eye_nodes]),
        ]
        for data,components,targets in outputs:
            samplers.append({"input":t_acc,
                             "output":accessor(data,components),
                             "interpolation":"LINEAR"})
            channels.extend({"sampler":len(samplers)-1,
                             "target":{"node":node,"path":path}}
                            for node,path in targets)
        animations.append({"name":name,"samplers":samplers,
                           "channels":channels,
                           "extras":{"durationSeconds":duration,
                                     "frozenTimeSeconds":FROZEN_TIME[name],
                                     "crossfadeMs":CROSSFADE_MS}})
    doc={"asset":{"version":"2.0",
                  "generator":"T.A.R.A original procedural avatar pack"},
         "scene":0,"scenes":[{"nodes":[0]}],"nodes":nodes,"meshes":meshes,
         "materials":materials,"animations":animations,"accessors":access,
         "bufferViews":views,"buffers":[{"byteLength":len(bin)}]}
    js=json.dumps(doc,separators=(",",":")).encode()
    js+=b" "*((-len(js))%4);bin.extend(b"\0"*((-len(bin))%4))
    content=(struct.pack("<4sII",b"glTF",2,12+8+len(js)+8+len(bin))
             +struct.pack("<I4s",len(js),b"JSON")+js
             +struct.pack("<I4s",len(bin),b"BIN\0")+bin)
    (ROOT/(shape+".glb")).write_bytes(content)
    print(shape,len(content))
for shape in NAMES:make(shape)
