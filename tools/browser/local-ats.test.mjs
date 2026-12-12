import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createLocalATS,catalog} from './local-ats.mjs';
const rid=n=>n.toString(16).padStart(32,'0');
function fake(){let closed=0,created=0;const context={setDefaultTimeout(){},async route(){},async routeWebSocket(){},async close(){closed++;},async newPage(){return{async goto(){},locator(){return{async evaluateAll(){return catalog;}}}};}};return {browser:{async newContext(){created++;return context;}},counts:()=>({created,closed})};}
test('detection request is idempotent and bound to exact owner/body',async()=>{const f=fake(),ats=createLocalATS(f);const a=await ats.dispatch({action:'detect',agent:4},rid(1));assert.deepEqual(await ats.dispatch({action:'detect',agent:4},rid(1)),a);await assert.rejects(ats.dispatch({action:'detect',agent:5},rid(1)));await assert.rejects(ats.dispatch({action:'close',agent:5,session:a.session},rid(2)));await ats.dispatch({action:'close',agent:4,session:a.session},rid(3));assert.deepEqual(f.counts(),{created:1,closed:1});await ats.shutdown();});
test('unknown operations quarantine session but always permit owner cleanup',async()=>{const f=fake(),ats=createLocalATS(f);const a=await ats.dispatch({action:'detect',agent:4},rid(1));await assert.rejects(ats.dispatch({action:'submit',agent:4,session:a.session,manifest:'a'.repeat(64),review:'b'.repeat(64)},rid(2)));await assert.rejects(ats.dispatch({action:'submit',agent:4,session:a.session,manifest:'a'.repeat(64),review:'b'.repeat(64)},rid(3)));await ats.dispatch({action:'close',agent:4,session:a.session},rid(4));assert.equal(f.counts().closed,1);await ats.shutdown();});
test('expiry closes only owned ephemeral context; no implicit reconnection',async()=>{let now=0;const f=fake(),ats=createLocalATS({...f,clock:()=>now});const a=await ats.dispatch({action:'detect',agent:0},rid(1));now=300001;await ats.expire();await assert.rejects(ats.dispatch({action:'close',agent:0,session:a.session},rid(2)));assert.equal(f.counts().closed,1);await ats.shutdown();});
test('simultaneous creation is bounded to one context',async()=>{const f=fake(),ats=createLocalATS(f);const results=await Promise.allSettled([ats.dispatch({action:'detect',agent:0},rid(1)),ats.dispatch({action:'detect',agent:1},rid(2))]);assert.equal(results.filter(x=>x.status==='fulfilled').length,1);await ats.shutdown();assert.equal(f.counts().created,1);});

test('unknown creation and failed closure retain quarantine, no new contexts or cleanup replay',async()=>{
 for(const failCreate of [true,false]){
  let created=0,closed=0;
  const ats=createLocalATS({browser:{async newContext(){created++;if(failCreate)throw Error('creation unknown');return{setDefaultTimeout(){},async route(){},async routeWebSocket(){},async close(){closed++;throw Error('closure unknown');},async newPage(){return{async goto(){},locator(){return{async evaluateAll(){return catalog;}}}};}};}}});
  if(failCreate){await assert.rejects(ats.dispatch({action:'detect',agent:0},rid(1)));}else{
    const a=await ats.dispatch({action:'detect',agent:0},rid(1));
    await assert.rejects(ats.dispatch({action:'close',agent:0,session:a.session},rid(2)));
    await assert.rejects(ats.dispatch({action:'close',agent:0,session:a.session},rid(3)));
    assert.equal(closed,1);
  }
  await assert.rejects(ats.dispatch({action:'detect',agent:1},rid(4)));
  assert.equal(created,1);
 }
});
