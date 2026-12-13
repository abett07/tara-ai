// Fixture-only boundary helpers. No credential defaults, generation, logging or I/O
// at import time. Loading is explicit; the returned verifier retains the secret.
import fs from 'node:fs';
import path from 'node:path';
import { timingSafeEqual } from 'node:crypto';

const HEX = /^[0-9a-f]{64}$/;
const AUTH = /^Bearer ([0-9a-f]{64})$/;
const FAILURE = 'Native fixture authentication unavailable';

function safeStat(stat, uid, directory) {
  return (directory ? stat.isDirectory() : stat.isFile()) && stat.uid === uid &&
    (stat.mode & 0o7777) === (directory ? 0o700 : 0o600) &&
    (directory || (stat.nlink === 1 && (stat.size === 64 || stat.size === 65)));
}
function sameFile(a, b) {
  return a.dev === b.dev && a.ino === b.ino;
}

/** Read exactly one explicitly supplied private file. Throws a redacted error.
 * expectedUid defaults to the running uid; an explicit uid supports service setup.
 * POSIX O_NOFOLLOW/O_NONBLOCK/O_DIRECTORY are required, never silently omitted.
 */
export function loadNativeAuth(secretPath, { expectedUid = process.getuid?.(), excludedCredential } = {}) {
  let directoryFd, fileFd;
  const bytes = Buffer.alloc(66); // One byte beyond the maximum, including LF.
  try {
    if (typeof secretPath !== 'string' || !path.isAbsolute(secretPath) ||
        !Number.isSafeInteger(expectedUid) || expectedUid < 0 ||
        ['O_NOFOLLOW', 'O_NONBLOCK', 'O_DIRECTORY'].some(k => !fs.constants[k])) throw Error();
    const parent = path.dirname(secretPath);
    const flags = fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW | fs.constants.O_NONBLOCK;
    directoryFd = fs.openSync(parent, flags | fs.constants.O_DIRECTORY);
    const directory = fs.fstatSync(directoryFd);
    if (!safeStat(directory, expectedUid, true)) throw Error();
    fileFd = fs.openSync(secretPath, flags);
    const before = fs.fstatSync(fileFd);
    if (!safeStat(before, expectedUid, false)) throw Error();
    let count = 0;
    while (count < bytes.length) {
      const read = fs.readSync(fileFd, bytes, count, bytes.length - count, null);
      if (read === 0) break;
      count += read;
    }
    const after = fs.fstatSync(fileFd);
    const parentAfter = fs.lstatSync(parent);
    const namedFile = fs.lstatSync(secretPath);
    if (!safeStat(after, expectedUid, false) || !sameFile(before, after) ||
        before.size !== after.size || before.mtimeMs !== after.mtimeMs ||
        before.ctimeMs !== after.ctimeMs || !safeStat(parentAfter, expectedUid, true) ||
        !sameFile(directory, parentAfter) || !safeStat(namedFile, expectedUid, false) ||
        !sameFile(after, namedFile) || count !== before.size ||
        (count === 65 && bytes[64] !== 10)) throw Error();
    // Validate bytes, not a lossy ASCII decoding of potentially non-ASCII input.
    for (let i = 0; i < 64; i++) {
      if (!(bytes[i] >= 48 && bytes[i] <= 57) && !(bytes[i] >= 97 && bytes[i] <= 102)) throw Error();
    }
    if (excludedCredential !== undefined) {
      if (typeof excludedCredential !== 'string' || !HEX.test(excludedCredential)) throw Error();
      const excluded = Buffer.from(excludedCredential, 'utf8');
      try { if (timingSafeEqual(bytes.subarray(0, 64), excluded)) throw Error(); }
      finally { excluded.fill(0); }
    }
    const secret = Buffer.from(bytes.subarray(0, 64));
    return Object.freeze({
      verifyBearerCredential: (authorization, rawHeaders) =>
        verifyBearerCredential(secret, authorization, rawHeaders),
    });
  } catch {
    throw new Error(FAILURE);
  } finally {
    bytes.fill(0);
    if (fileFd !== undefined) fs.closeSync(fileFd);
    if (directoryFd !== undefined) fs.closeSync(directoryFd);
  }
}

