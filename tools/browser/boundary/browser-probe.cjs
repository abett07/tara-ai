// Synthetic only. Requires the exact enforcing candidate profile, no fallback.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {chromium} = require('playwright');
(async () => {
  assert.equal(fs.readFileSync('/proc/self/attr/current','utf8').trim(),
    'tara-boundary-browser (enforce)');
  assert.equal(process.getuid(), 1001);
  const browser = await chromium.launch({headless:true,chromiumSandbox:true,
    args:['--disable-background-networking']});
  try {
    const context = await browser.newContext({javaScriptEnabled:false,
      serviceWorkers:'block',acceptDownloads:false});
    await context.route('**/*',r=>{
      const request=r.request();
      return request.method()==='GET' &&
        ['http://mediator:8080/page','http://mediator:8080/redirect'].includes(request.url())
        ?r.continue():r.abort();
    });
    await context.routeWebSocket('**/*',s=>s.close());
    const page = await context.newPage();
    assert.equal((await page.goto('http://mediator:8080/page',{timeout:5000})).status(),200);
    assert.equal(await page.title(),'Synthetic boundary');
    assert.equal((await context.cookies()).length,0);
    await context.addCookies([{name:'synthetic_marker',value:process.argv[2],
      url:'http://mediator:8080'}]);
    assert.equal((await context.cookies())[0].value,process.argv[2]);
    await context.clearCookies();
    assert.equal((await page.goto('http://mediator:8080/redirect',{timeout:5000})).status(),502);
    const sandbox=await browser.newContext({offline:true,serviceWorkers:'block'});
    const status=await sandbox.newPage();
    await status.goto('chrome://sandbox');
    const body=await status.locator('body').innerText();
    assert.match(body,/Seccomp-BPF sandbox\s+Yes/);
    assert.match(body,/PID namespaces\s+Yes/);
    assert.match(body,/Network namespaces\s+Yes/);
    await sandbox.close();
    await context.close();
  } finally {await browser.close();}
})().catch(()=>{console.error('Synthetic browser probe failed; no fallback');process.exitCode=1;});
