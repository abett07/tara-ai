#!/usr/bin/env python3
"""Agent 2 v2 — ICT-FaceKit plain-text OBJ -> shared buffer contract.
Abett approval 2026-12-14: text-only OBJ + LICENSE, own parser, no ICT code executed.
Units normalized to meters BEFORE 0.2mm sparse threshold.
LOD1/2: seam-safe QEM edge-collapse (NO vertex clustering), boundary + morph-activity
protection for eyelids/lips. Schema: CONTRACT.md Rule 3 (48B vertex, u32 index,
sparse morphIndex+morphDelta, 52 range table).
WGSL: read vertices as 3xvec4<f32>/flat array<f32>, morphDelta as flat array<f32>;
NEVER array<vec3<f32>> (16B alignment)."""
import heapq, json, math, os, struct, sys
import numpy as np
from collections import defaultdict

ARKIT52 = ["browDownLeft","browDownRight","browInnerUp","browOuterUpLeft","browOuterUpRight",
 "cheekPuff","cheekSquintLeft","cheekSquintRight","eyeBlinkLeft","eyeBlinkRight",
 "eyeLookDownLeft","eyeLookDownRight","eyeLookInLeft","eyeLookInRight","eyeLookOutLeft",
 "eyeLookOutRight","eyeLookUpLeft","eyeLookUpRight","eyeSquintLeft","eyeSquintRight",
 "eyeWideLeft","eyeWideRight","jawForward","jawLeft","jawOpen","jawRight","mouthClose",
 "mouthDimpleLeft","mouthDimpleRight","mouthFrownLeft","mouthFrownRight","mouthFunnel",
 "mouthLeft","mouthLowerDownLeft","mouthLowerDownRight","mouthPressLeft","mouthPressRight",
 "mouthPucker","mouthRight","mouthRollLower","mouthRollUpper","mouthShrugLower",
 "mouthShrugUpper","mouthSmileLeft","mouthSmileRight","mouthStretchLeft","mouthStretchRight",
 "mouthUpperUpLeft","mouthUpperUpRight","noseSneerLeft","noseSneerRight","tongueOut"]

# Explicit ict-to-arkit52 mapping. _L/_R -> Left/Right. browInnerUp/cheekPuff are
# split _L/_R in ICT but single in ARKit: deltas summed. tongueOut absent in ICT
# set -> zero-count slot. ICT extras PupilDilate_*/cheekRaiser_* not ARKit, unused.
def ict_files(arkit):
    if arkit == "tongueOut": return []
    if arkit in ("browInnerUp", "cheekPuff"):
        return [arkit + "_L.obj", arkit + "_R.obj"]
    if arkit in ("jawLeft", "jawRight", "mouthLeft", "mouthRight"):
        return [arkit + ".obj"]  # single-file in ICT, not _L/_R split
    if arkit.endswith("Left"): return [arkit[:-4] + "_L.obj"]
    if arkit.endswith("Right"): return [arkit[:-5] + "_R.obj"]
    return [arkit + ".obj"]

def parse_positions(path):
    verts = []
    with open(path) as f:
        for line in f:
            if line.startswith('v '):
                p = line.split(); verts.append((float(p[1]), float(p[2]), float(p[3])))
    return np.array(verts, dtype=np.float64)

def parse_neutral(path):
    verts, uvs, corners = [], [], []  # corners: triangulated (v,vt) triples
    with open(path) as f:
        for line in f:
            if line.startswith('v '):
                p = line.split(); verts.append((float(p[1]), float(p[2]), float(p[3])))
            elif line.startswith('vt '):
                p = line.split(); uvs.append((float(p[1]), float(p[2])))
            elif line.startswith('f '):
                c = []
                for tok in line.split()[1:]:
                    parts = tok.split('/')
                    c.append((int(parts[0]) - 1, int(parts[1]) - 1 if len(parts) > 1 and parts[1] else -1))
                for i in range(1, len(c) - 1):
                    corners.append((c[0], c[i], c[i + 1]))
    return np.array(verts), np.array(uvs), corners