// Raw headers are mandatory: Node's normalized headers can hide duplicates.
function rawHeaderMap(rawHeaders) {
  if (!Array.isArray(rawHeaders) || rawHeaders.length % 2 !== 0 || rawHeaders.length > 64) return null;
  const map = Object.create(null);
  for (let i = 0; i < rawHeaders.length; i += 2) {
    const name = rawHeaders[i], value = rawHeaders[i + 1];
    if (typeof name !== 'string' || !/^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(name) ||
        typeof value !== 'string' || value.length > 8192 || /[\r\n\0]/.test(value)) return null;
    const key = name.toLowerCase();
    if (Object.hasOwn(map, key)) return null;
    map[key] = value;
  }
  return map;
}

/** Explicit bearer check; equal-length valid credentials use timingSafeEqual.
 * Prefer the bound verifier from loadNativeAuth so callers never hold the secret.
 */
export function verifyBearerCredential(secret, authorization, rawHeaders) {
  const raw = rawHeaderMap(rawHeaders);
  if (!Buffer.isBuffer(secret) || secret.length !== 64 ||
      typeof authorization !== 'string' || !raw || raw.authorization !== authorization) return false;
  const match = AUTH.exec(authorization);
  if (!match) return false;
  const candidate = Buffer.from(match[1], 'utf8');
  try { return timingSafeEqual(secret, candidate); }
  finally { candidate.fill(0); }
}

function exactFields(value, fields) {
  if (!value || typeof value !== 'object' || Array.isArray(value) ||
      ![Object.prototype, null].includes(Object.getPrototypeOf(value))) return false;
  const keys = Reflect.ownKeys(value);
  return keys.length === fields.length && fields.every(k =>
    Object.hasOwn(value, k) && Object.getOwnPropertyDescriptor(value, k)?.enumerable &&
    Object.hasOwn(Object.getOwnPropertyDescriptor(value, k), 'value'));
}

/** Pure guard over an explicit projection, not an IncomingMessage.
 * body is a decoded JSON object. The integration must bound/read JSON to the
 * declared content-length (1..8192 bytes) before passing that object here.
 * Authentication is separate: BOTH this guard and the bound verifier must pass.
 */
export function guardFixtureRequest(request, expectedHost) {
  try {
    const hostMatch = /^(?:127\.0\.0\.1|\[::1\]):([1-9][0-9]{0,4})$/.exec(expectedHost);
    if (typeof expectedHost !== 'string' || !hostMatch || Number(hostMatch[1]) > 65535 ||
        !exactFields(request, ['method', 'url', 'headers', 'rawHeaders', 'body']) ||
        request.method !== 'POST' || request.url !== '/session') return false;
    const raw = rawHeaderMap(request.rawHeaders);
    const allowed = ['host', 'authorization', 'content-type', 'content-length', 'connection', 'accept', 'x-tara-request-id'];
    if (!raw || !/^[a-f0-9]{32}$/.test(raw['x-tara-request-id'] ?? '') || Object.keys(raw).some(k => !allowed.includes(k)) || raw.host !== expectedHost ||
        !AUTH.test(raw.authorization ?? '') ||
        !/^application\/json(?:; charset=utf-8)?$/i.test(raw['content-type'] ?? '') ||
        !/^[1-9][0-9]{0,3}$/.test(raw['content-length'] ?? '') || Number(raw['content-length']) > 8192 ||
        (raw.connection !== undefined && raw.connection !== 'close')) return false;
    if (!exactFields(request.headers, Object.keys(raw)) ||
        Object.keys(raw).some(k => request.headers[k] !== raw[k])) return false;
    const body = request.body;
    const action = Object.getOwnPropertyDescriptor(body ?? {}, 'action')?.value;
    const fields = action === 'start' ? ['action', 'agent'] :
      action === 'capture' || action === 'observe' ? ['action', 'agent', 'handle', 'actor'] :
      action === 'navigate' ? ['action', 'agent', 'handle', 'target', 'actor'] :
      ['takeover', 'release', 'click', 'close'].includes(action) ? ['action', 'agent', 'handle'] : null;
    if (!fields || !exactFields(body, fields) || !Number.isSafeInteger(body.agent) || body.agent < 0) return false;
    if (action !== 'start' && (typeof body.handle !== 'string' || !HEX.test(body.handle))) return false;
    if (action === 'capture' || action === 'observe' || action === 'navigate') {
      if (!['human', 'agent'].includes(body.actor)) return false;
    }
    return action !== 'navigate' || ['synthetic:start', 'synthetic:article'].includes(body.target);
  } catch { return false; }
}
