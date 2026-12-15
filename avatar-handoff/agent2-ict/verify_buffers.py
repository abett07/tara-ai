#!/usr/bin/env python3
"""Independent verification of contract .bin buffers (reads files only):
compaction (referenced verts, verts/tri, bytes), smooth area-weighted normals
recomputed from positions+indices vs stored, morph ranges/bounds, tongueOut."""
import json, math, os, sys
import numpy as np
from collections import defaultdict

BUILD = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'build')
man = json.load(open(os.path.join(BUILD, 'manifest.json')))
arkit = man['arkit52']
names = ['lod0', 'lod1', 'lod2', 'maya-lod0', 'maya-lod1', 'maya-lod2']
out = {}
for name in names:
    vb = np.fromfile(os.path.join(BUILD, f'{name}.vertices.bin'), dtype=np.float32).reshape(-1, 12)
    pos, nrm = vb[:, 0:3].astype(np.float64), vb[:, 3:6].astype(np.float64)
    idx = np.fromfile(os.path.join(BUILD, f'{name}.indices.bin'), dtype=np.uint32).reshape(-1, 3)
    mi = np.fromfile(os.path.join(BUILD, f'{name}.morphIndex.bin'), dtype=np.uint32)
    md = np.fromfile(os.path.join(BUILD, f'{name}.morphDelta.bin'), dtype=np.float32).reshape(-1, 3)
    ranges = json.load(open(os.path.join(BUILD, f'{name}.morphRanges.json')))
    total = sum(os.path.getsize(os.path.join(BUILD, f'{name}.{s}.bin'))
                for s in ('vertices', 'indices', 'morphIndex', 'morphDelta'))
    # recompute smooth area-weighted normals, grouped by exact position (seams share)
    fn = np.cross(pos[idx[:, 1]] - pos[idx[:, 0]], pos[idx[:, 2]] - pos[idx[:, 0]])
    acc = defaultdict(lambda: np.zeros(3))
    for i, tri in enumerate(idx):
        for k in tri:
            acc[tuple(np.round(pos[k], 6))] += fn[i]
    rec = np.zeros_like(nrm)
    for i in range(len(pos)):
        a = acc[tuple(np.round(pos[i], 6))]; l = np.linalg.norm(a)
        rec[i] = a / l if l > 0 else (0, 0, 1)
    dots = np.clip(np.sum(nrm * rec, axis=1), -1, 1)
    ang = np.degrees(np.arccos(dots))
    # flat-normal check: stored normal exactly equal to one of its face normals?
    fnn = fn / np.maximum(np.linalg.norm(fn, axis=1, keepdims=True), 1e-12)
    flat_like = 0
    for i, tri in enumerate(idx):
        for k in tri:
            if abs(float(np.dot(nrm[k], fnn[i]))) > 0.99999:
                flat_like += 1
                break
    out[name] = {
        'verts': int(len(pos)), 'tris': int(len(idx)),
        'vertsPerTri': round(len(pos) / len(idx), 3),
        'referencedVerts': int(len(set(idx.ravel().tolist()))),
        'unreferencedVerts': int(len(pos) - len(set(idx.ravel().tolist()))),
        'totalBytes': int(total), 'totalMB': round(total / 1e6, 3),
        'sparseEntries': int(len(mi)),
        'ranges52': len(ranges) == 52,
        'rangesSumEqualsSparse': sum(r['count'] for r in ranges) == len(mi),
        'tongueOutCount': ranges[arkit.index('tongueOut')]['count'],
        'morphIndexMax': int(mi.max()) if len(mi) else -1,
        'morphIndexInBounds': bool(len(mi) == 0 or mi.max() < len(pos)),
        'normalUnitMin': round(float(np.linalg.norm(nrm, axis=1).min()), 5),
        'normalUnitMax': round(float(np.linalg.norm(nrm, axis=1).max()), 5),
        'smoothNormalAngleDegMean': round(float(ang.mean()), 4),
        'smoothNormalAngleDegMax': round(float(ang.max()), 4),
        'trisWithAFlatLikeVertexNormal': int(flat_like),
        'bboxSizeMeters': np.round(pos.max(0) - pos.min(0), 4).tolist(),
    }
    print(name, json.dumps(out[name]))
json.dump(out, open(os.path.join(BUILD, 'verify.json'), 'w'), indent=1)
print('wrote build/verify.json')
