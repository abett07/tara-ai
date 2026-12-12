import { randomBytes } from 'node:crypto';

const WIDTH = 640;
const HEIGHT = 360;
const MAX_PNG = 96 * 1024;
const HTML = `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'"><style>body{margin:0;background:#eee;color:#222;font:16px sans-serif}form{position:absolute;left:24px;top:24px;width:240px;height:120px}button{position:absolute;left:8px;top:40px;width:160px;height:40px}</style></head><body><form aria-label="Synthetic form"><label>Synthetic session</label><button type="button">Inert test button</button></form></body></html>`;
const fail = (message) => { throw new Error(message); };
const agentId = (id) => {
  if (!Number.isSafeInteger(id) || id < 0) fail('Invalid agent ID');
};

/**
 * Synthetic-only session manager; injected browser must implement Playwright's
 * newContext, context route/newPage/close and page setContent/url/screenshot/
 * mouse.click interfaces. Never launches or closes the supplied browser.
 *
 * API: start(agentId) -> {handle, expiresAt}; capture(agentId, handle, actor?)
 * -> {frame, png}; enterHumanControl/exitHumanControl(agentId, handle);
 * click(agentId, handle, {x,y}, actor?); close(agentId, handle); expire().
 * actor is 'agent' (default) or 'human'. Only the active controller can capture
 * or click; takeover transitions reject while an operation is in flight.
 * Expiry uses the injected monotonically nondecreasing millisecond clock.
 * No timers: the host must call expire() to reclaim idle expired sessions.
 *
 * Caller is trusted to authenticate humans, bind agent IDs and approve actions.
 * Handles are capabilities, not authentication. Browser/context objects must
 * stay exclusive to this manager. No URL, keyboard, storage or host APIs exist.
 * A browser failure invalidates the session, with one cleanup attempt only.
 * Failed/unknown cleanup retains capacity until this manager is discarded.
 */
