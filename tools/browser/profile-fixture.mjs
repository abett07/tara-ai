// Offline synthetic browser storage-state and download fixture. No website login.
import {createHash,randomBytes} from 'node:crypto';
import fs from 'node:fs';
const FILE=fs.readFileSync(new URL('../../assets/tools/resume-fixture.pdf',import.meta.url));
const NAME='tara-fixture.pdf';
const DOMAIN='profile-fixture.invalid';
const sha=b=>createHash('sha256').update(b).digest('hex');
const valid=g=>typeof g==='string'&&/^[a-f0-9]{32}$/.test(g);
const cookie=g=>({name:'tara_fixture_marker',value:g,domain:DOMAIN,path:'/',expires:-1,httpOnly:true,secure:true,sameSite:'Strict'});
function verifyState(state,g){
 if(!state||!Array.isArray(state.cookies)||state.cookies.length!==1||!Array.isArray(state.origins)||state.origins.length!==0)throw Error('Unexpected fixture state');
 const c=state.cookies[0], expected=cookie(g);
 if(Object.keys(expected).some(k=>c[k]!==expected[k]))throw Error('Fixture marker changed');
}
export function createProfileFixture({browser}){
 let busy=false,poisoned=false;
 const consumed=new Set();
 return Object.freeze({
  async dispatch(q,rid){
   if(!q||Object.keys(q).sort().join(',')!=='action,agent,generation'||!Number.isSafeInteger(q.agent)||q.agent<0||!valid(rid)||!valid(q.generation)||!['create','restore','download'].includes(q.action)||busy||poisoned||consumed.has(rid)||consumed.size>=128)throw Error('Fixture unavailable');
   consumed.add(rid);busy=true;
   let context, result;
   try{
    context=await browser.newContext({offline:true,javaScriptEnabled:false,serviceWorkers:'block',acceptDownloads:q.action==='download',storageState:{cookies:q.action==='create'?[]:[cookie(q.generation)],origins:[]}});
    context.setDefaultTimeout(5000);
    await context.route('**/*',r=>r.abort('blockedbyclient'));
    await context.routeWebSocket('**/*',socket=>socket.close());
    if(q.action==='create'){
      if((await context.storageState()).cookies.length!==0)throw Error('New context not empty');
      await context.addCookies([cookie(q.generation)]);
    }
    verifyState(await context.storageState(),q.generation);
    result={generation:q.generation,marker_verified:true,offline:true};
    if(q.action==='download'){
     const page=await context.newPage();
     await page.setContent('<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src \'none\';base-uri \'none\'"><a download="'+NAME+'" href="data:application/pdf;base64,'+FILE.toString('base64')+'">Download synthetic fixture</a>',{timeout:4000});
     const [download]=await Promise.all([page.waitForEvent('download',{timeout:6000}),page.getByRole('link',{name:'Download synthetic fixture',exact:true}).click({timeout:4000})]);
     if(download.suggestedFilename()!==NAME)throw Error('Unexpected filename');
     const stream=await download.createReadStream();
     if(!stream)throw Error('Download stream unavailable');
     let size=0;const chunks=[];
     for await(const b of stream){size+=b.length;if(size>8192)throw Error('Download bound');chunks.push(b);}
     const bytes=Buffer.concat(chunks);
     if(!bytes.equals(FILE))throw Error('Downloaded bytes changed');
     result.download={name:NAME,size,sha256:sha(bytes),bytes:bytes.toString('base64')};
     await download.delete();
    }
   }finally{
    if(!context)poisoned=true;
    try{if(context)await context.close();}catch{poisoned=true;throw Error('Context closure unknown');}finally{busy=false;}
   }
   return {...result,closed:true,receipt:{id:randomBytes(16).toString('hex'),request:rid,agent:q.agent,action:q.action,status:'completed',fixture_only:true}};
  }
 });
}
