// Explicit, same-user, loopback MCP bridge. Never exposes browser credentials.
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { createSessionManager } from './sessions.mjs';
import { loadNativeAuth } from './native-auth.mjs';
import { createNativeTransport } from './native-transport.mjs';
import { createLocalATS } from './local-ats.mjs';
import { createProfileFixture } from './profile-fixture.mjs';
const host='127.0.0.1',port=Number(process.env.TARA_BROWSER_PORT||8767),version='2025-11-25';
if(!Number.isInteger(port)||port<1024||port>65535)throw Error('Invalid loopback port');
const definition=JSON.parse(fs.readFileSync(new URL('../../assets/tools/browser-fixture-definition.json',import.meta.url),'utf8'));
const previewDefinition=JSON.parse(fs.readFileSync(new URL('../../assets/tools/browser-preview-definition.json',import.meta.url),'utf8'));
function token(){
  const dir=path.join(os.homedir(),'Documents/Projects/tara-local-infra/.private');
  const d=fs.lstatSync(dir);
  if(!d.isDirectory()||d.uid!==process.getuid()||(d.mode&0o077)!==0)throw Error('unsafe credential directory');
  const file=fs.openSync(path.join(dir,'playwright-token'),fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW|fs.constants.O_NONBLOCK);
  try {
    const stat=fs.fstatSync(file);
    if(!stat.isFile()||stat.uid!==process.getuid()||stat.nlink!==1||stat.size>128)throw Error('unsafe credential file');
    const value=fs.readFileSync(file,'utf8').trim();
    if(!/^[a-f0-9]{64}$/.test(value))throw Error('invalid credential');
    return value;
  } finally {fs.closeSync(file);}
}
let active=false;
async function exercise(args,preview=false){
  if(!args||typeof args!=='object'||Object.keys(args).length!==1||args.fixture!=='job-application-v1'||active)throw Error('invalid or busy fixture');
  active=true;
  let browser,context;
  try {
    browser=await chromium.connect('ws://127.0.0.1:9223/'+token(),{timeout:4000});
    context=await browser.newContext({serviceWorkers:'block',acceptDownloads:false,...(preview?{viewport:{width:640,height:360},deviceScaleFactor:1}:{})});
    context.setDefaultTimeout(3000);
    // No browser requests to any network. Test page is only in-memory markup.
    await context.route('**/*',route=>route.abort());
    const page=await context.newPage();
    await page.setContent('<form id="fixture"><label>Name <input name="name" required></label><label>Experience <select name="experience" required><option value="">Select</option><option value="three">Three years</option></select></label><label><input type="checkbox" name="reviewed" required> Reviewed fixture</label><button type="button" id="check">Validate fixture</button><output id="receipt"></output></form>');
    if(preview){
      const png=await page.screenshot({type:'png',timeout:3000});
      if(png.length>96*1024)throw Error('preview bound');
      return {content:[{type:'text',text:'Still capture of synthetic fixture only; context closed after capture.'}],structuredContent:{fixture:'job-application-v1',kind:'fixture-still',external_submission:false,png:png.toString('base64')}};
    }
    const schema=await page.locator('form input,form select').evaluateAll(nodes=>nodes.map(n=>({name:n.name,kind:n.tagName==='SELECT'?'select':n.type,required:n.required})));
    const expected=[{name:'name',kind:'text',required:true},{name:'experience',kind:'select',required:true},{name:'reviewed',kind:'checkbox',required:true}];
    if(JSON.stringify(schema)!==JSON.stringify(expected))throw Error('fixture schema changed');
    const missingBefore=await page.locator('form').evaluate(f=>!f.checkValidity());
    if(!missingBefore)throw Error('fixture missing state absent');
    await page.getByRole('textbox',{name:'Name'}).fill('Synthetic Candidate');
    await page.getByLabel('Experience').selectOption('three');
    await page.getByRole('checkbox',{name:'Reviewed fixture'}).check();
    await page.locator('#check').evaluate(btn=>btn.addEventListener('click',()=>{if(document.querySelector('form').checkValidity())document.querySelector('#receipt').textContent='fixture-validation-only';}));
    await page.getByRole('button',{name:'Validate fixture'}).click();
    const receipt=await page.locator('#receipt').textContent();
    if(receipt!=='fixture-validation-only')throw Error('fixture receipt absent');
    const data={fixture:'job-application-v1',fields:schema,missing_before:missingBefore,receipt,external_submission:false};
    return {content:[{type:'text',text:'Synthetic form detected, filled, and locally validated; no website or application was submitted.'}],structuredContent:data};
  } finally {
    try{if(context)await context.close();}finally{try{if(browser)await browser.close();}finally{active=false;}}
  }
}
// User-only native fixture viewer. Handles stay out of MCP, run history and
// model context. Same trusted loopback boundary as the fixture bridge.
let sessionManager, sessionConnection, sessionBrowser;
async function manager(){
  if(!sessionConnection){
    sessionConnection=(async()=>{
      const browser=await chromium.connect('ws://127.0.0.1:9223/'+token(),{timeout:4000});
      sessionBrowser=browser;
      sessionManager=createSessionManager({browser,ttlMs:300_000});
      return sessionManager;
    })();
  }
  // Unknown connection outcome is not silently retried; restart the bridge.
  return sessionConnection;
}
setInterval(()=>{if(atsExecutor)atsExecutor.expire().catch(()=>{});if(sessionManager)sessionManager.expire().catch(()=>{});},1000).unref();
// Native authentication is explicitly configured and independent of the Playwright token.
// Missing configuration disables the native viewer. Never fall back to the old marker header.
let nativeTransport, atsExecutor, profileFixture;
let atsQueue=Promise.resolve();
async function localATS(q,rid){if(process.env.TARA_LOCAL_ATS_ENABLED!=='1')throw Error('Local ATS disabled');if(!atsExecutor){await manager();atsExecutor=createLocalATS({browser:sessionBrowser});}return atsExecutor.dispatch(q,rid);}
function native() {
  if (!nativeTransport) {
    const auth=loadNativeAuth(process.env.TARA_NATIVE_AUTH_FILE,{excludedCredential:token()});
    nativeTransport=createNativeTransport({auth,manager});
  }
  return nativeTransport;
}
const server=http.createServer(async(req,res)=>{
  const reply=(status,data)=>{const out=data===undefined?'':JSON.stringify(data);res.writeHead(status,{'Content-Type':'application/json','Content-Length':Buffer.byteLength(out),'Connection':'close'});res.end(out);};
  if(req.method!=='POST'||!['/mcp','/session','/ats','/profile-fixture'].includes(req.url)||req.headers.host!==host+':'+port||req.headers.origin!==undefined){reply(403);return;}
  if(!/^application\/json(?:;|$)/i.test(req.headers['content-type']||'')||req.headers['transfer-encoding']){reply(415);return;}
  if(req.url==='/ats'||req.url==='/profile-fixture') {
    try {
      const auth=loadNativeAuth(process.env.TARA_NATIVE_AUTH_FILE,{excludedCredential:token()});
      const allowed=['host','authorization','content-type','content-length','connection','accept','x-tara-request-id'];
      if(req.rawHeaders.length>64||Object.keys(req.headers).some(k=>!allowed.includes(k))||!auth.verifyBearerCredential(req.headers.authorization,req.rawHeaders)||!/^([a-f0-9]{32})$/.test(req.headers['x-tara-request-id']||'')||req.headers.connection!=='close')throw Error('Denied');
      const n=Number(req.headers['content-length']);if(!/^[1-9][0-9]{0,7}$/.test(req.headers['content-length']||'')||n>(req.url==='/ats'?8*1024*1024:8192))throw Error('Body bound');
      const chunks=[];let count=0;for await(const chunk of req){count+=chunk.length;if(count>n)throw Error('Body bound');chunks.push(chunk);}if(count!==n)throw Error('Length mismatch');
      const q=JSON.parse(Buffer.concat(chunks).toString('utf8'));
      const result=await (atsQueue=atsQueue.catch(()=>{}).then(async()=>{
        if(req.url==='/ats')return localATS(q,req.headers['x-tara-request-id']);
        if(process.env.TARA_LOCAL_PROFILE_ENABLED!=='1')throw Error('Profile fixture disabled');
        if(!profileFixture){await manager();profileFixture=createProfileFixture({browser:sessionBrowser});}
        return profileFixture.dispatch(q,req.headers['x-tara-request-id']);
      }));reply(200,result);
    }catch{reply(409,{error:'Local fixture unavailable or outcome unknown; do not retry a consumed action.'});}return;
  }
  try{
    const length=Number(req.headers['content-length']);if(!Number.isSafeInteger(length)||length<1||length>8192){reply(413);return;}
    const chunks=[];let count=0;
    for await(const chunk of req){count+=chunk.length;if(count>8192){reply(413);return;}chunks.push(chunk);}
    if(count!==length)throw Error('size');
    const q=JSON.parse(Buffer.concat(chunks).toString('utf8'));
    if(req.url==='/session'){
      try{
        const result=await native().dispatch({
          method:req.method,url:req.url,headers:req.headers,rawHeaders:req.rawHeaders,body:q
        },host+':'+port,req.headers['x-tara-request-id']);
        reply(200,result);
      }catch{reply(409,{error:'Session unavailable; no verified result. Close or inspect worker.'});}
      return;
    }
    if(q.jsonrpc!=='2.0')throw Error('protocol');
    if(q.method==='notifications/initialized'&&q.id===undefined){reply(202);return;}
    if(!Number.isSafeInteger(q.id)||q.id<0)throw Error('id');
    let result;
    if(q.method==='initialize'&&q.params?.protocolVersion===version)result={protocolVersion:version,capabilities:{tools:{}},serverInfo:{name:'tara-fixture-browser',version:'1'}};
    else if(q.method==='tools/list')result={tools:[definition,previewDefinition]};
    else if(q.method==='tools/call'&&[definition.name,previewDefinition.name].includes(q.params?.name)){
      try{result=await exercise(q.params.arguments,q.params.name===previewDefinition.name);}catch{result={isError:true,content:[{type:'text',text:'Fixture failed or unavailable. No verified fixture receipt; inspect the local worker.'}]};}
    }else throw Error('method');
    reply(200,{jsonrpc:'2.0',id:q.id,result});
  }catch{if(!res.headersSent)reply(400);else res.end();}
});
server.requestTimeout=30000;
server.headersTimeout=5000;
server.listen(port,host,()=>console.log(`Trusted fixture-only browser MCP listening on 127.0.0.1:${port}/mcp`));

// Termination stops new requests, drains reserved actions, and closes owned contexts.
let closing=false;
async function shutdown() {
  if(closing)return;
  closing=true;
  server.close();
  try {
    if(nativeTransport)await nativeTransport.shutdown();
    await atsQueue.catch(()=>{});
    if(atsExecutor)await atsExecutor.shutdown();
    if(sessionManager)await sessionManager.shutdown();
    if(sessionBrowser)await sessionBrowser.close();
  } catch { process.exitCode=1; }
}
process.once('SIGINT',shutdown);
process.once('SIGTERM',shutdown);