# ---------- QEM edge-collapse decimation ----------
class QEM:
    def __init__(self, pos, faces, activity):
        self.pos = pos.copy(); self.faces = [list(f) for f in faces]
        self.alive_f = [True] * len(faces); self.alive_v = [True] * len(pos)
        self.activity = activity
        self.vfaces = defaultdict(set); self.adj = defaultdict(set)
        edge_count = defaultdict(int)
        for fi, (a, b, c) in enumerate(self.faces):
            for v in (a, b, c): self.vfaces[v].add(fi)
            for u, v in ((a, b), (b, c), (c, a)):
                self.adj[u].add(v); self.adj[v].add(u)
                edge_count[(min(u, v), max(u, v))] += 1
        self.boundary_edges = {e for e, n in edge_count.items() if n == 1}
        self.boundary = set()
        for u, v in self.boundary_edges: self.boundary.add(u); self.boundary.add(v)
        # quadrics
        self.Q = np.zeros((len(pos), 4, 4))
        for a, b, c in self.faces:
            pa, pb, pc = pos[a], pos[b], pos[c]
            n = np.cross(pb - pa, pc - pa); area2 = np.linalg.norm(n)
            if area2 < 1e-14: continue
            n = n / area2; d = -float(np.dot(n, pa))
            plane = np.array([n[0], n[1], n[2], d])
            Q = np.outer(plane, plane) * (0.5 * area2)
            for v in (a, b, c): self.Q[v] += Q
        # boundary penalty quadrics: planes through boundary edges, perp to face
        for (u, v) in self.boundary_edges:
            for fi in self.vfaces[u] & self.vfaces[v]:
                a, b, c = self.faces[fi]
                n = np.cross(pos[b] - pos[a], pos[c] - pos[a])
                ln = np.linalg.norm(n)
                if ln < 1e-14: continue
                n = n / ln
                e = pos[v] - pos[u]; el = np.linalg.norm(e)
                if el < 1e-14: continue
                bn = np.cross(e / el, n); bl = np.linalg.norm(bn)
                if bl < 1e-14: continue
                bn = bn / bl; d = -float(np.dot(bn, pos[u]))
                plane = np.array([bn[0], bn[1], bn[2], d])
                Q = np.outer(plane, plane) * 0.01  # strong seam preservation
                self.Q[u] += Q; self.Q[v] += Q
        self.rep = list(range(len(pos)))          # original -> survivor
        self.members = [[i] for i in range(len(pos))]
        self.version = [0] * len(pos)
        self.heap = []
        for u in range(len(pos)):
            for v in self.adj[u]:
                if u < v: self.push(u, v)
        self.tris = len(faces)

    def edge_cost(self, u, v):
        Q = self.Q[u] + self.Q[v]
        A = Q[:3, :3]; b = Q[:3, 3]
        cand = []
        try:
            x = np.linalg.solve(A + np.eye(3) * 1e-12, -b)
            if np.all(np.isfinite(x)) and np.linalg.norm(x - self.pos[u]) < 0.05:
                cand.append(x)
        except np.linalg.LinAlgError:
            pass
        cand += [self.pos[u], self.pos[v], 0.5 * (self.pos[u] + self.pos[v])]
        best, bestx = None, None
        for x in cand:
            xh = np.array([x[0], x[1], x[2], 1.0])
            cost = float(xh @ Q @ xh)
            if best is None or cost < best: best, bestx = cost, x
        # protect morph-active regions (lips/eyelids) + boundary loops
        act = max(self.activity[u], self.activity[v])
        mult = 1.0 + 300.0 * act
        if u in self.boundary or v in self.boundary: mult *= 20.0
        return best * mult, bestx

    def push(self, u, v):
        if u == v: return
        if u > v: u, v = v, u
        cost, _ = self.edge_cost(u, v)
        heapq.heappush(self.heap, (cost, u, v, self.version[u], self.version[v]))

    def collapse_ok(self, keep, drop, newpos):
        # link condition
        edge_faces = self.vfaces[keep] & self.vfaces[drop]
        opp = set()
        for fi in edge_faces:
            for v in self.faces[fi]:
                if v != keep and v != drop: opp.add(v)
        common = self.adj[keep] & self.adj[drop]
        if common != opp: return False
        # foldover check
        for fi in self.vfaces[drop]:
            if fi in edge_faces or not self.alive_f[fi]: continue
            a, b, c = self.faces[fi]
            old = np.cross(self.pos[b] - self.pos[a], self.pos[c] - self.pos[a])
            pts = [newpos if v == drop else self.pos[v] for v in (a, b, c)]
            new = np.cross(pts[1] - pts[0], pts[2] - pts[0])
            lo, ln = np.linalg.norm(old), np.linalg.norm(new)
            if lo < 1e-14 or ln < 1e-14: return False
            if float(np.dot(old, new)) / (lo * ln) < 0.1: return False
        return True

    def run_to(self, target_tris, morph_sum, morph_count):
        while self.tris > target_tris and self.heap:
            cost, u, v, vu, vv = heapq.heappop(self.heap)
            if not (self.alive_v[u] and self.alive_v[v]): continue
            if vu != self.version[u] or vv != self.version[v]: continue
            if v not in self.adj[u]: continue
            # boundary vertex must survive (seam/loop preservation)
            if u in self.boundary and v not in self.boundary:
                keep, drop = u, v
            elif v in self.boundary and u not in self.boundary:
                keep, drop = v, u
            elif u in self.boundary and v in self.boundary:
                if (min(u, v), max(u, v)) not in self.boundary_edges: continue
                keep, drop = u, v
            else:
                keep, drop = u, v
            _, newpos = self.edge_cost(u, v)
            if keep in self.boundary: newpos = self.pos[keep].copy()
            if not self.collapse_ok(keep, drop, newpos):
                continue
            # perform collapse drop -> keep
            self.pos[keep] = newpos
            self.Q[keep] += self.Q[drop]
            self.alive_v[drop] = False
            morph_sum[:, keep] += morph_sum[:, drop]; morph_count[keep] += morph_count[drop]
            for i in self.members[drop]:
                self.rep[i] = keep
            self.members[keep].extend(self.members[drop]); self.members[drop] = []
            for fi in list(self.vfaces[drop]):
                if not self.alive_f[fi]: continue
                f = self.faces[fi]
                if keep in f:
                    self.alive_f[fi] = False; self.tris -= 1
                    for vtx in f: self.vfaces[vtx].discard(fi)
                else:
                    self.faces[fi] = [keep if vtx == drop else vtx for vtx in f]
                    self.vfaces[keep].add(fi)
            self.vfaces[drop] = set()
            for nb in list(self.adj[drop]):
                self.adj[nb].discard(drop)
                if nb != keep:
                    self.adj[nb].add(keep); self.adj[keep].add(nb)
            self.adj[drop] = set(); self.adj[keep].discard(drop); self.adj[keep].discard(keep)
            self.version[keep] += 1
            for nb in self.adj[keep]: self.push(keep, nb)
        return self.tris

