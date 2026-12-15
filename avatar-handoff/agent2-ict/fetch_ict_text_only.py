#!/usr/bin/env python3
"""Download ONLY plain-text .obj + LICENSE from ICT-VGL/ICT-FaceKit (Abett approval 2026-12-14).
No scripts/hooks/binaries from that repo are downloaded or executed."""
import json, os, sys, urllib.request

API = "https://api.github.com/repos/ICT-VGL/ICT-FaceKit/git/trees/master?recursive=1"
RAW = "https://raw.githubusercontent.com/ICT-VGL/ICT-FaceKit/master/"

def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "tara-avatar-agent2"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()

def main():
    outdir = sys.argv[1]
    tree = json.loads(get(API))
    print("truncated:", tree.get("truncated"), "entries:", len(tree["tree"]))
    keep = []
    for e in tree["tree"]:
        if e["type"] != "blob":
            continue
        p = e["path"]
        base = os.path.basename(p)
        # identity000-023 kept for Maya preset solve (text-only OBJ); rest excluded
        ident_ok = base.startswith("identity") and base[8:11].isdigit() and int(base[8:11]) < 24
        if base == "LICENSE" or (p.lower().endswith(".obj")
                and (ident_ok or not base.startswith("identity"))
                and not base.startswith("PupilDilate")
                and not base.startswith("cheekRaiser")):
            keep.append((p, e.get("size", 0)))
    for p, s in keep:
        print(s, p)
    print("keep count:", len(keep), "total bytes:", sum(s for _, s in keep))
    if "--download" in sys.argv:
        for p, s in keep:
            dest = os.path.join(outdir, p)
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            if os.path.exists(dest) and os.path.getsize(dest) == s:
                print("skip existing", p); continue
            data = get(RAW + urllib.request.quote(p))
            with open(dest, "wb") as f:
                f.write(data)
            print("downloaded", p, len(data))

if __name__ == "__main__":
    main()
