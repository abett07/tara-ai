import {localBrowser,Stagehand} from "@browserbasehq/stagehand";
import {createRequire} from "node:module";
import assert from "node:assert/strict";
import {performance} from "node:perf_hooks";
import fs from "node:fs";
fs.mkdirSync("/tmp/tara-eval-home",{mode:0o700});
process.env.HOME="/tmp/tara-eval-home";process.env.XDG_CONFIG_HOME="/tmp/tara-eval-home";process.env.XDG_CACHE_HOME="/tmp/tara-eval-home";
const require=createRequire("/opt/tara-desktop/package.json");
const {chromium}=require("playwright");
const executablePath=chromium.executablePath();
const html='<!doctype html><html><title>Synthetic form</title><label for="candidate">Candidate</label><input id="candidate" required><label for="experience">Experience</label><select id="experience"><option>one</option><option>three</option></select><p id="result">No submission</p></html>';
const url="data:text/html,"+encodeURIComponent(html);
async function assertSandbox(page){
    await page.goto("chrome://sandbox");
    const status=await page.locator("body").textContent();
    assert.match(status,/Seccomp-BPF sandbox\s*Yes/i);
    assert.match(status,/PID namespaces\s*Yes/i);
    assert.match(status,/Network namespaces\s*Yes/i);
}
async function runPlaywright(){
    const b=await chromium.launch({executablePath,headless:true,chromiumSandbox:true});
    try{
        const p=await b.newPage();
        await assertSandbox(p);
        const start=performance.now();
        await p.goto(url);
        assert.equal(await p.title(),"Synthetic form");
        await p.locator("#candidate").fill("Synthetic");
        assert.equal(await p.locator("#candidate").inputValue(),"Synthetic");
        assert.equal(await p.locator("#result").textContent(),"No submission");
        console.log("Playwright deterministic synthetic pass, elapsed_ms="+Math.round(performance.now()-start));
    }finally{await b.close();}
}
async function runStagehand(){
    const b=await localBrowser.launch({executablePath,headless:true,chromiumSandbox:true,acceptDownloads:false});
    let sh;
    try{
        sh=await Stagehand.create({browser:b});
        const pages=await b.context.pages();
        assert(pages.length>0);
        const p=pages[0];
        await assertSandbox(p);
        const start=performance.now();
        await p.goto(url);
        await p.locator("#candidate").fill("Synthetic");
        assert.equal(await p.locator("#candidate").inputValue(),"Synthetic");
        assert.equal(await p.locator("#result").textContent(),"No submission");
        console.log("Stagehand deterministic synthetic pass, elapsed_ms="+Math.round(performance.now()-start));
    }finally{try{await sh?.close();}finally{await b.close();}}
}
await runPlaywright();
await runStagehand();