export function createSessionManager({ browser, clock = Date.now, ttlMs = 60_000 }) {
  if (!browser || typeof browser.newContext !== 'function') fail('Browser required');
  if (typeof clock !== 'function' || !Number.isSafeInteger(ttlMs) || ttlMs <= 0) {
    fail('Invalid clock or lifetime');
  }
  const sessions = new Map();
  const agents = new Set();
  let lastNow = -1;
  let stopped = false;
  function now() {
    const value = clock();
    if (!Number.isSafeInteger(value) || value < 0 || value < lastNow) fail('Invalid clock');
    lastNow = value;
    return value;
  }
  function owned(id, handle) {
    agentId(id);
    const s = sessions.get(handle);
    if (!s || s.agent !== id) fail('Unknown session or owner');
    return s;
  }
  function dispose(s) {
    s.dead = true;
    if (!s.cleanup) {
      s.cleanup = (async () => {
        // No context returned means creation outcome is unknown: quarantine.
        if (s.creation) await s.creation;
        if (!s.context) fail('Unknown context creation outcome');
        await s.context.close();
        sessions.delete(s.handle);
        agents.delete(s.agent);
      })();
    }
    return s.cleanup;
  }
  async function live(s) {
    if (s.dead || s.starting) fail('Session unavailable');
    if (now() >= s.expiresAt) {
      await dispose(s);
      fail('Session expired');
    }
  }
  function fixed(s) {
    if (s.page.url() !== 'about:blank') fail('Unexpected page location');
  }
  async function operation(id, handle, actor, action) {
    const s = owned(id, handle);
    // Validation errors have no browser side effect and do not destroy sessions.
    if (actor !== 'agent' && actor !== 'human') fail('Invalid controller');
    await live(s);
    if (s.dead || s.busy) fail('Session busy or unavailable');
    if (s.control !== actor) fail('Controller unavailable');
    s.busy = true;
    try {
      fixed(s);
      const result = await action(s);
      fixed(s);
      await live(s);
      if (s.dead) fail('Session unavailable');
      return result;
    } catch {
      await dispose(s).catch(() => {});
      fail('Session operation outcome unknown; session invalidated');
    } finally {
      s.busy = false;
    }
  }
  async function transition(id, handle, from, to) {
    const s = owned(id, handle);
    await live(s);
    if (s.dead || s.busy || s.control !== from) fail('Invalid control transition');
    s.control = to;
  }
  return Object.freeze({
    async start(id) {
      agentId(id);
      if (stopped) fail('Session manager stopped');
      const time = now();
      if (agents.has(id) || sessions.size >= 2) fail('Session capacity unavailable');
      if (!Number.isSafeInteger(time + ttlMs)) fail('Invalid expiry');
      const handle = randomBytes(32).toString('hex');
      const s = { agent: id, handle, expiresAt: time + ttlMs, starting: true,
        dead: false, busy: false, control: 'agent', frame: 0 };
      sessions.set(handle, s);
      agents.add(id);
      try {
        s.creation = browser.newContext({ viewport: { width: WIDTH, height: HEIGHT },
          deviceScaleFactor: 1, serviceWorkers: 'block', acceptDownloads: false,
          javaScriptEnabled: false, offline: true, storageState: { cookies: [], origins: [] } }).then((context) => { s.context = context; });
        await s.creation;
        if (s.dead) fail('Session unavailable');
        await s.context.route('**/*', (route) => route.abort('blockedbyclient'));
        s.page = await s.context.newPage();
        await s.page.setContent(HTML, { waitUntil: 'load', timeout: 5_000 });
        fixed(s);
        s.starting = false;
        await live(s);
        return Object.freeze({ handle, expiresAt: s.expiresAt });
      } catch {
        await dispose(s).catch(() => {});
        fail('Session start outcome unknown; session invalidated');
      }
    },
    capture(id, handle, actor = 'agent') {
      return operation(id, handle, actor, async (s) => {
        const png = await s.page.screenshot({ type: 'png', fullPage: false,
          clip: { x: 0, y: 0, width: WIDTH, height: HEIGHT },
          animations: 'disabled', timeout: 5_000 });
        // Enforce byte and IHDR bounds before returning any browser output.
        if (!Buffer.isBuffer(png) || png.length < 33 || png.length > MAX_PNG ||
            !png.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])) ||
            png.readUInt32BE(8) !== 13 || png.toString('ascii', 12, 16) !== 'IHDR' ||
            png.readUInt32BE(16) !== WIDTH || png.readUInt32BE(20) !== HEIGHT) {
          fail('Invalid PNG');
        }
        if (s.frame >= Number.MAX_SAFE_INTEGER) fail('Frame limit');
        return { frame: ++s.frame, png };
      });
    },
    enterHumanControl: (id, handle) => transition(id, handle, 'agent', 'human'),
    exitHumanControl: (id, handle) => transition(id, handle, 'human', 'agent'),
    click(id, handle, point, actor = 'agent') {
      // The only clickable region is the fixed inert button, inside the form.
      if (!point || !Number.isFinite(point.x) || !Number.isFinite(point.y) ||
          point.x < 32 || point.x >= 192 || point.y < 64 || point.y >= 104) {
        return Promise.reject(new Error('Invalid synthetic form coordinates'));
      }
      return operation(id, handle, actor, (s) => s.page.mouse.click(point.x, point.y,
        { button: 'left', clickCount: 1 }));
    },
    close(id, handle) { return dispose(owned(id, handle)); },
    async shutdown() {
      stopped = true;
      const results = await Promise.allSettled([...sessions.values()].map(dispose));
      if (results.some(r => r.status === 'rejected')) fail('Shutdown cleanup outcome unknown');
    },
    async expire() {
      const time = now();
      const expired = [...sessions.values()].filter((s) => time >= s.expiresAt);
      const results = await Promise.allSettled(expired.map(dispose));
      if (results.some((r) => r.status === 'rejected')) fail('Expiry cleanup outcome unknown');
      return expired.length;
    },
  });
}