def build_lod(outdir, name, lod_pos, rep, corners, uvs, morph_avg):
    """morph_avg: (52, Nsrc, 3) average delta per survivor representative index.
    Compaction (Abett fix 2026-12-14): contract verts keyed by (rep, uv-cluster),
    NOT (rep, original vt). After QEM a rep absorbs many original verts; keying by
    each absorbed corner's vt duplicated the rep once per absorbed vt (LOD2 was
    12,618 verts / 6,000 tris). Canonical UVs come from the survivor's OWN vt
    corners, clustered at 0.03 UV units so real UV seams stay split; each face
    corner joins the nearest cluster. Unreferenced verts cannot exist by
    construction (verts are only created from surviving face corners) and that
    is asserted below. LOD0 (rep == source vert) is unchanged: exact seam UVs."""
    seen_faces = set(); faces_corners = []
    for tri in corners:
        reps = tuple(rep[c[0]] for c in tri)
        if len(set(reps)) < 3: continue
        key = tuple(sorted(reps))
        if key in seen_faces: continue
        seen_faces.add(key); faces_corners.append(tri)
    # survivor's own vt set -> UV clusters (seam preservation)
    own_vts = defaultdict(set)
    for tri in corners:
        for (sv, vt) in tri:
            if 0 <= vt < len(uvs): own_vts[sv].add(vt)
    rep_clusters = {}
    def clusters_for(r):
        if r not in rep_clusters:
            pts = [uvs[vt] for vt in sorted(own_vts.get(r, ()))] or [np.zeros(2)]
            clusters = []
            for p in pts:
                for cl in clusters:
                    if np.linalg.norm(p - cl[0] / cl[1]) < 0.03:
                        cl[0] = cl[0] + p; cl[1] += 1; break
                else:
                    clusters.append([p.astype(np.float64).copy(), 1])
            rep_clusters[r] = [c[0] / c[1] for c in clusters]
        return rep_clusters[r]
    vmap = {}; verts = []; vert_rep = []; vert_uv = []
    indices = []
    for tri in faces_corners:
        for (sv, vt) in tri:
            r = rep[sv]
            clusters = clusters_for(r)
            corner_uv = uvs[vt] if 0 <= vt < len(uvs) else clusters[0]
            ci = int(np.argmin([np.linalg.norm(corner_uv - c) for c in clusters]))
            key = (r, ci)
            if key not in vmap:
                vmap[key] = len(verts); verts.append(lod_pos[r]); vert_rep.append(r)
                vert_uv.append(clusters[ci])
            indices.append(vmap[key])
    verts = np.array(verts); vert_uv = np.array(vert_uv); indices = np.array(indices, dtype=np.uint32)
    tris = indices.reshape(-1, 3)
    # smooth normals by representative, tangents per contract vertex
    rep_n = defaultdict(lambda: np.zeros(3))
    pa, pb, pc = verts[tris[:,0]], verts[tris[:,1]], verts[tris[:,2]]
    fn = np.cross(pb - pa, pc - pa)
    for i, tri in enumerate(tris):
        for k in tri: rep_n[vert_rep[k]] += fn[i]
    normals = np.zeros_like(verts)
    for i, r in enumerate(vert_rep):
        n = rep_n[r]; l = np.linalg.norm(n)
        normals[i] = n / l if l > 0 else (0, 0, 1)
    tangents = np.zeros((len(verts), 4))
    tan_acc = np.zeros((len(verts), 3))
    for i, tri in enumerate(tris):
        (a, b, c) = tri
        du1 = vert_uv[b] - vert_uv[a]; du2 = vert_uv[c] - vert_uv[a]
        det = du1[0]*du2[1] - du2[0]*du1[1]
        if abs(det) < 1e-12: continue
        t = ((verts[b]-verts[a])*du2[1] - (verts[c]-verts[a])*du1[1]) / det
        for k in tri: tan_acc[k] += t
    for i in range(len(verts)):
        t = tan_acc[i] - normals[i] * np.dot(tan_acc[i], normals[i])
        l = np.linalg.norm(t)
        if l < 1e-9:
            t = np.array([1.,0,0]) if abs(normals[i][0]) < 0.9 else np.array([0.,1,0])
            t = t - normals[i] * np.dot(t, normals[i]); l = np.linalg.norm(t) or 1
        tangents[i] = [*(t/l), 1.0]
    vb = np.zeros((len(verts), 12), dtype=np.float32)
    vb[:, 0:3] = verts; vb[:, 3:6] = normals; vb[:, 6:8] = vert_uv; vb[:, 8:12] = tangents
    files = {}
    def dump(suffix, arr):
        fn = f"{name}.{suffix}.bin"; data = arr.tobytes()
        with open(os.path.join(outdir, fn), 'wb') as fh: fh.write(data)
        files[suffix] = {'file': fn, 'bytes': len(data)}
    dump('vertices', vb); dump('indices', indices)
    morph_index = []; morph_delta = []; ranges = []; offset = 0
    vert_rep_arr = np.array(vert_rep)
    for s in range(52):
        deltas = morph_avg[s][vert_rep_arr]           # (nverts,3)
        mag = np.linalg.norm(deltas, axis=1)
        sel = np.nonzero(mag > 0.0002)[0]            # 0.2mm, meters
        morph_index.append(sel.astype(np.uint32))
        morph_delta.append(deltas[sel].astype(np.float32))
        ranges.append({'offset': int(offset), 'count': int(len(sel))}); offset += len(sel)
    dump('morphIndex', np.concatenate(morph_index) if offset else np.zeros(0, np.uint32))
    dump('morphDelta', np.concatenate(morph_delta) if offset else np.zeros((0,3), np.float32))
    with open(os.path.join(outdir, f'{name}.morphRanges.json'), 'w') as fh:
        json.dump(ranges, fh)
    # compaction + smooth-normal verification stats (measured, in manifest)
    referenced = len(set(indices.tolist()))
    assert referenced == len(verts), f'{name}: {len(verts)-referenced} unreferenced verts'
    unique_reps = len(set(vert_rep))
    nlen = np.linalg.norm(normals, axis=1)
    # duplicate-position verts (UV seams) must share the smooth normal
    by_pos = defaultdict(list)
    for i in range(len(verts)): by_pos[tuple(np.round(verts[i], 6))].append(i)
    seam_groups = [g for g in by_pos.values() if len(g) > 1]
    max_seam_angle = 0.0
    for g in seam_groups:
        for i in g[1:]:
            d = float(np.clip(np.dot(normals[g[0]], normals[i]), -1, 1))
            max_seam_angle = max(max_seam_angle, math.degrees(math.acos(d)))
    total_bytes = sum(f['bytes'] for f in files.values())
    return {'vertices': int(len(verts)), 'triangles': int(len(tris)),
            'uniqueRepresentatives': int(unique_reps),
            'uvSeamDuplicateVerts': int(len(verts) - unique_reps),
            'unreferencedVerts': int(len(verts) - referenced),
            'vertsPerTriangle': round(len(verts) / max(len(tris), 1), 3),
            'totalBufferBytes': int(total_bytes),
            'normals': {'method': 'smooth area-weighted vertex normals (unnormalized '
                        'face cross products accumulated per representative, then '
                        'normalized); NOT flat face normals',
                        'unitLengthMin': float(nlen.min()), 'unitLengthMax': float(nlen.max()),
                        'seamDuplicateGroups': len(seam_groups),
                        'maxSeamNormalAngleDeg': round(max_seam_angle, 4)},
            'vertexStrideBytes': 48, 'indexType': 'u32',
            'morphSparseEntries': int(offset), 'files': files, 'morphRanges': ranges}

