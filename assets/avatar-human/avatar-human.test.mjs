// Allowlist parity proof for the MAYA human bust page (node, no cargo).
// Every human asset must be in src/avatar_web.rs ASSETS (exact-match loopback
// allowlist), every include_bytes! file must exist, and every path the page
// fetches/imports must resolve to an allowlisted path. No CDN.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, existsSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url)); // assets/avatar-human
const root = resolve(here, '..', '..');
const rs = readFileSync(join(root, 'src/avatar_web.rs'), 'utf8');
const page = readFileSync(join(here, 'index.html'), 'utf8');

const assets = [...rs.matchAll(/path: "([^"]+)",\s*\n\s*content_type: [^,]+,\s*\n\s*bytes: include_bytes!\(\s*"([^"]+)"\s*\)/g)]
  .map(m => ({ path: m[1], file: m[2] }));
const allow = new Set(assets.map(a => a.path));

test('allowlist parsed and human assets present', () => {
  assert.ok(assets.length >= 40, `assets=${assets.length}`);
  for (const p of [
    '/assets/avatar-human/index.html',
    '/assets/avatar-human/agent3/agent3-tsl.js',
    '/assets/avatar-human/agent3/agent3-fix-geometry.js',
    '/assets/avatar-human/agent3/agent3-assets.js',
    '/assets/avatar-human/agent3/avatar-materials.js',
    '/assets/avatar-human/agent3/skin-lut.png',
    '/assets/avatar-human/agent4/sparse-morphs.js',
    '/assets/avatar-human/ict/manifest.json',
    '/assets/avatar-human/ict/THIRD_PARTY_LICENSES.md',
    ...[0, 1, 2].flatMap(n => [
      `/assets/avatar-human/ict/lod${n}.vertices.bin`,
      `/assets/avatar-human/ict/lod${n}.indices.bin`,
      `/assets/avatar-human/ict/lod${n}.morphIndex.bin`,
      `/assets/avatar-human/ict/lod${n}.morphDelta.bin`,
      `/assets/avatar-human/ict/lod${n}.morphRanges.json`,
    ]),
  ]) assert.ok(allow.has(p), `missing allowlist ${p}`);
});

test('every include_bytes file exists and is non-empty', () => {
  for (const a of assets) {
    const f = resolve(root, 'src', a.file);
    assert.ok(existsSync(f), `${a.path} -> ${a.file} missing`);
    assert.ok(statSync(f).size > 0, `${a.path} empty`);
  }
});

test('page imports/fetches resolve inside the allowlist, no CDN', () => {
  assert.ok(!/https?:\/\/(?!127\.0\.0\.1)/.test(page), 'external URL in page');
  const refs = [
    ...page.matchAll(/from '(\.[^']+)'/g),
    ...page.matchAll(/loadAsync\('(\.[^']+)'\)/g),
    ...page.matchAll(/"(three[^"]*)":"([^"]+)"/g),
  ].map(m => m[2] || m[1]);
  assert.ok(refs.length >= 8, `refs=${refs.length}`);
  for (const r of refs) {
    const abs = new URL(r, 'http://127.0.0.1/assets/avatar-human/index.html').pathname;
    if (abs.endsWith('/')) continue; // three/addons/ prefix, unused by page
    assert.ok(allow.has(abs), `${r} -> ${abs} not allowlisted`);
  }
  // ICT buffers are fetched as ./ict/lodN.<part> for lod0/1/2
  for (const n of [0, 1, 2]) for (const part of
    ['vertices.bin', 'indices.bin', 'morphIndex.bin', 'morphDelta.bin', 'morphRanges.json'])
    assert.ok(allow.has(`/assets/avatar-human/ict/lod${n}.${part}`));
});

test('badge derives from real backend; morph ranges are 52 and consistent', () => {
  for (const s of ['three-webgpu', 'three-webgl-fallback', 'fallback-2d', 'rendererBadge'])
    assert.ok(page.includes(s), s);
  for (const n of [0, 1, 2]) {
    const ranges = JSON.parse(readFileSync(join(here, `ict/lod${n}.morphRanges.json`), 'utf8'));
    assert.equal(ranges.length, 52);
    assert.equal(ranges[51].count, 0, 'tongueOut zero-count slot');
    const total = ranges.reduce((a, r) => a + r.count, 0);
    assert.equal(total * 4, statSync(join(here, `ict/lod${n}.morphIndex.bin`)).size);
    assert.equal(total * 12, statSync(join(here, `ict/lod${n}.morphDelta.bin`)).size);
    assert.equal(statSync(join(here, `ict/lod${n}.vertices.bin`)).size % 48, 0);
  }
  const lic = readFileSync(join(here, 'ict/THIRD_PARTY_LICENSES.md'), 'utf8');
  assert.ok(lic.includes('USC Institute for Creative Technologies'));
});
