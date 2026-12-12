import test from 'node:test';
import assert from 'node:assert/strict';
import {createProfileFixture} from './profile-fixture.mjs';
const req={agent:0,action:'create',generation:'a'.repeat(32)};
function mock({failClose=false,failCreate=false}={}){
 let created=0;
 return {get created(){return created;},async newContext(options){
   created++;if(failCreate)throw Error('unknown create');
   assert.equal(options.offline,true);assert.equal(options.javaScriptEnabled,false);assert.equal(options.serviceWorkers,'block');
   let state=options.storageState;
   return {setDefaultTimeout(){},async route(){},async routeWebSocket(){},async storageState(){return state;},async addCookies(cookies){state={cookies,origins:[]};},async close(){if(failClose)throw Error('unknown close');}};
 }};
}
test('exact fixture request, one-shot receipt, no arbitrary origin or path',async()=>{
 const browser=mock(),p=createProfileFixture({browser});
 await assert.rejects(p.dispatch({...req,url:'https://example.com'},'b'.repeat(32)));
 const r=await p.dispatch(req,'b'.repeat(32));assert.equal(r.closed,true);assert.equal(r.marker_verified,true);
 await assert.rejects(p.dispatch(req,'b'.repeat(32)));
 assert.equal(browser.created,1);
 const restored=await p.dispatch({...req,action:'restore'},'c'.repeat(32));assert.equal(restored.marker_verified,true);
});
test('unknown context creation or cleanup poisons executor, no automatic reuse',async()=>{
 for(const opt of [{failClose:true},{failCreate:true}]){
  const browser=mock(opt),p=createProfileFixture({browser});
  await assert.rejects(p.dispatch(req,'b'.repeat(32)));
  await assert.rejects(p.dispatch(req,'c'.repeat(32)));
  assert.equal(browser.created,1);
 }
});