# ---------- 01 MAYA female identity preset ----------
# ICT identity000-099 are unlabeled 1-sigma PCA modes. Feminine direction is
# solved, not guessed: anthropometric metrics on fixed neutral vertex sets
# (jaw/neck width, chin size/height, lip/cheek fullness, nose width, brow vs
# forehead) with feminine target deltas, ridge least-squares over the major
# symmetric modes (asymmetric 9/20 excluded). Coefficients stay <1 sigma.
MAYA_MODES = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11]
MAYA_TARGETS_CM = {  # metric: (target delta cm, weight)
    'jawWidth': (-0.50, 3), 'cheekWidth': (-0.10, 1), 'browZ': (-0.10, 1),
    'foreheadZ': (0.05, 1), 'chinZ': (-0.25, 2), 'chinY': (0.35, 1.5),
    'lipZ': (0.15, 2), 'noseWidth': (-0.12, 1.5), 'neckWidth': (-0.45, 2),
    'foreheadWidth': (-0.15, 1), 'cheekFullZ': (0.15, 1.5)}

def _maya_metric_sets(Vcm):
    x, y, z = Vcm[:, 0], Vcm[:, 1], Vcm[:, 2]
    sel = lambda c: np.nonzero(c)[0]
    return {  # name: (vertex indices, axis, 'abs'|'mean')
        'jawWidth': (sel((y > -6.5) & (y < -4.5) & (np.abs(x) > 4.5) & (z < 6)), 0, 'abs'),
        'cheekWidth': (sel((y > 0.5) & (y < 2.5) & (np.abs(x) > 6.5)), 0, 'abs'),
        'browZ': (sel((np.abs(x) < 2.5) & (y > 3.5) & (y < 4.5)), 2, 'mean'),
        'foreheadZ': (sel((np.abs(x) < 2.5) & (y > 6) & (y < 8)), 2, 'mean'),
        'chinZ': (sel((np.abs(x) < 1) & (y > -8.5) & (y < -7)), 2, 'mean'),
        'chinY': (sel((np.abs(x) < 1) & (y > -8.5) & (y < -7.5) & (z > 8)), 1, 'mean'),
        'lipZ': (sel((np.abs(x) < 1.5) & (y > -5) & (y < -3.5) & (z > 9)), 2, 'mean'),
        'noseWidth': (sel((y > -1) & (y < 0.5) & (z > 10.5) & (np.abs(x) > 0.5)), 0, 'abs'),
        'neckWidth': (sel((y > -12) & (y < -10) & (np.abs(x) > 3)), 0, 'abs'),
        'foreheadWidth': (sel((y > 6) & (y < 8) & (np.abs(x) > 5)), 0, 'abs'),
        'cheekFullZ': (sel((np.abs(x) > 3) & (np.abs(x) < 5.5) & (y > -1) & (y < 1.5) & (z > 6)), 2, 'mean')}

