// Local fixture only. No configurable URL, employer or persistent browser profile.
import {createHash,randomBytes} from 'node:crypto';
import policy from './fixture-policy.cjs';
const {ORIGIN,restrict}=policy;
const hash=v=>createHash('sha256').update(v).digest('hex');
const hex=v=>typeof v==='string'&&/^[a-f0-9]{64}$/.test(v);
const FIELDS=[['first_name','First name','text',true],['last_name','Last name','text',true],['email','Email','email',true],['phone','Phone','tel',false],['location','Location','text',false],['linkedin','LinkedIn URL','url',false],['years_experience','Years of experience','number',false],['work_authorization','Work authorization','text',true],['sponsorship','Requires sponsorship? (yes/no)','text',true],['cover_letter','Cover letter','textarea',false],['resume','Resume (PDF/DOCX/TXT, max 5 MB)','file',true]];
export const catalog=FIELDS.map(([id,label,kind,required])=>({id,label,kind,required}));
export const observation=hash(JSON.stringify(catalog));
function checkFields(fields){return fields&&typeof fields==='object'&&!Array.isArray(fields)&&Object.keys(fields).length===10&&FIELDS.filter(x=>x[0]!=='resume').every(([id,,,required])=>typeof fields[id]==='string'&&fields[id].length<=2048&&fields[id].trim()===fields[id]&&!/[\x00-\x08\x0b\x0c\x0e-\x1f]/.test(fields[id])&&(!required||fields[id].length>0));}
export function createLocalATS({browser,clock=Date.now}) {
 const sessions=new Map(),ledger=new Map();let stopped=false,creating=false,poisoned=false;
 async function owned(agent,handle,recovery=false){const e=sessions.get(handle);if(!e||e.agent!==agent||clock()>=e.expires||e.busy||((e.unknown||poisoned)&&!recovery))throw Error('Local fixture session unavailable');return e;}
 async function close(handle){const e=sessions.get(handle);if(e){if(!e.cleanup)e.cleanup=e.context.close().catch(()=>{poisoned=true;e.unknown=true;throw Error("Context cleanup unknown");});await e.cleanup;sessions.delete(handle);}}
 return {
  async dispatch(q,rid) {
   if(stopped||!q||!Number.isSafeInteger(q.agent)||q.agent<0||!/^[a-f0-9]{32}$/.test(rid)||!['detect','review','submit','reconcile','close'].includes(q.action))throw Error('Invalid local fixture request');
   const keys=q.action==='detect'?['action','agent']:q.action==='review'?['action','agent','session','manifest','fields','resume']:q.action==='submit'?['action','agent','session','manifest','review']:q.action==='reconcile'?['action','agent','session','manifest']:['action','agent','session'];
   if(Object.keys(q).length!==keys.length||keys.some(k=>!Object.hasOwn(q,k)))throw Error('Invalid fields');
   const binding=hash(JSON.stringify(q));if(ledger.has(rid)){const old=ledger.get(rid);if(old.binding!==binding)throw Error('Request already bound');return old.result;}
   if(ledger.size>=512)throw Error('Receipt limit');
   const result=(async()=>{
    let data;
    if(q.action==='detect') {
     if(sessions.size>=1||creating||poisoned)throw Error('Local ATS capacity');creating=true;
     let context;try{context=await browser.newContext({javaScriptEnabled:false,serviceWorkers:'block',acceptDownloads:false,viewport:{width:960,height:720}});}catch{poisoned=true;throw Error('Context creation unknown');}finally{creating=false;}const handle=randomBytes(32).toString('hex');const e={agent:q.agent,context,page:null,expires:clock()+300000,busy:true,unknown:false,manifest:null,review:null,receipt:null};sessions.set(handle,e);
     try{await restrict(context);context.setDefaultTimeout(4000);e.page=await context.newPage();await e.page.goto(ORIGIN+'/apply',{timeout:5000});
      const actual=await e.page.locator('form input,form textarea').evaluateAll(nodes=>nodes.map(n=>({id:n.name,label:n.closest('label').textContent.trim(),kind:n.tagName==='TEXTAREA'?'textarea':n.type,required:n.required})));
      if(JSON.stringify(actual)!==JSON.stringify(catalog))throw Error('Fixture form changed');e.busy=false;data={session:handle,observation,fields:catalog,destination:ORIGIN+'/review'};
     }catch{await close(handle);throw Error('Fixture detection failed');}
    }else{
     if(!hex(q.session))throw Error('Invalid session');const e=await owned(q.agent,q.session,['close','reconcile'].includes(q.action));e.busy=true;
     try{
      if(q.action==='close'){await close(q.session);data={closed:true};}
      else if(q.action==='review') {
       if(e.manifest||!hex(q.manifest)||!checkFields(q.fields)||!q.resume||Object.keys(q.resume).sort().join(',')!=='bytes,name,sha256,size'||!hex(q.resume.sha256)||!Number.isSafeInteger(q.resume.size)||q.resume.size<1||q.resume.size>5*1024*1024||typeof q.resume.bytes!=='string'||q.resume.bytes.length>7*1024*1024||typeof q.resume.name!=='string'||q.resume.name.length>120||!/^[^/\\:\x00-\x1f]{1,120}\.(pdf|docx)$/i.test(q.resume.name))throw Error('Invalid transfer manifest');
       const bytes=Buffer.from(q.resume.bytes,'base64');if(bytes.length!==q.resume.size||hash(bytes)!==q.resume.sha256||bytes.toString('base64')!==q.resume.bytes)throw Error('Original bytes changed');
       e.manifest=q.manifest;e.fields=q.fields;e.original={name:q.resume.name,bytes:bytes.length,sha256:q.resume.sha256};
       for(const [id,,,] of FIELDS.filter(x=>x[0]!=='resume'))await e.page.locator(`[name="${id}"]`).fill(q.fields[id]);
       await e.page.locator('[name="resume"]').setInputFiles({name:q.resume.name,mimeType:q.resume.name.toLowerCase().endsWith('.pdf')?'application/pdf':'application/vnd.openxmlformats-officedocument.wordprocessingml.document',buffer:bytes});
       // Verify the browser's actual multipart bytes before allowing their transfer.
       let wire=false;await e.context.route(ORIGIN+'/review',async route=>{try{const request=route.request();const raw=request.postDataBuffer();if(request.method()!=='POST'||!raw||raw.length>6*1024*1024)throw Error();const form=await new Request(ORIGIN+'/review',{method:'POST',headers:{'content-type':request.headers()['content-type']},body:raw}).formData();const entries=[...form.entries()];if(entries.length!==11||new Set(entries.map(([k])=>k)).size!==11)throw Error();for(const [id,,,] of FIELDS.filter(x=>x[0]!=='resume'))if(form.get(id)!==q.fields[id])throw Error();const file=form.get('resume');if(file.name!==e.original.name||file.size!==e.original.bytes||hash(Buffer.from(await file.arrayBuffer()))!==e.original.sha256)throw Error();wire=true;await route.continue();}catch{await route.abort('blockedbyclient');}});
       await Promise.all([e.page.waitForURL(ORIGIN+'/review'),e.page.getByRole('button',{name:'Review application',exact:true}).click()]);if(!wire)throw Error('No verified multipart transfer');
       const rows=await e.page.locator('table tr').evaluateAll(nodes=>nodes.map(n=>[...n.querySelectorAll('td')].map(v=>v.textContent)));
       for(let i=0;i<10;i++)if(rows[i]?.[0]!==FIELDS[i][1]||rows[i]?.[1]!==q.fields[FIELDS[i][0]])throw Error('Review fields differ');
       if(!rows[10]?.[1].includes(`${e.original.name} (${e.original.bytes} bytes, sha256 ${e.original.sha256.slice(0,16)}`))throw Error('Review file proof differs');
       e.review=hash(JSON.stringify({manifest:e.manifest,fields:e.fields,original:e.original}));data={manifest:e.manifest,review:e.review,original:e.original,fields:e.fields,outbound_bytes_verified:true,external_submission:false};bytes.fill(0);
      }else if(q.action==='submit') {
       if(q.manifest!==e.manifest||q.review!==e.review||!hex(q.review)||e.submissionStarted)throw Error('Submission not reviewed or already consumed');
       e.submissionStarted=true;await e.page.getByRole('checkbox',{name:'I confirm this test application is correct',exact:true}).check();
       await Promise.all([e.page.waitForURL(ORIGIN+'/submit'),e.page.getByRole('button',{name:'Submit application',exact:true}).click()]);
       const body=await e.page.locator('body').innerText();const id=body.match(/ATS-TEST-[0-9]{14}-[A-F0-9]{6}/)?.[0];if(!id)throw Error('No site confirmation');e.receipt=id;
       const receipt=await verifyReceipt(e,id);data={manifest:e.manifest,site_receipt:receipt,fixture_only:true,submission_verified:true};
      }else{
       if(q.manifest!==e.manifest||!e.receipt)throw Error('No known receipt to reconcile');const receipt=await verifyReceipt(e,e.receipt);data={manifest:e.manifest,site_receipt:receipt,fixture_only:true,submission_verified:true};
      }
      return data;
     }catch{e.unknown=true;throw Error('Local ATS outcome unknown; never resubmit');}finally{e.busy=false;}
    }
    return data;
   })().then(data=>({...data,receipt:{request:rid,agent:q.agent,action:q.action,fixture_only:true,status:'completed',id:randomBytes(16).toString('hex')}}));ledger.set(rid,{binding,result});return result;
  },
  async shutdown(){stopped=true;await Promise.allSettled([...ledger.values()].map(v=>v.result));for(const handle of sessions.keys())await close(handle);},
  async expire(){for(const [handle,e] of sessions)if(clock()>=e.expires&&!e.busy)await close(handle);},
 };
 async function verifyReceipt(e,id){
  if(!/^ATS-TEST-[0-9]{14}-[A-F0-9]{6}$/.test(id))throw Error('Invalid receipt reference');
  const response=await e.context.request.get(ORIGIN+'/api/submissions/'+id,{maxRedirects:0,timeout:4000});if(response.status()!==200||Number(response.headers()['content-length'])>16384)throw Error('Missing authoritative receipt');const raw=await response.body();if(raw.length>16384)throw Error('Receipt bounds');const receipt=JSON.parse(raw.toString('utf8'));
  if(receipt.receipt_id!==id||receipt.job!=='Senior Software Engineer (Test Job)'||!checkFields(receipt.fields)||FIELDS.filter(x=>x[0]!=='resume').some(([id])=>receipt.fields[id]!==e.fields[id])||receipt.resume?.filename!==e.original.name||receipt.resume.bytes!==e.original.bytes||receipt.resume.sha256!==e.original.sha256)throw Error('Stored receipt differs from reviewed data');return receipt;
 }
}
