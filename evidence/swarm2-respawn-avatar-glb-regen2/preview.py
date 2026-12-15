#!/usr/bin/env python3
"""PIL software preview of GLB pack: front, 3/4, widget sizes. Not Three.js."""
import json, math, struct, sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
ROOT=Path(sys.argv[1]) if len(sys.argv)>1 else Path(__file__).parent/"assets"/"avatars"
OUT=Path(sys.argv[2]) if len(sys.argv)>2 else Path(__file__).parent/"evidence"
OUT.mkdir(parents=True,exist_ok=True)
NAMES=["bean","cloud","frog","star","pebble","droplet","cube","triangle","heart"]

def load_glb(path):
    data=path.read_bytes()
    assert data[:4]==b"glTF", path
    jlen=struct.unpack("<I",data[12:16])[0]
    doc=json.loads(data[20:20+jlen])
    off=20+jlen
    blen=struct.unpack("<I",data[off:off+4])[0]
    binbuf=data[off+8:off+8+blen]
    def acc(i):
        a=doc["accessors"][i]; v=doc["bufferViews"][a["bufferView"]]
        comp={5126:("f",4),5123:("H",2)}[a["componentType"]]
        ncomp={"SCALAR":1,"VEC2":2,"VEC3":3,"VEC4":4}[a["type"]]
        start=v.get("byteOffset",0)+a.get("byteOffset",0)
        fmt="<"+comp[0]*ncomp*a["count"]
        flat=struct.unpack(fmt,binbuf[start:start+struct.calcsize(fmt)])
        return [flat[k*ncomp:(k+1)*ncomp] for k in range(a["count"])]
    tris=[]
    for node in doc["nodes"]:
        if "mesh" not in node: continue
        mesh=doc["meshes"][node["mesh"]]
        for prim in mesh["primitives"]:
            pos=acc(prim["attributes"]["POSITION"])
            norm=acc(prim["attributes"]["NORMAL"])
            idx=[r[0] for r in acc(prim["indices"])]
            mat=doc["materials"][prim["material"]]
            base=mat["pbrMetallicRoughness"]["baseColorFactor"]
            cols=acc(prim["attributes"]["COLOR_0"]) if "COLOR_0" in prim["attributes"] else None
            for t in range(0,len(idx),3):
                vs=[idx[t],idx[t+1],idx[t+2]]
                tris.append((node["name"],[pos[v] for v in vs],
                             [norm[v] for v in vs],base,
                             [cols[v] for v in vs] if cols else None))
    return doc,tris

def render(tris,size,yaw=0.0,pitch=0.06,bg=(23,27,51)):
    img=Image.new("RGB",(size,size),bg)
    dr=ImageDraw.Draw(img,"RGBA")
    cy,sy=math.cos(yaw),math.sin(yaw); cp,sp=math.cos(pitch),math.sin(pitch)
    def xf(p):
        x,y,z=p
        x,z=x*cy+z*sy,-x*sy+z*cy
        y,z=y*cp-z*sp,y*sp+z*cp
        return (x,y,z)
    light=(-.45,.75,.85); ll=math.sqrt(sum(v*v for v in light))
    light=tuple(v/ll for v in light)
    scale=size*0.40
    drawn=[]
    for name,pts,norms,base,cols in tris:
        rp=[xf(p) for p in pts]; rn=[xf(n) for n in norms]
        zavg=sum(p[2] for p in rp)/3
        # backface cull via signed area (keep cheek decals both sides)
        area=((rp[1][0]-rp[0][0])*(rp[2][1]-rp[0][1])
              -(rp[1][1]-rp[0][1])*(rp[2][0]-rp[0][0]))
        if area>0 and not name.startswith("cheek"): continue
        drawn.append((zavg,name,rp,rn,base,cols))
    drawn.sort(key=lambda d:d[0])
    for zavg,name,rp,rn,base,cols in drawn:
        n=tuple(sum(rn[k][i] for k in range(3))/3 for i in range(3))
        nl=math.sqrt(sum(v*v for v in n)) or 1
        diff=max(0.,sum(n[i]/nl*light[i] for i in range(3)))
        rim=pow(1-abs(n[2]/nl),3)*.35
        if cols:
            c=[sum(cols[k][i] for k in range(3))/3 for i in range(len(cols[0]))]
            alpha=c[3] if len(c)>3 else base[3]
            rgb=c[:3]
        else:
            rgb=base[:3]; alpha=base[3]
        shade=.66+.55*diff+rim
        col=tuple(min(255,int(255*min(1.,rgb[i]*shade))) for i in range(3))
        if name.startswith("glint"): col=(250,252,255)
        a=int(255*min(1.,alpha))
        poly=[(size/2+p[0]*scale,size/2-p[1]*scale) for p in rp]
        dr.polygon(poly,fill=col+(a,))
    return img

def font(sz):
    for p in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
              "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"):
        try: return ImageFont.truetype(p,sz)
        except Exception: pass
    return ImageFont.load_default()

pack={n:load_glb(ROOT/(n+".glb")) for n in NAMES}
# front + 3/4 sheet for the 4 premium shapes
cell=420
sheet=Image.new("RGB",(cell*4,cell*2+44),(23,27,51))
dr=ImageDraw.Draw(sheet)
dr.text((16,10),"T.A.R.A. avatar GLB regen2 - PIL software preview (not Three.js)  top: front  bottom: 3/4",
        fill=(235,238,250),font=font(19))
for i,n in enumerate(["bean","cloud","frog","star"]):
    sheet.paste(render(pack[n][1],cell,0.0),(i*cell,44))
    sheet.paste(render(pack[n][1],cell,0.62),(i*cell,44+cell))
    dr.text((i*cell+14,52),n,fill=(255,255,255),font=font(22))
sheet.save(OUT/"preview-front-34.png")
# widget sizes 160/96/72 + grayscale silhouette check
W=4*220
ws=Image.new("RGB",(W,560),(23,27,51)); dr=ImageDraw.Draw(ws)
dr.text((16,10),"Widget read test 160/96/72 + grayscale 72 (PIL preview)",
        fill=(235,238,250),font=font(19))
for i,n in enumerate(["bean","cloud","frog","star"]):
    x=i*220+20; y=48
    for s in (160,96,72):
        ws.paste(render(pack[n][1],s*2,0.0).resize((s,s),Image.LANCZOS),(x,y))
        y+=s+10
    g=render(pack[n][1],144,0.0).resize((72,72),Image.LANCZOS).convert("L").convert("RGB")
    ws.paste(g,(x+92,y-82))
    dr.text((x,522),n,fill=(255,255,255),font=font(20))
ws.save(OUT/"preview-widget.png")
# all 9 front
all9=Image.new("RGB",(cell*3,cell*3+44),(23,27,51)); dr=ImageDraw.Draw(all9)
dr.text((16,10),"All 9 GLB front (PIL software preview, not Three.js)",
        fill=(235,238,250),font=font(19))
for i,n in enumerate(NAMES):
    x,y=(i%3)*cell,44+(i//3)*cell
    all9.paste(render(pack[n][1],cell,0.0),(x,y))
    dr.text((x+14,y+8),n,fill=(255,255,255),font=font(22))
all9.save(OUT/"preview-all9-front.png")
for n in NAMES:
    doc,tris=pack[n]
    print(n,"nodes",len(doc["nodes"]),"meshes",len(doc["meshes"]),
          "anims",[a["name"] for a in doc["animations"]],"tris",len(tris))
print("wrote",OUT)
