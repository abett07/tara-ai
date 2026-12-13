import test from 'node:test';
import assert from 'node:assert/strict';
import { createSessionManager } from './sessions.mjs';

function png() {
  const b = Buffer.alloc(33);
  Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]).copy(b);
  b.writeUInt32BE(13, 8);
  b.write('IHDR', 12);
  b.writeUInt32BE(640, 16);
  b.writeUInt32BE(360, 20);
  return b; // Header fixture only; no real browser or image decoder involved.
}
function deferred() {
  let resolve;
  const promise = new Promise((r) => { resolve = r; });
  return { promise, resolve };
}
function fixture() {
  let time = 100;
  const contexts = [];
  const browser = { async newContext(options) {
    const c = { options, closes: 0, shots: [], clicks: [], url: 'about:blank',
      async route(pattern, handler) { this.pattern = pattern; this.routeHandler = handler; },
      async newPage() { return this.page; },
      async close() { this.closes++; if (this.closeError) throw Error('close uncertain'); },
    };
    c.page = {
      url: () => c.url,
      async setContent(html, options) { c.html = html; c.contentOptions = options; },
      async content() { return c.html || ''; },
      async screenshot(options) {
        c.shots.push(options);
        if (c.wait) await c.wait.promise;
        if (c.shotError) throw Error('unknown screenshot');
        return c.image ?? png();
      },
      mouse: { async click(...args) { c.clicks.push(args); } },
    };
    contexts.push(c);
    return c;
  } };
  return { contexts, browser, manager: createSessionManager({browser, clock: () => time, ttlMs: 100}),
    setTime(value) { time = value; } };
}

test('explicit starts, isolation, owner checks, capacity and owned cleanup', async () => {
  const f = fixture(); const m = f.manager;
  for (const id of [-1, 0.5, NaN, '0', Number.MAX_SAFE_INTEGER + 1]) {
    await assert.rejects(m.start(id), /agent ID/);
  }
  const a = await m.start(0); const b = await m.start(1);
  assert.match(a.handle, /^[a-f0-9]{64}$/);
  assert.notEqual(a.handle, b.handle);
  await assert.rejects(m.start(0), /capacity/);
  await assert.rejects(m.start(2), /capacity/);
  await assert.rejects(m.capture(1, a.handle), /owner/);
  assert.throws(() => m.close(1, a.handle), /owner/);
  assert.equal((await m.capture(0, a.handle)).frame, 1);
  assert.equal((await m.capture(0, a.handle)).frame, 2);
  assert.equal((await m.capture(1, b.handle)).frame, 1);
  await m.close(0, a.handle);
  assert.equal(f.contexts[0].closes, 1);
  assert.equal(f.contexts[1].closes, 0);
  await m.start(2);
  await assert.rejects(m.capture(0, a.handle), /owner/);
});

test('fresh contexts deny network, workers, downloads and arbitrary navigation', async () => {
  const f = fixture(); const a = await f.manager.start(0); const c = f.contexts[0];
  assert.deepEqual(c.options.viewport, {width: 640, height: 360});
  assert.equal(c.options.serviceWorkers, 'block');
  assert.equal(c.options.acceptDownloads, false);
  assert.equal(c.options.javaScriptEnabled, false);
  assert.equal(c.options.offline, true);
  assert.deepEqual(c.options.storageState, {cookies: [], origins: []});
  let reason;
  await c.routeHandler({abort: async (value) => { reason = value; }});
  assert.equal(c.pattern, '**/*'); assert.equal(reason, 'blockedbyclient');
  assert.match(c.html, /form-action 'none'/);
  assert.match(c.html, /type="button"/);
  c.url = 'https://unapproved.invalid';
  await assert.rejects(f.manager.capture(0, a.handle), /unknown/);
  assert.equal(c.shots.length, 0); assert.equal(c.closes, 1);
});

test('structured observation and synthetic navigation are bounded', async () => {
  const f = fixture(); const m = f.manager; const {handle} = await m.start(0);
  const start = await m.observe(0, handle);
  assert.equal(start.url, 'about:blank');
  assert.equal(start.title, 'Synthetic session');
  assert.match(start.text, /No website was contacted/);
  assert.equal(start.links.length, 0);
  assert.match(start.digest, /^[a-f0-9]{64}$/);
  await assert.rejects(m.navigate(0, handle, 'https://example.com/'), /Unknown synthetic page/);
  await assert.rejects(m.navigate(0, handle, 'synthetic:missing'), /Unknown synthetic page/);
  const moved = await m.navigate(0, handle, 'synthetic:article');
  assert.equal(moved.document_revision, 2);
  const article = await m.observe(0, handle);
  assert.equal(article.title, 'Synthetic article');
  assert.equal(article.document_revision, 2);
  assert.deepEqual(article.links, ['https://example.com/one', 'https://example.com/two']);
  assert.match(article.text, /Bounded text extracted/);
  await m.enterHumanControl(0, handle);
  await assert.rejects(m.observe(0, handle), /Controller/);
  await m.observe(0, handle, 'human');
});

