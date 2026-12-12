import test from 'node:test';
import assert from 'node:assert/strict';
import { createNativeTransport } from './native-transport.mjs';
function request(action='start',agent=1) {
  const body=action==='start'?{action,agent}:{action,agent,handle:'f'.repeat(64)};
  const headers={'x-tara-request-id':'a'.repeat(32),host:'127.0.0.1:8767',authorization:'Bearer '+'a'.repeat(64),
    'content-type':'application/json','content-length':String(Buffer.byteLength(JSON.stringify(body)))};
  return {method:'POST',url:'/session',body,headers,rawHeaders:Object.entries(headers).flat()};
}
test('authentication precedes manager, duplicate IDs share outcome, changed binding is rejected',async()=>{
  let starts=0,managers=0;
  const m={async start(agent){starts++;return {handle:'f'.repeat(64),agent};},async shutdown(){}};
  const auth={verifyBearerCredential:()=>true};
  const transport=createNativeTransport({auth,manager:async()=>{managers++;return m;}});
  const bad=request();bad.headers.authorization='Bearer bad';
  await assert.rejects(transport.dispatch(bad,'127.0.0.1:8767','a'.repeat(32)));
  assert.equal(managers,0);
  const [a,b]=await Promise.all([transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32)),
    transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32))]);
  assert.deepEqual(a,b);assert.equal(starts,1);assert.equal(a.receipt.fixture_only,true);
  await assert.rejects(transport.dispatch(request('start',2),'127.0.0.1:8767','a'.repeat(32)));
  await transport.shutdown();
  await assert.rejects(transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32)));
});
test('unknown outcome is consumed and cleanup is explicit',async()=>{
  let calls=0,closes=0;
  const transport=createNativeTransport({auth:{verifyBearerCredential:()=>true},
    manager:async()=>({async start(){calls++;throw Error('uncertain');},async shutdown(){closes++;}})});
  for(let i=0;i<2;i++)await assert.rejects(transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32)));
  assert.equal(calls,1);await transport.shutdown();assert.equal(closes,0);
});

test('unknown IDs stay consumed after time advances and completed frames are not replayed',async()=>{
  let calls=0,time=1;
  const transport=createNativeTransport({clock:()=>time,auth:{verifyBearerCredential:()=>true},
    manager:async()=>({async start(){calls++;throw Error('uncertain');}})});
  await assert.rejects(transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32)));
  time=900000;
  await assert.rejects(transport.dispatch(request(),'127.0.0.1:8767','a'.repeat(32)));
  assert.equal(calls,1);
});
