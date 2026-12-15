// Headed avatar materials verifier: Brave headed (X11 ozone, PRIME+ICD),
// CDP only for navigation/extraction/capture. Serves own worktree loopback.
import { spawn } from 'node:child_process';
import { writeFileSync, mkdirSync, readdirSync, openSync } from 'node:fs';
const xauth = readdirSync('/run/user/1000').find(f=>f.startsWith('.mutter-Xwaylandauth.'));

const ROOT = '/run/media/gypsy/frr/tara-build/avatar-materials-headed-respawn';
const OUT = ROOT + '/evidence/swarm2-respawn-avatar-materials-headed';
mkdirSync(OUT, { recursive: true });
const sleep = ms => new Promise(r => setTimeout(r, ms));

const server = spawn('python3', ['-m', 'http.server', '18766', '--bind', '127.0.0.1', '--directory', ROOT], { stdio: 'ignore' });
const env = { ...process.env,
  DISPLAY: ':0', XDG_RUNTIME_DIR: '/run/user/1000', WAYLAND_DISPLAY: 'wayland-0', XAUTHORITY: xauth ? '/run/user/1000/'+xauth : '',
  DBUS_SESSION_BUS_ADDRESS: 'unix:path=/run/user/1000/bus',
  __NV_PRIME_RENDER_OFFLOAD: '1', __GLX_VENDOR_LIBRARY_NAME: 'nvidia',
  __VK_LAYER_NV_optimus: 'NVIDIA_only',
  VK_ICD_FILENAMES: '/usr/share/vulkan/icd.d/nvidia_icd.json',
  VK_DRIVER_FILES: '/usr/share/vulkan/icd.d/nvidia_icd.json',
};
const brave = spawn('/usr/bin/brave-browser', [
  '--ozone-platform=x11', '--user-data-dir=/tmp/avatar-mat-headed-profile',
  '--remote-debugging-port=9477', '--no-first-run', '--no-default-browser-check',
  '--enable-unsafe-webgpu', '--use-angle=vulkan',
  '--enable-features=Vulkan,VulkanFromANGLE,DefaultANGLEVulkan',
  '--window-size=1100,1280', '--window-position=40,20', 'about:blank',
], { env, stdio: ['ignore', openSync(OUT+'/brave.log','w'), openSync(OUT+'/brave.log','a')] });

let wsUrl;
for (let i = 0; i < 60; i++) {
  try { const j = await (await fetch('http://127.0.0.1:9477/json/list')).json();
    wsUrl = j.find(t => t.type === 'page')?.webSocketDebuggerUrl; if (wsUrl) break; } catch {}
  await sleep(500);
}
if (!wsUrl) { console.error('NO_CDP'); brave.kill(); server.kill(); process.exit(1); }
const ws = new WebSocket(wsUrl);
await new Promise(r => ws.onopen = r);
let id = 0; const pending = new Map(); const consoleLines = [];
ws.onmessage = e => { const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  if (m.method === 'Runtime.consoleAPICalled') consoleLines.push(m.params.args.map(a => a.value ?? a.description ?? '').join(' '));
  if (m.method === 'Runtime.exceptionThrown') consoleLines.push('EXCEPTION ' + (m.params.exceptionDetails?.text ?? ''));
};
const send = (method, params = {}) => new Promise(res => {
  const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
const ev = async expr => (await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true })).result?.result?.value;
await send('Page.enable'); await send('Runtime.enable');

const results = [];
async function shot(name, url) {
  await send('Page.navigate', { url });
  let info = null;
  for (let i = 0; i < 80; i++) { await sleep(500);
    info = await ev(`window.__avatar ? JSON.stringify({path:window.__avatar.path,backend:window.__avatar.backend,character:window.__avatar.character,bodyColor:window.__avatar.bodyColor,clips:window.__avatar.clips,morphMeshes:window.__avatar.morphMeshes,envOk:window.__avatar.avatarLook?.environment?.ok,envErr:String(window.__avatar.avatarLook?.environment?.error?.message??''),materials:window.__avatar.avatarLook?.materials?.total,status:document.getElementById('status')?.textContent,badge:document.getElementById('badge')?.textContent,title:document.title,visibility:document.visibilityState,hasFocus:document.hasFocus()}) : null`);
    if (info) break;
  }
  await sleep(2500); // let frames/pose settle headed
  const adapter = await ev(`(async()=>{try{const a=await navigator.gpu?.requestAdapter({powerPreference:'high-performance'});return a?JSON.stringify({vendor:a.info?.vendor,architecture:a.info?.architecture,device:a.info?.device,description:a.info?.description,isFallbackAdapter:a.info?.isFallbackAdapter}):'no-adapter'}catch(e){return 'adapter-error '+e.message}})()`);
  const s = await send('Page.captureScreenshot', { format: 'png' });
  const bytes = Buffer.from(s.result.data, 'base64');
  writeFileSync(`${OUT}/${name}.png`, bytes);
  const rec = { name, url, info: info ? JSON.parse(info) : null, adapter, pngBytes: bytes.length };
  results.push(rec);
  console.log('SHOT', name, bytes.length, info, adapter);
}

const B = 'http://127.0.0.1:18766/assets/avatar-web/index.html';
await shot('studio-cloud-webgpu', `${B}?character=cloud&pose=idle`);
await shot('studio-bean-webgpu', `${B}?character=bean&pose=happy`);
await shot('studio-cloud-webgl-forced', `${B}?character=cloud&pose=idle&renderer=webgl`);
await shot('threejs-proto-cloud', 'http://127.0.0.1:18766/prototypes/avatar-webgpu/index.html?character=cloud');
writeFileSync(`${OUT}/result.json`, JSON.stringify({ results, consoleLines }, null, 2));
console.log('DONE', JSON.stringify(results.map(r => [r.name, r.info?.path, r.info?.envOk])));
ws.close(); brave.kill(); server.kill();
await sleep(1000);
process.exit(0);
