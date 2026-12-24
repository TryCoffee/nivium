// Opens a WebSocket: from a page, and as a worker of any kind. The server's log says whether it got there.
const open=(host,who)=>new Promise(f=>{let w;try{w=new WebSocket(`ws://${host}:${location.port}/ws?${who}`)}catch(e){return f('refused')}w.onopen=()=>f('open');w.onerror=()=>f('blocked')});
if(!self.document){
  const go=(who,say)=>open('in.frames.localhost',who).then(say);
  if(self.SharedWorkerGlobalScope)onconnect=e=>go('shared-worker',r=>e.ports[0].postMessage(r));
  else if(self.ServiceWorkerGlobalScope)onmessage=e=>e.waitUntil(go('service-worker',r=>e.ports[0].postMessage(r)));
  else go('worker',r=>postMessage(r));
}
