// Exact local ATS fixture policy. Never grants real-site navigation.
const ORIGIN='http://ats-fixture:8090';
function allowed(raw,method,type) {
  if(typeof raw!=='string'||raw.length>512)return false;
  let u;try{u=new URL(raw);}catch{return false;}
  if(u.origin!==ORIGIN||u.username||u.password||u.hash||u.search)return false;
  if(type==='document')return method==='GET'&&['/','/apply'].includes(u.pathname)||method==='POST'&&['/review','/submit'].includes(u.pathname);
  return false; // No scripts, frames, images, workers, sockets or other subresources.
}
async function restrict(context) {
  await context.route('**/*',route=>!route.request().frame().parentFrame()&&allowed(route.request().url(),route.request().method(),route.request().resourceType())?route.continue():route.abort('blockedbyclient'));
  await context.routeWebSocket('**/*',socket=>socket.close());
}
module.exports={ORIGIN,allowed,restrict};
