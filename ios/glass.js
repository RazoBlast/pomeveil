// Same four fragment shaders, palette and two-pass Gaussian as src/glass.
function makeGlass(canvas) {
 const g=canvas.getContext('webgl2',{antialias:false,alpha:false});
 if(!g) throw Error('No WebGL 2');
 const shader=(kind,src)=>{
  let s=g.createShader(kind);g.shaderSource(s,'#version 300 es\nprecision highp float;\nprecision highp int;\n'+src);g.compileShader(s);
  if(!g.getShaderParameter(s,g.COMPILE_STATUS))throw Error(g.getShaderInfoLog(s));
  return s;
 };
 const limit=Math.min(4096,g.getParameter(g.MAX_TEXTURE_SIZE),...g.getParameter(g.MAX_VIEWPORT_DIMS));
 const vertex=shader(g.VERTEX_SHADER,'void main(){gl_Position=vec4(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.,0.,1.);}');
 function program(src) {
  let p=g.createProgram();g.attachShader(p,vertex);g.attachShader(p,shader(g.FRAGMENT_SHADER,src));g.linkProgram(p);
  if(!g.getProgramParameter(p,g.LINK_STATUS))throw Error(g.getProgramInfoLog(p));
  return p;
 }
 const [scene,blur,copy,lens]=fragments.map(program);
 let current,stamp='',textures=[],buffers=[],photo,photoAspect=1;
 const color=n=>[n>>16,(n>>8)&255,n&255].map(c=>c/255);
 function texture(){
  let t=g.createTexture();g.bindTexture(g.TEXTURE_2D,t);
  for(let a of [g.TEXTURE_WRAP_S,g.TEXTURE_WRAP_T])g.texParameteri(g.TEXTURE_2D,a,g.CLAMP_TO_EDGE);
  g.texParameteri(g.TEXTURE_2D,g.TEXTURE_MIN_FILTER,g.LINEAR);
  return t;
 }
 function setPhoto(img) {
  if(photo)g.deleteTexture(photo);photo=texture();stamp='';
  if(img){g.texImage2D(g.TEXTURE_2D,0,g.RGBA,g.RGBA,g.UNSIGNED_BYTE,img);photoAspect=img.width/img.height;}
  else g.texImage2D(g.TEXTURE_2D,0,g.RGBA,1,1,0,g.RGBA,g.UNSIGNED_BYTE,new Uint8Array(4));
 }
 setPhoto();
 function target(i,w,h) {
  let t=textures[i]=texture();g.texImage2D(g.TEXTURE_2D,0,g.RGBA,w,h,0,g.RGBA,g.UNSIGNED_BYTE,null);
  let b=buffers[i]=g.createFramebuffer();g.bindFramebuffer(g.FRAMEBUFFER,b);
  g.framebufferTexture2D(g.FRAMEBUFFER,g.COLOR_ATTACHMENT0,g.TEXTURE_2D,t,0);
  if(g.checkFramebufferStatus(g.FRAMEBUFFER)!==g.FRAMEBUFFER_COMPLETE)throw Error('Framebuffer');
 }
 const use=p=>g.useProgram(current=p),loc=k=>g.getUniformLocation(current,k);
 function u(k,...v){g['uniform'+v.length+'f'](loc(k),...v)}
 function bind(k,t,n=0){g.activeTexture(g.TEXTURE0+n);g.bindTexture(g.TEXTURE_2D,t);g.uniform1i(loc(k),n)}
 function draw(){g.drawArrays(g.TRIANGLES,0,3)}
 function render(s,dark) {
  let scale=Math.min(2,devicePixelRatio,limit/Math.max(canvas.clientWidth,canvas.clientHeight)),w=Math.round(canvas.clientWidth*scale),h=Math.round(canvas.clientHeight*scale);
  if(!w||!h)return;
  let a=Math.ceil(w/4),b=Math.ceil(h/4);
  if(canvas.width!==w||canvas.height!==h||!buffers.length){
   canvas.width=w;canvas.height=h;
   for(let t of textures)g.deleteTexture(t);for(let f of buffers)g.deleteFramebuffer(f);
   target(0,w,h);target(1,a,b);target(2,a,b);stamp='';
  }
  let colors=palettes[s.accent][+dark].map(color);
  let next=[s.accent,dark,s.blur,s.backdrop].join('/');
  if(stamp!==next){
   g.disable(g.BLEND);g.bindFramebuffer(g.FRAMEBUFFER,buffers[0]);g.viewport(0,0,w,h);
   use(scene);u('size',w,h);u('dark',+dark);u('aspect',photoAspect);bind('picture',photo);
   g.uniform1i(loc('style'),['ribbons','fluted','calm','picture'].indexOf(s.backdrop));
   ['warm','sky','vivid','deep'].forEach((v,i)=>u(v,...colors[i]));draw();
   g.bindTexture(g.TEXTURE_2D,textures[0]);g.generateMipmap(g.TEXTURE_2D);
   g.texParameteri(g.TEXTURE_2D,g.TEXTURE_MIN_FILTER,g.LINEAR_MIPMAP_LINEAR);
   use(blur);g.viewport(0,0,a,b);u('size',a,b);u('sigma',Math.max(.05,s.blur*scale/4));
   for(let i=1;i<=2;i++){
    g.bindFramebuffer(g.FRAMEBUFFER,buffers[i]);bind('source',textures[i-1]);u('stride',i===1?1/a:0,i===2?1/b:0);u('level',i===1?2:0);draw();
   }
   stamp=next;
  }
  g.bindFramebuffer(g.FRAMEBUFFER,null);g.viewport(0,0,w,h);g.disable(g.BLEND);
  use(copy);u('size',w,h);bind('source',textures[0]);draw();
  use(lens);bind('sharp',textures[0]);bind('soft',textures[2],1);
  u('size',w/scale,h/scale);u('scale',scale);u('dark',+dark);u('lift',0);
  for(let k of ['saturation','refraction','specular'])u(k,s[k]/100);
  u('body',...color(dark?0x15171d:0xfbfcff).map((v,i)=>v+(colors[2][i]-v)*(dark?.19:.13)));
  g.enable(g.BLEND);g.blendFunc(g.ONE,g.ONE_MINUS_SRC_ALPHA);g.enable(g.SCISSOR_TEST);
  const base=canvas.getBoundingClientRect();
  for(let el of document.querySelectorAll('.glass')){
   let r=el.getBoundingClientRect(),x=r.left-base.left,y=r.top-base.top;
   if(!r.width||!r.height||y>base.height||y+r.height<0)continue;
   let hero=el.classList.contains('hero');
   u('shape',x+r.width/2,y+r.height/2,r.width/2,r.height/2);
   u('radius',Math.min(parseFloat(getComputedStyle(el).borderRadius),r.height/2));u('shade',(.13+.25*dark)*.8);
   u('tint',Math.min(1,s.tint/100*(hero?.42:1.12)));
   g.scissor(Math.floor((x-28)*scale),Math.floor(h-(y+r.height+30)*scale),Math.ceil((r.width+56)*scale),Math.ceil((r.height+60)*scale));draw();
  }
  g.disable(g.SCISSOR_TEST);
 }
 return {render,setPhoto};
}