def maya_identity(srcdir, V_meters, scale):
    """Returns (V_maya_meters, info). Identity OBJs are plain-text only,
    parsed with our own parser; zero ICT code executed."""
    Vcm = V_meters / scale
    sets = _maya_metric_sets(Vcm)
    names = list(MAYA_TARGETS_CM)
    def metric(Pcm, name):
        idx, ax, kind = sets[name]
        v = Pcm[idx, ax]
        return float(np.abs(v).mean() if kind == 'abs' else v.mean())
    base = {n: metric(Vcm, n) for n in names}
    deltas_m, D = [], []
    for mode in MAYA_MODES:
        P = parse_positions(os.path.join(srcdir, f'identity{mode:03d}.obj'))
        assert len(P) == len(Vcm), f'identity{mode:03d}: {len(P)} vs {len(Vcm)}'
        deltas_m.append((P - Vcm) * scale)
        D.append([metric(P, n) - base[n] for n in names])
    D = np.array(D).T  # metrics x modes, cm per 1 sigma
    t = np.array([MAYA_TARGETS_CM[n][0] for n in names])
    w = np.array([MAYA_TARGETS_CM[n][1] for n in names], dtype=float)
    A = D * w[:, None]
    coeffs = np.linalg.solve(A.T @ A + 0.03 * np.eye(len(MAYA_MODES)), A.T @ (t * w))
    V_maya = V_meters + sum(c * d for c, d in zip(coeffs, deltas_m))
    achieved = D @ coeffs
    info = {'preset': '01 MAYA', 'method': 'ICT identity PCA modes (text-only OBJ, '
            'own parser) with coefficients solved by ridge least-squares against '
            'feminine anthropometric metric targets; asymmetric modes 9/20 excluded',
            'identityFiles': [f'identity{m:03d}.obj' for m in MAYA_MODES],
            'coefficientsSigma': {f'identity{m:03d}': round(float(c), 3)
                                  for m, c in zip(MAYA_MODES, coeffs)},
            'metricsCm': {n: {'neutral': round(base[n], 3),
                              'targetDelta': MAYA_TARGETS_CM[n][0],
                              'achievedDelta': round(float(a), 3),
                              'maya': round(base[n] + float(a), 3)}
                          for n, a in zip(names, achieved)},
            'bboxSizeMeters': (V_maya.max(0) - V_maya.min(0)).tolist(),
            'bboxMinMeters': V_maya.min(0).tolist(),
            'bboxMaxMeters': V_maya.max(0).tolist()}
    return V_maya, info

