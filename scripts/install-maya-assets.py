#!/usr/bin/env python3
"""Install only the two expected verified local assets. Never downloads or redistributes the licensed source."""
import hashlib,sys,zipfile,os,tempfile
from pathlib import Path
source=Path(sys.argv[1]).expanduser() if len(sys.argv)>1 else Path.home()/'Downloads'/'Maya_runtime_assets.zip'
dest=Path(os.getenv('TARA_MAYA_ASSET_DIR','/run/media/gypsy/frr/tara-build/maya-cleanroom/runtime-assets'))
expected={
'Maya_compact.glb':('6a83f814610678dc2ebeecc25ea293c5e338974049823b123cba850c690c7c41',3153620),
'Maya_studio.glb':('6644289573bb8160c875fff99aecf89358dfa4730ed39f641be79bef4fb8a6c1',8007044),
}
if not source.is_file():sys.exit(f'Asset ZIP not present: {source}')
with zipfile.ZipFile(source) as z:
    data={}
    for name,(sha,size) in expected.items():
        if z.getinfo(name).file_size!=size:sys.exit(f'Size mismatch: {name}')
        b=z.read(name)
        if b[:4]!=b'glTF' or hashlib.sha256(b).hexdigest()!=sha:sys.exit(f'Integrity mismatch: {name}')
        data[name]=b
dest.mkdir(parents=True,exist_ok=True)
for name,b in data.items():
    with tempfile.NamedTemporaryFile(dir=dest,delete=False) as f:
        f.write(b);tmp=f.name
    os.replace(tmp,dest/name)
    print('Installed',dest/name,len(b),'bytes')
