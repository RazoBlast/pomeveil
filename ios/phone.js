'use strict';
const $=id=>document.getElementById(id),doc=document,root=doc.documentElement;
const post=(action,value='')=>window.webkit?.messageHandlers?.pomeveil?.postMessage({action,value});
function el(tag,text='',cls=''){let n=doc.createElement(tag);n.className=cls;n.textContent=text;return n}
function button(label,click){const b=el('button',label);b.onclick=click;return b}
const icons={
 phone:'M8 2H16Q19 2 19 5V19Q19 22 16 22H8Q5 22 5 19V5Q5 2 8 2ZM10 5H14M10 19H14',
 laptop:'M4 17V6Q4 4 6 4H18Q20 4 20 6V17M2 18H22L20 20H4Z',
 scan:'M3 8V4H8M16 4H21V8M21 16V20H16M8 20H3V16M7 8H10V11H7ZM14 8H17V11H14ZM7 15H10V17H7ZM14 15H17V17',
 home:'M3 10L12 3L21 10V21H15V14H9V21H3Z',
 notes:'M5 3H19Q21 3 21 5V19Q21 21 19 21H5Q3 21 3 19V5Q3 3 5 3ZM3 9H21M7 13H17M7 17H13',
 transfer:'M3 7H21L16 2M21 17H3L8 22',
 aria:'M3 10V14M7 6V18M12 2V22M17 6V18M21 10V14',
 settings:'M3 6H8M12 6H21M3 12H15M19 12H21M3 18H5M9 18H21M8 4H12V8H8ZM15 10H19V14H15ZM5 16H9V20H5Z',
 clip:'M9 5H5V21H19V5H15M9 3H15V7H9ZM9 12H15M9 16H13',
 safari:'M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM16.5 7.5L13.6 13.6L7.5 16.5L10.4 10.4Z',
 files:'M2 7V5Q2 3 4 3H10L13 6H20Q22 6 22 8V18Q22 20 20 20H4Q2 20 2 18ZM2 10H22'
};
function icon(key){
 const n=doc.createElementNS('http://www.w3.org/2000/svg','svg'),path=doc.createElementNS(n.namespaceURI,'path');
 n.setAttribute('viewBox','0 0 24 24');path.setAttribute('d',icons[key]);n.append(path);return n;
}
const defaults={theme:'dark',accent:'razoblast',blur:26,saturation:180,refraction:60,specular:80,tint:56,reduce:false,backdrop:'ribbons',percentage:true,splash:true,motion:false};
const s={...defaults},presets={Clear:[9,150,100,100,30],Regular:[26,180,60,80,56],Frosted:[48,200,35,60,72]};
let starting=false,voice=false,deadline=0;
let current='home',mode=0,data=null,recording=false,phoneLevel=-1,art='',driver,frame,feedback,prev='',localReady=false;
const connected=()=>!!data, paired=connected;
const swatches={
 blue:['#0a66f0','#1c6cf0','#58aeff','#0a62ee',0],graphite:['#2b2e36','#f1f3f7','#a0a6b2','#565c69',0],
 purple:['#7a35d8','#8246e6','#b678fa','#8040cc',39],pink:['#cf1f6b','#d42a74','#ff81b6','#de276d',96],
 orange:['#bd4a06','#bf4f0b','#ffb64d','#fa6819',151],razoblast:['#90269f','#a137ae','#ec8af6','#70228a',67]
};
function notify(message){$('toast').textContent=message;clearTimeout(feedback);feedback=setTimeout(()=>$('toast').textContent='',3200)}
function paint(){
 if(frame)return;
 frame=requestAnimationFrame(()=>{
  frame=0;
  $('glass').hidden=s.reduce||!driver;
  try{if(!$('glass').hidden)driver.render(s,s.theme==='dark')}
  catch(err){console.error(err);driver=null}
  $('glass').hidden=s.reduce||!driver;
  doc.body.classList.toggle('gpu',!$('glass').hidden);
  $('fallback').hidden=!!driver;
 });
}
function apply(save=true){
 let dark=s.theme==='dark',c=swatches[s.accent];
 root.classList.toggle('light',!dark);
 for(let [k,v] of Object.entries({accent:c[+dark],top:c[2],bottom:c[3],focus:dark?c[2]:c[3],contrast:dark&&s.accent==='graphite'?'black':'white',hue:c[4]+'deg',chroma:s.accent==='graphite'?0:1}))root.style.setProperty('--'+k,v);
 doc.body.classList.toggle('flat',s.reduce);doc.body.classList.toggle('still',s.motion);
 $('accentName').textContent=s.accent==='razoblast'?'RazoBlast':s.accent[0].toUpperCase()+s.accent.slice(1);
 doc.querySelectorAll('#accents button').forEach(n=>n.classList.toggle('selected',n.title===s.accent));
 for(let [id,value] of [['theme',s.theme],['backdrops',s.backdrop],['styles',Object.keys(presets).find(k=>presets[k].every((v,i)=>s[sliders[i][0]]===v))]]){
  for(let b of $(id).children)b.classList.toggle('active',b.textContent.toLowerCase()===value?.toLowerCase());
 }
 for(let [key,,unit] of sliders){$(key).value=s[key];$(key+'Val').textContent=s[key]+unit}
 for(let key of checks)$(key+'Toggle').checked=s[key];
 post('style',Number(dark)+String(Number(s.reduce))+c[2].slice(1)+Number(s.motion));
 if(save||localReady)post('appearance',JSON.stringify([Object.keys(swatches).indexOf(s.accent),$('accentName').textContent,+dark,Object.keys(presets).findIndex(k=>presets[k].every((n,i)=>s[sliders[i][0]]===n)),['ribbons','fluted','calm','picture'].indexOf(s.backdrop),...checks.map(k=>s[k]),...sliders.map(([k])=>s[k])]));
 if(save)post('settings',JSON.stringify(s));
 paint();
}
const sliders=[['blur',60,' px'],['saturation',300,'%'],['refraction',100,'%'],['specular',100,'%'],['tint',100,'%']];
const checks=['percentage','splash','motion','reduce'];
function choices(id,labels,f){labels.forEach((label,i)=>$(id).append(button(label,()=>f(label,i))))}
function setup(){
 for(let name of Object.keys(swatches)){
  let b=button('',()=>{s.accent=name;apply()});b.title=name;b.setAttribute('aria-label',name);
  b.style.background='linear-gradient(145deg,'+swatches[name].slice(2,4).join(',')+')';$('accents').append(b);
 }
 choices('theme',['Light','Dark'],v=>{s.theme=v.toLowerCase();apply()});
 choices('styles',Object.keys(presets),v=>{sliders.forEach(([key],i)=>s[key]=presets[v][i]);apply()});
 choices('backdrops',['Ribbons','Fluted','Calm','Picture'],v=>{
  if(v==='Picture')$('picture').click();else{s.backdrop=v.toLowerCase();apply()}
 });
 $('picture').onchange=async()=>{
  let file=$('picture').files[0];if(!file)return;
  const url=URL.createObjectURL(file);
  try{
   const img=new Image();img.src=url;await img.decode();const ratio=Math.min(1,1600/Math.max(img.width,img.height));
   let canvas=el('canvas');canvas.width=img.width*ratio;canvas.height=img.height*ratio;
   canvas.getContext('2d').drawImage(img,0,0,canvas.width,canvas.height);
   art=canvas.toDataURL('image/jpeg',.77);driver?.setPhoto(canvas);s.backdrop='picture';post('picture',art);apply();
  }catch{notify('Could not load the picture.')}finally{URL.revokeObjectURL(url);$('picture').value=''}
 };
 for(let [key,max] of sliders){
  let row=el('label','','slider'),v=el('input'),o=el('output');o.id=key+'Val';
  v.id=key;v.type='range';v.min=0;v.max=max;v.oninput=()=>{s[key]=+v.value;apply(false)};v.onchange=()=>apply();
  row.append(key[0].toUpperCase()+key.slice(1),v,o);$('sliders').append(row)
 }
 checks.forEach((key,i)=>{
  const label=el('label','','row'),c=el('input');c.type='checkbox';c.id=key+'Toggle';
  c.onchange=()=>{s[key]=c.checked;apply();devices();};
  label.append(el('span',['Battery percentage','Show splash screen','Reduce motion','Reduce transparency'][i]),c);
  $(i<3?'toggles':i===3?'reduce':'privacy').append(label)
 });
 function match(save){
  const a=desktop;
  if(Object.hasOwn(swatches,a.accent))s.accent=a.accent;
  if(['dark','light'].includes(a.theme))s.theme=a.theme;
  for(let [key,max] of sliders)if(Number.isFinite(+a[key]))s[key]=Math.min(max,Math.max(0,Math.round(+a[key]*(key==='blur'?1:100))));
  s.reduce=a.reduce==='on';s.motion=a.motion==='reduced';s.splash=a.splash!=='off';s.percentage=a.percentage!=='off';
  s.backdrop=['calm','fluted','ribbons'].includes(a.backdrop)?a.backdrop:'ribbons';
  apply(save);if(save)notify('Desktop look restored.');
 }
 $('match').onclick=()=>match(true);match(false);
}
function show(page,tab=mode){
 $('pageTitle').textContent={home:'Pomeveil',notes:'Notes',transfer:'Share',aria:'Aria',settings:'Settings'}[page];
 current=page;mode=tab;doc.body.classList.toggle('tuning',page==='settings');
 post('tab',String(['home','notes','transfer','aria','settings'].indexOf(page)));
 for(let a of doc.querySelectorAll('article'))a.hidden=a.id!==page;
 for(let b of doc.querySelectorAll('nav button'))b.classList.toggle('active',b.dataset.page===page);
 ['clipBox','linkBox','fileBox'].forEach((id,i)=>{$(id).hidden=mode!==i;$('transferMode').children[i].classList.toggle('active',i===mode)});
 window.scrollTo(0,0);prev='';inbox();paint();
}
for(let [page,caption] of Object.entries({home:'Home',notes:'Notes',transfer:'Share',aria:'Aria',settings:'Settings'})){
 let b=button(caption,()=>show(page));b.dataset.page=page;b.prepend(icon(page));doc.querySelector('nav').append(b)
}
choices('transferMode',['Clipboard','Safari','Files'],(_,i)=>show('transfer',i));
for(let [i,k] of ['notes','clip','safari','files'].entries()){
 let b=button('',()=>show(i?'transfer':'notes',Math.max(0,i-1)));
 let badge=el('span');badge.append(icon(k));b.append(badge,el('b',['Notes','Clipboard','Safari','Files'][i]),el('small',['Open draft','Copy & paste','Send tabs','Send a file'][i]));$('tiles').append(b);
}
$('wave').append(icon('aria'));
function devices(){
 const rows=[['This iPhone',phoneLevel],['Crescent',null]];
 $('devices').replaceChildren();
 for(let [name,n] of rows){
  let row=el('div','','item row');
  let badge=el('span');badge.append(icon(n===null?'laptop':'phone'));
  row.append(badge,el('b',name),el('small',s.percentage&&Number.isInteger(n)&&n>=0?n+'%':name==='Crescent'?(connected()?'Connected':'Offline'):'Local'));
  $('devices').append(row)
 }
}
function inbox(){
 let payload=[data?.text||'',data?.tabs||[],data?.files||[]][mode];
 let next=JSON.stringify([mode,payload,data?.text]);
 if(next===prev)return;
 prev=next;
 $('remoteNote').textContent=data?.text||'No shared text yet.';
 $('append').disabled=!data?.text;
 let list=$('inbox');list.replaceChildren();
 if(!payload.length)list.append(el('p','Items sent from Pomeveil will appear here.'));
 else if(!mode)list.append(el('div',payload,'received'),button('Copy text',()=>post('copy',payload)));
 else for(let item of payload.slice().reverse()){
  let row=el('div','','item'),actions=el('div','','actions');
  if(mode===1){
   row.append(el('p',item));actions.append(button('Open',()=>post('open',item)),button('Copy',()=>post('copy',item)));
  }else{
   row.append(el('b',item.name),el('p',item.size.toLocaleString()+' bytes'));actions.append(button('Save to Files',()=>post('download',item.id)));
  }
  row.append(actions);list.append(row)
 }
 paint();
}
function update(){
 $('connected').textContent=starting?'Starting…':recording?'Mic on':paired()?'Crescent':'Connect';
 $('connection').classList.toggle('online',connected());
 $('welcome').textContent=connected()?'Crescent':'Pair your computer';
 $('intro').textContent=paired()?'Share notes, links and files over Wi-Fi.':'Use the same Wi‑Fi network.';
 $('start').replaceChildren(icon(paired()?'transfer':'scan'),paired()?'Share now':'Scan code');
 $('pairHelp').hidden=connected();$('session').hidden=!connected();
 $('duration').textContent=deadline?'About '+Math.max(0,Math.ceil((deadline-Date.now()/1000)/60))+' minutes left. Save incoming files before disconnecting.':'Connected through Start Sharing.';
 $('micTitle').textContent=starting?'Starting microphone…':recording?'Listening on iPhone':'Microphone off';
 $('record').textContent=recording?'Stop microphone':voice?'Start microphone':'Pair microphone';$('endAudio').hidden=!voice;
 $('micDetail').textContent=starting?'Waiting for the first audio frame.':recording?'Sending audio to your computer. Switch away to stop.':voice?'Start when ready. Audio stays on your Wi-Fi.':'Use Settings → Aria → Microphone → Pair iPhone on your computer. Scan that separate QR here.';
 if(!recording)$('level').style.width='0';
 devices();inbox();paint();
}
$('start').onclick=()=>paired()?show('transfer'):post('pair');
$('connection').onclick=()=>recording?show('aria'):connected()?show('home'):post('pair');
$('end').onclick=()=>post('disconnect');
$('record').onclick=()=>voice?post('mic'):post('pairAudio');
$('endAudio').onclick=()=>post('endAudio');
$('note').oninput=()=>{$('saved').textContent='Unsaved';post('draft',$('note').value)};
$('save').onclick=()=>post('save',$('note').value);
$('append').onclick=()=>{if(data?.text){$('note').value+=($('note').value?'\n\n':'')+data.text;$('note').oninput();notify('Appended to your draft.')}};
for(let b of doc.querySelectorAll('[data-copy]'))b.onclick=()=>{
 const k=b.dataset.copy;const value=k==='remoteNote'?data?.text:$(k).value;if(value)post('copy',value)
};
for(let b of doc.querySelectorAll('[data-paste]'))b.onclick=()=>post('paste',b.dataset.paste);
function send(action,value){
 if(!paired())return notify('Use Connect → Start Sharing first.');
 if(!value.trim())return notify('Enter text first.');
 if(new TextEncoder().encode(value).length>65536)return notify('Use 64 KiB or less.');
 post(action,value)
}
$('shareClip').onclick=()=>send('clip',$('clip').value);
$('exportNote').onclick=()=>{if($('note').value)post('export',$('note').value);else notify('Write a note first.')};
$('shareNote').onclick=()=>send('note',$('note').value);
$('shareLinks').onclick=()=>{
 let links=$('links').value.split(/\s+/).filter(s=>/^https?:\/\//i.test(s));
 if(!links.length||links.length>40)return notify('Paste 1–40 HTTP or HTTPS links.');
 send('tabs',JSON.stringify(links))
};
$('upload').onclick=()=>paired()?post('upload'):notify('Connect to your computer first.');
doc.querySelector('.refresh').onclick=()=>paired()?post('refresh'):notify('Pair Pomeveil first.');
function receive([type,v]){
 if(type==='photo'){
   const img=new Image();img.onload=()=>{
     const ratio=Math.min(1,1400/Math.max(img.width,img.height)),c=el('canvas');c.width=img.width*ratio;c.height=img.height*ratio;
     c.getContext('2d').drawImage(img,0,0,c.width,c.height);art=c.toDataURL('image/jpeg',.75);
     driver?.setPhoto(c);s.backdrop='picture';post('picture',art);apply()
   };img.src='data:image/jpeg;base64,'+v;
 }
 if(type==='swatch')$('accents').children[+v].click();
 if(type==='segment')$(['theme','styles','backdrops'][+v[0]]).children[+v[1]].click();
 if(type==='toggle'){s[checks[+v[0]]]=v[1]==='1';apply();devices()}
 if(type==='slide'){s[sliders[+v[0]][0]]=+v.slice(1);apply(false)}
 if(type==='commit')apply();
 if(type==='restore')$('match').click();
 if(type==='voice'){voice=v==='on';if(!voice){starting=false;recording=false;}update()}
 if(type==='navigate')show(['home','notes','transfer','aria','settings'][+v]);
 if(type==='deadline'){deadline=Number(v);update()}
 if(type==='state'){data=v;update()}
 if(type==='offline'){data=null;deadline=0;update()}
 if(type==='toast')notify(v);
 if(type==='battery'){phoneLevel=Number(v);devices()}
 if(type==='saved')$('saved').textContent='Saved locally';
 if(type==='mic'){starting=v==='starting';recording=starting||v==='on';update()}
 if(type==='level')$('level').style.width=Math.min(100,Number(v)/80)+'%';
 if(type==='pasteClip')$('clip').value=v;
 if(type==='pasteLinks')$('links').value=v;
 if(type==='local'&&!localReady){
  localReady=true;doc.body.classList.add('native');
  try{Object.assign(s,JSON.parse(v[0]||'{}'))}catch{}
  $('note').value=v[1];$('saved').textContent=v[1]?'On device':'';
  if(v[2]){let img=new Image();img.onload=()=>{driver?.setPhoto(img);paint()};img.src=v[2]}
  apply(false);
  if(s.splash){$('splash').hidden=false;setTimeout(()=>$('splash').hidden=true,900)}
  update()
 }
}
try{driver=makeGlass($('glass'))}catch(e){console.error(e)}
setup();apply(false);update();show('home');
window.addEventListener('resize',paint);
// Geometry changes require new lenses. Scrolling never does.
const geometry=new ResizeObserver(paint);
for(const node of doc.querySelectorAll('body, main, header, .glass, .group'))geometry.observe(node);
$('glass').addEventListener('webglcontextlost',e=>{e.preventDefault();driver=null;paint()});
$('glass').addEventListener('webglcontextrestored',()=>{driver=makeGlass($('glass'));paint()});
setInterval(()=>{if((connected()||voice)&&!document.hidden)post('refresh')},3000);
doc.addEventListener('visibilitychange',()=>{if(!document.hidden)post('refresh')});
post('boot');
