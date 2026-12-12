import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { loadNativeAuth, guardFixtureRequest } from './native-auth.mjs';

const secret = 'a'.repeat(64);
function fixture(t) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'tara-native-auth-'));
  fs.chmodSync(directory, 0o700);
  const file = path.join(directory, 'viewer-token');
  fs.writeFileSync(file, secret, { mode: 0o600 });
  t.after(() => fs.rmSync(directory, {recursive:true,force:true}));
  return {directory,file};
}
function request(body={action:'start',agent:0}) {
  const headers = {'x-tara-request-id':'a'.repeat(32),host:'127.0.0.1:8767',authorization:`Bearer ${secret}`,
    'content-type':'application/json','content-length':String(Buffer.byteLength(JSON.stringify(body))),
    connection:'close'};
  return {method:'POST',url:'/session',headers,rawHeaders:Object.entries(headers).flat(),body};
}
test('private credential loader authenticates explicit raw bearer only', t => {
  const {file} = fixture(t); const auth=loadNativeAuth(file); const q=request();
  assert.equal(auth.verifyBearerCredential(q.headers.authorization,q.rawHeaders),true);
  assert.equal(auth.verifyBearerCredential('Bearer '+ 'b'.repeat(64),q.rawHeaders),false);
  assert.equal(auth.verifyBearerCredential(q.headers.authorization,[...q.rawHeaders,'Authorization',q.headers.authorization]),false);
  assert.equal(auth.verifyBearerCredential(q.headers.authorization,undefined),false);
});
test('loader rejects permissions, links, malformed bytes, owner and missing files with redacted errors', t => {
  const {file,directory}=fixture(t);
  const reject=()=>assert.throws(()=>loadNativeAuth(file),e=>e.message==='Native fixture authentication unavailable');
  fs.chmodSync(file,0o644);reject();fs.chmodSync(file,0o600);
  fs.chmodSync(directory,0o755);reject();fs.chmodSync(directory,0o700);
  fs.writeFileSync(file,Buffer.alloc(64,0xe1));reject();
  fs.writeFileSync(file,secret+'\r\n');reject();
  fs.writeFileSync(file,secret+'\n');assert.ok(loadNativeAuth(file));
  const hard=path.join(directory,'hard');fs.linkSync(file,hard);reject();fs.unlinkSync(hard);
  fs.unlinkSync(file);fs.symlinkSync('absent',file);reject();
  fs.unlinkSync(file);reject();
  fs.writeFileSync(file,secret,{mode:0o600});
  assert.throws(()=>loadNativeAuth(file,{expectedUid:process.getuid()+1}));
});
test('request guard rejects smuggling, browser origins, surplus fields and owner substitution types', () => {
  assert.equal(guardFixtureRequest(request(),'127.0.0.1:8767'),true);
  for (const change of [
    q=>q.method='GET',q=>q.url='/session?x=1',q=>q.body.url='https://example.com',
    q=>q.body.agent=-1,q=>q.body.agent='0',q=>q.headers.origin='http://example.com',
    q=>q.rawHeaders.push('Host','127.0.0.1:8767'),q=>q.rawHeaders.push('Transfer-Encoding','chunked'),
    q=>{q.headers.host='localhost:8767';q.rawHeaders[1]='localhost:8767';},
    q=>q.body={action:'capture',agent:0,handle:'a'.repeat(64),actor:'other'},
  ]) { const q=request();change(q);assert.equal(guardFixtureRequest(q,'127.0.0.1:8767'),false); }
  for(const action of ['takeover','release','click','close']) {
    assert.equal(guardFixtureRequest(request({action,agent:1,handle:'f'.repeat(64)}),'127.0.0.1:8767'),true);
  }
});

test('copied browser credentials cannot serve as native authentication', t => {
  const {file}=fixture(t);
  assert.throws(()=>loadNativeAuth(file,{excludedCredential:secret}),/unavailable/);
  assert.ok(loadNativeAuth(file,{excludedCredential:'b'.repeat(64)}));
  assert.throws(()=>loadNativeAuth(file,{excludedCredential:'invalid'}),/unavailable/);
});
