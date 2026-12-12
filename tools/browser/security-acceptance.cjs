// Authorized synthetic-only acceptance inside the existing browser container.
const {chromium}=require('playwright');const fs=require('node:fs');const assert=require('node:assert/strict');const net=require('node:net');const dns=require('node:dns').promises;
const {allowed,restrict,ORIGIN}=require('./fixture-policy.cjs');
async function tcp(host,port){return new Promise(resolve=>{const s=net.connect({host,port});let done=false;const end=v=>{if(done)return;done=true;s.destroy();resolve(v);};s.setTimeout(1500,()=>end(false));s.on('connect',()=>end(true));s.on('error',()=>end(false));});}
let stage="connect";
(async()=>{
 const key=fs.readFileSync('/run/secrets/playwright_token','utf8').trim();assert.match(key,/^[a-f0-9]{64}$/);
 const browser=await chromium.connect('ws://127.0.0.1:9223/'+key);const contexts=[];
 try {
  stage="sandbox";const sandbox=await browser.newContext({serviceWorkers:'block'});contexts.push(sandbox);const status=await sandbox.newPage();await status.goto('chrome://sandbox');const text=await status.locator('body').innerText();assert.match(text,/Seccomp-BPF sandbox\s+Yes/);assert.match(text,/PID namespaces\s+Yes/);assert.match(text,/Network namespaces\s+Yes/);
  stage="contexts";const a=await browser.newContext({javaScriptEnabled:false,serviceWorkers:'block',acceptDownloads:false});const b=await browser.newContext({javaScriptEnabled:false,serviceWorkers:'block',acceptDownloads:false});contexts.push(a,b);await restrict(a);await restrict(b);
  const page=await a.newPage();await page.goto(ORIGIN+'/apply');assert.match(await page.title(),/Apply/);
  const resolved=await dns.lookup('ats-fixture');assert.match(resolved.address,/^172\.|^10\.|^192\.168\./);
  for(const target of ['http://127.0.0.1:8090/','http://169.254.169.254/','http://192.0.2.1/','https://example.invalid/','http://ats-fixture:8090@127.0.0.1/','http://ats-fixture:8090/apply?next=outside'])assert.equal(allowed(target,'GET','document'),false);
  stage="subresources";const denied=[];page.on('requestfailed',r=>denied.push(r.url()));
  await page.setContent('<img src="http://ats-fixture:8090/health"><iframe src="http://192.0.2.1/"></iframe>');await page.waitForLoadState('load');assert(denied.length>=2);assert(denied.every(u=>!allowed(u,'GET','image')));
  // A controlled synthetic redirect is fulfilled locally; its destination must be rejected.
  stage="redirect";await a.route(ORIGIN+'/apply',route=>route.fulfill({status:302,headers:{location:'http://192.0.2.1/'},body:''}),{times:1});let redirected=false;try{await page.goto(ORIGIN+'/apply',{timeout:3000});}catch{redirected=true;}assert(redirected);assert(denied.includes('http://192.0.2.1/'));
  stage="profile isolation";await a.addCookies([{name:'tara_synthetic_marker',value:'synthetic-only',url:ORIGIN}]);assert.equal((await b.cookies(ORIGIN)).length,0);
  const p1=await a.newPage();await p1.goto(ORIGIN+'/apply');await p1.evaluate(()=>localStorage.setItem('tara_synthetic','fixture-only'));const p2=await b.newPage();await p2.goto(ORIGIN+'/apply');assert.equal(await p2.evaluate(()=>localStorage.getItem('tara_synthetic')),null);
  stage="network and process restrictions";const external=await tcp('192.0.2.1',443);assert.equal(external,false);
  let nnp=false,seccomp=false,unsandboxed=false;for(const name of fs.readdirSync('/proc').filter(v=>/^\d+$/.test(v))){try{const args=fs.readFileSync('/proc/'+name+'/cmdline','utf8');if(!args.includes('/chrome'))continue;const st=fs.readFileSync('/proc/'+name+'/status','utf8');nnp ||= /NoNewPrivs:\s+1/.test(st);seccomp ||= /Seccomp:\s+2/.test(st);unsandboxed ||= args.split('\0').includes('--no-sandbox');}catch{}}
  assert(nnp&&seccomp&&!unsandboxed);console.log(JSON.stringify({sandbox:{pid_namespace:true,network_namespace:true,seccomp_bpf:true,no_new_privileges:nnp,no_unsandboxed_flag:!unsandboxed},fixture_dns:resolved.address,external_test_net_tcp_blocked:!external,route_tests:{redirect_denied:redirected,subresources_denied:true,private_origins_denied:true,service_workers_blocked:true},isolation:{synthetic_cookies_separate:true,synthetic_local_storage_separate:true},real_sites_enabled:false}));
 }finally{for(const c of contexts)await c.close();await browser.close();}
})().catch(()=>{console.error('Security acceptance failed at '+stage+'; no credentials or control endpoints emitted.');process.exit(1);});