test('takeover transition table and fixed pointer region', async () => {
  const f = fixture(); const m = f.manager; const {handle} = await m.start(0);
  await assert.rejects(m.exitHumanControl(0, handle), /transition/);
  await assert.rejects(m.capture(0, handle, 'human'), /Controller/);
  for (const point of [null, {}, {x: NaN,y: 70}, {x: 32,y: Infinity},
    {x: 31,y: 70}, {x: 192,y: 70}, {x: 40,y: 63}, {x: 40,y: 104}]) {
    await assert.rejects(m.click(0, handle, point), /coordinates/);
  }
  await m.click(0, handle, {x: 32,y: 64});
  await m.enterHumanControl(0, handle);
  await assert.rejects(m.enterHumanControl(0, handle), /transition/);
  await assert.rejects(m.capture(0, handle), /Controller/);
  await assert.rejects(m.click(0, handle, {x: 40,y: 70}), /Controller/);
  await m.click(0, handle, {x: 191.5,y: 103.5}, 'human');
  await m.capture(0, handle, 'human');
  await assert.rejects(m.capture(0, handle, 'other'), /controller/);
  await m.exitHumanControl(0, handle);
  await m.capture(0, handle);
  assert.equal(f.contexts[0].clicks.length, 2);
});

test('no overlapping captures or transitions; close invalidates pending output', async () => {
  const f = fixture(); const m = f.manager; const {handle} = await m.start(0);
  const c = f.contexts[0]; c.wait = deferred();
  const capture = m.capture(0, handle);
  await Promise.resolve();
  await assert.rejects(m.capture(0, handle), /busy/);
  await assert.rejects(m.enterHumanControl(0, handle), /transition/);
  await assert.rejects(m.click(0, handle, {x: 40,y: 70}), /busy/);
  await m.close(0, handle); c.wait.resolve();
  await assert.rejects(capture, /unknown/);
  assert.equal(c.shots.length, 1); assert.equal(c.closes, 1);
});

test('PNG bounds and failures invalidate without replay', async () => {
  for (const image of [Buffer.alloc(96 * 1024 + 1), Buffer.alloc(33),
    new Uint8Array(33), (() => { const b = png(); b.writeUInt32BE(641, 16); return b; })()]) {
    const f = fixture(); const {handle} = await f.manager.start(0);
    f.contexts[0].image = image;
    await assert.rejects(f.manager.capture(0, handle), /unknown/);
    assert.equal(f.contexts[0].closes, 1);
    await assert.rejects(f.manager.capture(0, handle), /owner/);
    assert.equal(f.contexts[0].shots.length, 1);
  }
  const f = fixture(); const {handle} = await f.manager.start(0);
  f.contexts[0].shotError = true;
  await assert.rejects(f.manager.capture(0, handle), /unknown/);
  assert.equal(f.contexts[0].closes, 1);
});

test('expiry at boundary, expired in-flight results, invalid clocks', async () => {
  const f = fixture(); const a = await f.manager.start(0);
  f.setTime(199); await f.manager.capture(0, a.handle);
  const c = f.contexts[0]; c.wait = deferred();
  const pending = f.manager.capture(0, a.handle); await Promise.resolve();
  f.setTime(200); c.wait.resolve();
  await assert.rejects(pending, /unknown/);
  assert.equal(c.closes, 1);
  const b = await f.manager.start(0);
  f.setTime(300); assert.equal(await f.manager.expire(), 1);
  await assert.rejects(f.manager.capture(0, b.handle), /owner/);
  f.setTime(299); await assert.rejects(f.manager.start(1), /clock/);
  f.setTime(NaN); await assert.rejects(f.manager.expire(), /clock/);
});

test('failed cleanup is quarantined and never retried', async () => {
  const f = fixture(); const {handle} = await f.manager.start(0);
  f.contexts[0].closeError = true;
  await assert.rejects(f.manager.close(0, handle), /uncertain/);
  await assert.rejects(f.manager.close(0, handle), /uncertain/);
  await assert.rejects(f.manager.capture(0, handle), /unavailable/);
  await assert.rejects(f.manager.start(0), /capacity/);
  await f.manager.start(1);
  await assert.rejects(f.manager.start(2), /capacity/);
  f.setTime(200); await assert.rejects(f.manager.expire(), /unknown/);
  assert.equal(f.contexts[0].closes, 1);
});

test('start failure closes only returned context; uncertain creation reserves slot', async () => {
  const f = fixture(); const original = f.browser.newContext;
  f.browser.newContext = async (options) => {
    const c = await original(options);
    c.newPage = async () => { throw Error('initialization failed'); };
    return c;
  };
  await assert.rejects(f.manager.start(0), /unknown/);
  assert.equal(f.contexts[0].closes, 1);
  f.browser.newContext = async () => { throw Error('creation uncertain'); };
  await assert.rejects(f.manager.start(0), /unknown/);
  await assert.rejects(f.manager.start(0), /capacity/);
});

test('expiry racing startup closes context once after creation returns', async () => {
  const f = fixture(); const gate = deferred(); const original = f.browser.newContext;
  f.browser.newContext = async (options) => { await gate.promise; return original(options); };
  const pending = f.manager.start(0);
  const rejection = assert.rejects(pending, /unknown/);
  f.setTime(200); const expiry = f.manager.expire();
  gate.resolve(); await rejection; await expiry;
  assert.equal(f.contexts[0].closes, 1);
  assert.equal(f.contexts[0].html, undefined);
});

test('shutdown closes owned contexts and refuses subsequent starts', async () => {
  const f=fixture();
  await f.manager.start(0);
  await f.manager.start(1);
  await f.manager.shutdown();
  assert.deepEqual(f.contexts.map(c=>c.closes),[1,1]);
  await assert.rejects(f.manager.start(2),/stopped/);
});