def main(srcdir, outdir, license_path):
    os.makedirs(outdir, exist_ok=True)
    V, uvs, corners = parse_neutral(os.path.join(srcdir, 'generic_neutral_mesh.obj'))
    bbox_min, bbox_max = V.min(0), V.max(0); size = bbox_max - bbox_min
    height = float(size[1])
    scale = 0.01 if height > 5 else (0.001 if height > 1 else 1.0)
    unit = {0.01: 'centimeters', 0.001: 'millimeters', 1.0: 'meters'}[scale]
    print(f'neutral {len(V)} verts {len(corners)} tris bbox size {size} -> unit {unit}, scale {scale}')
    V = V * scale
    morphs = np.zeros((52, len(V), 3))
    mapping = []
    for i, name in enumerate(ARKIT52):
        files = ict_files(name)
        for fn in files:
            ev = parse_positions(os.path.join(srcdir, fn)) * scale
            assert len(ev) == len(V), f'{fn}: {len(ev)} vs {len(V)}'
            morphs[i] += ev - V
        mapping.append({'arkitIndex': i, 'arkit': name, 'ictFiles': files,
                        'combine': 'sum of _L+_R deltas' if len(files) > 1 else
                                   ('zero-count slot (absent in ICT set)' if not files else 'direct'),
                        'maxDeltaMeters': float(np.linalg.norm(morphs[i], axis=1).max()) if files else 0.0})
    activity = np.linalg.norm(morphs, axis=2).max(0)
    faces = [tuple(c[0] for c in tri) for tri in corners]
    manifest = {
        'source': 'ICT-FaceKit FaceXModel (plain-text OBJ only, own parser)',
        'scope': 'V1 bust/head+shoulders face topology; eyes/hair/outfit Agent 3',
        'units': {'sourceUnit': unit, 'scaleToMeters': scale,
                  'bboxHeightSource': height, 'bboxHeightMeters': height * scale,
                  'bboxSizeMeters': (size * scale).tolist(),
                  'sparseThresholdMeters': 0.0002},
        'wgslPacking': {
            'vertices': '48B stride = 3 x vec4<f32> or flat array<f32> (12 f32/vertex); NEVER array<vec3<f32>>',
            'morphDelta': '12B/entry f32x3 via flat array<f32> indexing (3 f32/entry); NEVER array<vec3<f32>> (16B alignment explodes mesh)',
            'morphIndex': 'u32/entry', 'indices': 'u32',
            'morphRanges': '52 x {offset u32, count u32}'},
        'arkit52': ARKIT52, 'ictToArkit52': mapping,
        'decimation': 'seam-safe QEM edge-collapse, boundary penalty quadrics, boundary vertices survive, morph-activity cost weight, foldover + link-condition checks; NO vertex clustering',
        'lods': {}}
    manifest['compaction'] = ('contract verts keyed by (representative, survivor UV '
        'cluster 0.03) with (pos,uv) dedupe; unreferenced verts pruned/asserted 0; '
        'indices + sparse morphs remapped to compacted verts')
    # LOD0
    morph_avg0 = morphs.copy()
    lod_specs = [('lod0', V.copy(), list(range(len(V))), morph_avg0)]
    manifest['lods']['lod0'] = build_lod(outdir, 'lod0', V, list(range(len(V))), corners, uvs, morph_avg0)
    # QEM to LOD1 then continue to LOD2
    qem = QEM(V, faces, activity)
    print('boundary verts:', len(qem.boundary), 'boundary edges:', len(qem.boundary_edges))
    morph_sum = morphs.copy(); morph_count = np.ones(len(V))
    for lod, target in [('lod1', 16000), ('lod2', 6000)]:
        tris = qem.run_to(target, morph_sum, morph_count)
        rep = list(qem.rep); lod_pos = qem.pos.copy()
        morph_avg = morph_sum / np.maximum(morph_count, 1)[None, :, None]
        lod_specs.append((lod, lod_pos, rep, morph_avg))
        manifest['lods'][lod] = build_lod(outdir, lod, lod_pos, rep, corners, uvs, morph_avg)
        manifest['lods'][lod]['qemTargetTriangles'] = target
        print(lod, 'qem tris', tris, '->', manifest['lods'][lod]['vertices'], 'verts',
              manifest['lods'][lod]['triangles'], 'tris',
              manifest['lods'][lod]['morphSparseEntries'], 'sparse',
              manifest['lods'][lod]['totalBufferBytes'], 'bytes')
    # 01 MAYA female identity preset: same topology/reps/morphs, feminine base.
    # Neutral lod* buffers stay as the neutral preset. Maya LOD positions keep
    # the QEM placement offset (lod_pos - V) applied on the Maya base.
    V_maya, maya_info = maya_identity(srcdir, V, scale)
    manifest['presets'] = {'neutral': {'buffers': 'lod0/lod1/lod2'},
                           'maya': maya_info}
    manifest['presets']['maya']['lods'] = {}
    for lod, lod_pos, rep, morph_avg in lod_specs:
        maya_lod_pos = V_maya + (lod_pos - V)
        stats = build_lod(outdir, f'maya-{lod}', maya_lod_pos, rep, corners, uvs, morph_avg)
        manifest['presets']['maya']['lods'][lod] = stats
        print(f'maya-{lod}', stats['vertices'], 'verts', stats['triangles'], 'tris',
              stats['morphSparseEntries'], 'sparse', stats['totalBufferBytes'], 'bytes')
    print('maya coeffs', maya_info['coefficientsSigma'])
    print('maya bbox m', maya_info['bboxSizeMeters'])
    print('lod0', manifest['lods']['lod0']['vertices'], 'verts',
          manifest['lods']['lod0']['triangles'], 'tris',
          manifest['lods']['lod0']['morphSparseEntries'], 'sparse')
    with open(os.path.join(outdir, 'manifest.json'), 'w') as fh:
        json.dump(manifest, fh, indent=1)
    with open(os.path.join(outdir, 'ict-to-arkit52.json'), 'w') as fh:
        json.dump(mapping, fh, indent=1)
    lic = open(license_path).read()
    with open(os.path.join(outdir, 'THIRD_PARTY_LICENSES.md'), 'w') as fh:
        fh.write('# Third-party licenses\n\n## ICT-FaceKit (ICT Face Model Light)\n'
                 'Source: https://github.com/ICT-VGL/ICT-FaceKit — plain-text OBJ mesh '
                 'data + LICENSE only; no ICT code executed.\n\n```\n' + lic.rstrip() + '\n```\n')
    print('done ->', outdir)

if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2], sys.argv[3])
