// Foreground offline MCP fixture only. No Notion credentials or outbound HTTP.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {randomUUID,createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
export const WORKSPACE='11111111-1111-4111-8111-111111111111';
export const PAGE='22222222-2222-4222-8222-222222222222';
const ROOT='44444444-4444-4444-8444-444444444444';
const VERSION='2026-12-01';
export const definitions=JSON.parse(fs.readFileSync(new URL('../../fixtures/notion/tools.json',import.meta.url),'utf8'));
const uuid=v=>typeof v==='string'&&/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(v);
const bounded=(v,max)=>typeof v==='string'&&v.trim().length>0&&Buffer.byteLength(v)<=max&&!/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(v);
const rich=text=>[{type:'text',text:{content:text,link:null},plain_text:text}];
function source(p){return {fixture:true,notion_version:VERSION,workspace_id:WORKSPACE,page:{object:'page',id:p.id,last_edited_time:'2026-12-13T00:00:00.000Z',parent:{type:'page_id',page_id:p.parent},properties:{title:{type:'title',title:rich(p.title)}}},blocks:{object:'list',results:[{object:'block',id:p.block,type:'paragraph',paragraph:{rich_text:rich(p.body)}}],has_more:false,next_cursor:null}};}
export async function createFixture(statePath,{port=0,failAfterWrite=false,schemaRevision=1}={}){
 if(!path.isAbsolute(statePath)||![1,2].includes(schemaRevision)||!Number.isInteger(port)||port<0||port>65535)throw Error('Invalid fixture configuration');
 let state={fixture:true,workspace_id:WORKSPACE,writes:0,pages:[{id:ROOT,parent:ROOT,block:randomUUID(),title:'Synthetic fixture root',body:'Synthetic root'},{id:PAGE,parent:ROOT,block:randomUUID(),title:'Synthetic Notion page',body:'Synthetic source paragraph'}]};
 if(fs.existsSync(statePath)){
  const fd=fs.openSync(statePath,fs.constants.O_RDONLY|fs.constants.O_NOFOLLOW);
  try{const stat=fs.fstatSync(fd);if(!stat.isFile()||stat.size>131072||(stat.mode&0o777)!==0o600)throw Error('Unsafe fixture state');state=JSON.parse(fs.readFileSync(fd,'utf8'));}finally{fs.closeSync(fd);}
 }
 if(state.fixture!==true||state.workspace_id!==WORKSPACE||!Number.isSafeInteger(state.writes)||state.writes<0||!Array.isArray(state.pages)||state.pages.length<2||state.pages.length>64||state.pages.some(p=>!uuid(p.id)||!uuid(p.parent)||!uuid(p.block)||!bounded(p.title,100)||!bounded(p.body,1000))||new Set(state.pages.map(p=>p.id)).size!==state.pages.length)throw Error('Invalid synthetic fixture state');
 function save(){const bytes=JSON.stringify(state);if(Buffer.byteLength(bytes)>131072)throw Error('Fixture state bound');const temp=statePath+'.'+randomUUID()+'.tmp';const fd=fs.openSync(temp,fs.constants.O_CREAT|fs.constants.O_EXCL|fs.constants.O_WRONLY,0o600);try{fs.writeFileSync(fd,bytes);fs.fsyncSync(fd);}finally{fs.closeSync(fd);}fs.renameSync(temp,statePath);}
 if(!fs.existsSync(statePath))save();
 const journal=[];const catalog=definitions.map(d=>({...d,description:d.description+(schemaRevision===2?' Fixture schema revision 2.':'')}));
 const server=http.createServer(async(req,res)=>{
  const reply=(status,v)=>{if(res.writableEnded)return;const body=v===undefined?'':JSON.stringify(v);res.writeHead(status,{'Content-Type':'application/json','Content-Length':Buffer.byteLength(body),'Connection':'close'});res.end(body);};
  if(req.url!=='/mcp'||req.method!=='POST')return reply(405,{error:'Fixture POST only'});
  if(req.headers.host!==`127.0.0.1:${server.address().port}`||req.headers.origin)return reply(421,{error:'Fixture origin denied'});
  if(req.headers.authorization||req.headers.cookie)return reply(403,{error:'Credentials forbidden on synthetic fixture'});
  let size=0,chunks=[];
  try{for await(const chunk of req){size+=chunk.length;if(size>16384){reply(413,{error:'Fixture request too large'});return;}chunks.push(chunk);}}catch{return reply(400,{error:'Incomplete request'});}
  let v;try{v=JSON.parse(Buffer.concat(chunks));}catch{return reply(400,{error:'Invalid JSON'});}
  if(v.jsonrpc!=='2.0'||typeof v.method!=='string')return reply(400,{error:'Invalid fixture RPC'});
  journal.push({method:v.method,tool:v.params?.name??null,arguments_digest:createHash('sha256').update(JSON.stringify(v.params?.arguments??{})).digest('hex')});
  if(journal.length>1024){server.close();return reply(429,{error:'Fixture request budget exhausted'});}
  if(v.method==='notifications/initialized')return reply(202);
  const done=result=>reply(200,{jsonrpc:'2.0',id:v.id,result});
  if(v.method==='initialize')return done({protocolVersion:'2025-11-25',capabilities:{tools:{}},serverInfo:{name:'tara-notion-offline-fixture',version:String(schemaRevision)}});
  if(v.method==='tools/list')return done({tools:catalog});
  if(v.method!=='tools/call')return reply(200,{jsonrpc:'2.0',id:v.id,error:{code:-32601,message:'Fixture method denied'}});
  const name=v.params?.name,args=v.params?.arguments;
  const tool=catalog.find(t=>t.name===name);
  const denied=()=>done({isError:true,content:[{type:'text',text:'Synthetic fixture scope or arguments denied; no live Notion request.'}]});
  if(!tool||!args||Array.isArray(args)||typeof args!=='object'||Object.keys(args).length!==tool.inputSchema.required.length||tool.inputSchema.required.some(k=>typeof args[k]!=='string')||Object.keys(args).some(k=>!Object.hasOwn(tool.inputSchema.properties,k))||args.workspace_id!==WORKSPACE)return denied();
  if(name==='TARA_NOTION_FIXTURE_READ_PAGE'){
   const page=state.pages.find(p=>p.id===args.page_id);if(!page)return denied();return done({content:[{type:'text',text:JSON.stringify(source(page))}],isError:false});
  }
  if(!uuid(args.parent_page_id)||!state.pages.some(p=>p.id===args.parent_page_id)||!bounded(args.title,100)||/[\n\t]/.test(args.title)||!bounded(args.body,1000)||state.pages.length>=64)return denied();
  const page={id:randomUUID(),parent:args.parent_page_id,block:randomUUID(),title:args.title,body:args.body};state.pages.push(page);state.writes++;save();
  if(failAfterWrite){req.socket.destroy();return;}
  return done({content:[{type:'text',text:JSON.stringify(source(page))}],isError:false});
 });
 server.requestTimeout=5000;server.headersTimeout=5000;server.maxHeadersCount=32;
 await new Promise((resolve,reject)=>{server.once('error',reject);server.listen(port,'127.0.0.1',resolve);});
 return {endpoint:`http://127.0.0.1:${server.address().port}/mcp`,journal,readState:()=>structuredClone(state),async close(){server.closeAllConnections();await new Promise(resolve=>server.close(resolve));}};
}
if(process.argv[1]&&fileURLToPath(import.meta.url)===path.resolve(process.argv[1])){
 const args=process.argv.slice(2);const arg=name=>args[args.indexOf(name)+1];
 if(!args.includes('--state'))throw Error('Explicit disposable --state required');
 const fixture=await createFixture(path.resolve(arg('--state')),{port:args.includes('--port')?Number(arg('--port')):8093,failAfterWrite:args.includes('--fail-after-write'),schemaRevision:args.includes('--schema-revision')?Number(arg('--schema-revision')):1});
 process.stdout.write(JSON.stringify({endpoint:fixture.endpoint,fixture_only:true})+'\n');
 for(const signal of ['SIGINT','SIGTERM'])process.once(signal,()=>fixture.close().then(()=>process.exit(0)));
}
