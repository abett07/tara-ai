// The native fixture transport is separate from the MCP/browser-provider credential.
import { createHash, randomBytes } from 'node:crypto';
import { guardFixtureRequest } from './native-auth.mjs';

export function createNativeTransport({auth, manager, clock=Date.now}) {
  if (!auth || typeof auth.verifyBearerCredential !== 'function') throw Error('Native authentication required');
  const receipts = new Map();
  let stopped=false;
  return Object.freeze({
    async dispatch(request, expectedHost, requestId) {
      if (stopped || !/^[a-f0-9]{32}$/.test(requestId ?? '') ||
          request.headers['x-tara-request-id'] !== requestId ||
          !guardFixtureRequest(request,expectedHost) ||
          !auth.verifyBearerCredential(request.headers.authorization,request.rawHeaders)) {
        throw Error('Native fixture request refused');
      }
      const now=clock();
      if(!Number.isSafeInteger(now)||now<0)throw Error('Invalid transport clock');

      const binding=createHash('sha256').update(JSON.stringify(request.body)).digest('hex');
      const existing=receipts.get(requestId);
      if(existing) {
        if(existing.binding!==binding)throw Error('Request ID already bound');
        if(existing.captureCompleted)throw Error('Capture request already consumed');
        return existing.result;
      }
      if(receipts.size>=2048)throw Error('Receipt capacity reached');
      // Reserve before dispatch. A rejected/unknown operation remains consumed.
      const result=(async()=>{
        const q=request.body;
        const m=await manager();
        let data;
        if(q.action==='start')data=await m.start(q.agent);
        else if(q.action==='capture') {
          const frame=await m.capture(q.agent,q.handle,q.actor);
          data={frame:frame.frame,png:frame.png.toString('base64')};
        } else if(q.action==='observe') {
          data=await m.observe(q.agent,q.handle,q.actor);
        } else if(q.action==='navigate') {
          const target=q.target;
          if(target!=='synthetic:start'&&target!=='synthetic:article')throw Error('Invalid synthetic page');
          data=await m.navigate(q.agent,q.handle,target,q.actor);
        } else {
          if(q.action==='takeover')await m.enterHumanControl(q.agent,q.handle);
          else if(q.action==='release')await m.exitHumanControl(q.agent,q.handle);
          else if(q.action==='click')await m.click(q.agent,q.handle,{x:100,y:84},'human');
          else await m.close(q.agent,q.handle);
          data={ok:true};
        }
        return { ...data, receipt:{id:randomBytes(16).toString('hex'),request:requestId,
          agent:q.agent,action:q.action,status:'completed',fixture_only:true} };
      })();
      const entry={binding,result,captureCompleted:false};
      receipts.set(requestId,entry);
      try {
        return await result;
      } finally {
        // Retain the consumed ID but never retain completed frame pixels in the replay ledger.
        if(request.body.action==='capture') {
          entry.captureCompleted=true;
          entry.result=null;
        }
      }
    },
    async shutdown() {
      stopped=true;
      // Wait for already reserved operations before closing owned contexts.
      await Promise.allSettled([...receipts.values()].map(entry=>entry.result).filter(Boolean));
      // Only the host owns context cleanup; stopping transport must never create a browser.
      receipts.clear();
    },
  });
}
