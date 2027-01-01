// Run through cargo test phone_page_loopback -- --ignored. Fake Web Audio
// devices, actual Pomeveil page, worklet, HTTPS server and PCM pipe.
import assert from 'node:assert/strict';
import https from 'node:https';
import {X509Certificate} from 'node:crypto';
import vm from 'node:vm';
import {setTimeout as sleep} from 'node:timers/promises';
const url = new URL(process.env.TEST_URL);
assert.equal(url.hostname, '127.0.0.1');
const agent = new https.Agent({ca:new X509Certificate(Buffer.from(process.env.TEST_CERT,"hex")).toString(), keepAlive:true});
const fetch = (path, opts={}) => new Promise((resolve,reject) => {
  const req = https.request(new URL(path,url), {...opts,agent}, res => {
    let body = '';
    res.on('data', s => body += s);
    res.on('end', () => resolve({status:res.statusCode, ok:res.statusCode<300,
      json:()=>JSON.parse(body), text:body}));
  });
  req.on('error',reject);
  req.end(opts.body ? Buffer.from(opts.body) : undefined);
});
const page = (await fetch('/')).text;
const script = page.split('<script>')[1].split('</script>')[0];
const worklet = (await fetch('/capture.js')).text;
const audio = {sampleRate:48000, AudioWorkletProcessor:class {},
  registerProcessor:(id,cls)=>{assert.equal(id,'aria-input'); audio.Processor=cls;}};
vm.runInNewContext(worklet,audio);
for(const rate of [44100,48000]) {
  audio.sampleRate=rate;
  const processor=new audio.Processor();
  let count=0;
  processor.port={postMessage:({pcm})=>{assert.equal(pcm.byteLength,1280);count++;}};
  for(let i=0;i<rate;i+=128) processor.process([[new Float32Array(Math.min(128,rate-i))]]);
  assert.equal(count,25);
}
let stopped=0, opened=0, node;
const track = {stop(){stopped++;}};
const events={}, elements={};
const document = {
  getElementById(id){return elements[id] ??= {style:{}};},
  addEventListener(id,fn){events[id]=fn;}
};
const context = {
  window:{isSecureContext:true, AudioWorkletNode:true,addEventListener(){}},
  history:{replaceState(){}}, location:url, document, fetch, performance,
  setTimeout, clearTimeout, AbortController,
  navigator:{mediaDevices:{getUserMedia:async opts=>{
    assert.equal(opts.video,false);assert.equal(opts.audio.echoCancellation,true);
    opened++;
    return {getTracks:()=>[track],getAudioTracks:()=>[track]};
  }}},
  AudioContext:class {
    audioWorklet={addModule:async path=>assert.equal(path,'/capture.js')};
    async resume(){} async close(){}
    createMediaStreamSource(){return {connect:n=>n};}
  },
  AudioWorkletNode:class {
    constructor(){node=this;}
    port={};
    connect(){}
  }
};
vm.runInNewContext(script,context);
async function waitFor(fn){
  for(let n=0;n<150;n++){ if(fn())return; await sleep(20); }
  throw Error('Timed out at '+elements.state.textContent);
}
await waitFor(()=>elements.code?.textContent===process.env.TEST_CODE);
await waitFor(()=>elements.state.textContent==='Paired');
assert.equal(opened,0);
elements.toggle.onclick();
await waitFor(()=>elements.state.textContent==='Microphone on');
const processor = new audio.Processor();
processor.port={postMessage:data=>node.port.onmessage({data})};
for(let n=0;n<15;n++)processor.process([[new Float32Array(128).fill(0.5)]]);
await waitFor(()=>elements.network?.textContent?.includes('round trip'));
document.hidden=true;
events.visibilitychange();
assert.equal(stopped,1);
assert.equal(elements.state.textContent,'Microphone off');
await sleep(100);
agent.destroy();
