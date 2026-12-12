'use strict';
(()=>{
function geometry(){
 const raw=Uint8Array.from(atob(window.swarmHandMesh),c=>c.charCodeAt(0)).buffer,
 [count,total]=new Uint32Array(raw,0,2), T=new Uint16Array(raw,8+count*12,total), q=new Int16Array(raw,8,count*6);
 let V=new Float32Array(count*12);
 for(let i=0;i<count;i++)for(let k=0;k<6;k++)V[i*12+k]=q[i*6+k]/128;
 for(let s=0;s<2;s++){
  for(let i=0;i<T.length;i+=3){
   const a=T[i]*12,b=T[i+1]*12,c=T[i+2]*12;
   const ax=V[b]-V[a]+(V[b+3]-V[a+3])*s,ay=V[b+1]-V[a+1]+(V[b+4]-V[a+4])*s,az=V[b+2]-V[a+2]+(V[b+5]-V[a+5])*s;
   const bx=V[c]-V[a]+(V[c+3]-V[a+3])*s,by=V[c+1]-V[a+1]+(V[c+4]-V[a+4])*s,bz=V[c+2]-V[a+2]+(V[c+5]-V[a+5])*s;
   const x=ay*bz-az*by,y=az*bx-ax*bz,z=ax*by-ay*bx;
   for(let j=0;j<3;j++){
    let k=T[i+j]*12+6+s*3;V[k]+=x;V[k+1]+=y;V[k+2]+=z;
   }
  }
  for(let i=6+s*3;i<V.length;i+=12){const l=Math.hypot(V[i],V[i+1],V[i+2])||1;V[i]/=l;V[i+1]/=l;V[i+2]/=l}
 }
 return {V,T};
}
const vert=`#version 300 es
precision highp float;
in vec3 pos,delta,n0,n1;
uniform vec3 u,v,w;
uniform vec2 scale,origin; uniform float extension;
uniform float pose;
out vec3 normal,world;
void main(){
 vec3 a=pos+delta*pose, n=mix(n0,n1,pose);
 normal=vec3(dot(n,u),dot(n,v),dot(n,w));
 a.x-=extension*max(0.,(-a.x-140.)/60.); world=a;
 vec2 xy=vec2(dot(a,u),dot(a,v));
 gl_Position=vec4(xy*scale+origin,-dot(a,w)/530.,1.);
}`;
const frag=`#version 300 es
precision highp float;
in vec3 normal,world;
out vec4 color;
uniform float pose;
uniform vec3 cursor;
vec3 sky(vec3 r){
 // Soft perimeter fill, two wide silk lightboxes and a blue bounce card.
 float silk=r.y+.21*r.x-.11*r.z;
 float top=smoothstep(-.32,.93,silk);
 vec3 c=mix(vec3(.018,.034,.064),vec3(.49,.565,.655),top);
 c*=.33+.78*smoothstep(-.84,.26,r.z);
 c+=vec3(.87,.89,.93)*(1.-smoothstep(.025,.27,abs(silk-.52)))*smoothstep(-.83,.21,r.z);
 c+=vec3(.87,.90,.99)*(1.-smoothstep(.047,.14,abs(silk-.69)))*smoothstep(.05,.61,-r.z);
 c+=vec3(.60,.64,.72)*(1.-smoothstep(.011,.36,abs(silk+.51)))*smoothstep(-.37,.61,r.z);
 c+=vec3(.045,.25,.71)*(1.-smoothstep(.013,.15,abs(r.y-.28*r.z+.63)));
 c+=vec3(.68,.89,1.)*pow(max(0.,dot(r,normalize(vec3(1.,.15,-.4)))),7.);
 c+=vec3(1.)*pow(max(0.,dot(r,normalize(vec3(-.9,.3,.37)))),14.);
 return c + vec3(.30,.33,.41)*pow(max(0.,dot(r,normalize(vec3(-.29,-.11,.8)))),13.);
}
void main(){
 vec3 n=normalize(normal);if(n.z<0.)n=-n;
 vec3 r=reflect(vec3(0,0,-1),n);
 float rim=pow(1.-n.z,3.);
 vec3 c=sky(r)*(.83+.17*rim)+vec3(.033,.245,.82)*rim;
 c+=vec3(.046,.061,.079)+vec3(.073,.076,.081)*max(n.y,0.);
 float tip=smoothstep(171.,191.,world.x);
 c+=vec3(.07,.41,.84)*tip*(.58+pose);
 // Compress the brightest lacquer bands without clipping them flat.
 c=c/(1.+c*.37)*1.16;
 c+=vec3(.12,.42,.67)*tip*tip;
 if(cursor.z>0.){
  float d=length(gl_FragCoord.xy-cursor.xy)/cursor.z;
  c+=vec3(.02,.58,.96)*exp(-d*d/335.);
  c=mix(c,vec3(.01,.037,.086),1.-smoothstep(1.3,2.4,abs(d-5.)));
  c=mix(c,vec3(1.),1.-smoothstep(.4,1.15,abs(d-5.)));
  c=mix(c,vec3(.72,1.,1.),1.-smoothstep(1.,2.1,d));
 }
 color=vec4(c,1.);
}`;
// Orthographic projection keeps the GPU and the CPU on the same triangles.
// Hover never uses the rectangular bounds of a hand or a readPixels stall.
function inside({u,v,x,y,scale,pose,extension},mx,my,{V,T,xy}){
 const a=(mx-x)/scale,b=(y-my)/scale;
 if(Math.abs(a)>270+extension*1.3||Math.abs(b)>270+extension*1.3)return false;
 for(let i=0,j=0;i<V.length;i+=12){
  const x0=V[i]+pose*V[i+3],px=x0-extension*Math.max(0,(-x0-140)/60),py=V[i+1]+pose*V[i+4],pz=V[i+2]+pose*V[i+5];
  xy[j++]=px*u[0]+py*u[1]+pz*u[2];xy[j++]=px*v[0]+py*v[1]+pz*v[2];
 }
 for(let i=0;i<T.length;i+=3){
  const p=T[i]*2,q=T[i+1]*2,r=T[i+2]*2;
  const ax=xy[p]-a,ay=xy[p+1]-b,bx=xy[q]-a,by=xy[q+1]-b,cx=xy[r]-a,cy=xy[r+1]-b;
  if((ax>0&&bx>0&&cx>0)||(ax<0&&bx<0&&cx<0)||(ay>0&&by>0&&cy>0)||(ay<0&&by<0&&cy<0))continue;
  const A=ax*by-ay*bx,B=bx*cy-by*cx,C=cx*ay-cy*ax;
  if((A>=0&&B>=0&&C>=0)||(A<=0&&B<=0&&C<=0))return true;
 }
 return false;
}
function device(gl,{V,T}){
 const prog=gl.createProgram(),buffers=[];
 for(const [type,src] of [[gl.VERTEX_SHADER,vert],[gl.FRAGMENT_SHADER,frag]]){
  const sh=gl.createShader(type);gl.shaderSource(sh,src);gl.compileShader(sh);
  gl.attachShader(prog,sh);gl.deleteShader(sh);
 }
 gl.linkProgram(prog);
 if(!gl.getProgramParameter(prog,gl.LINK_STATUS)){gl.deleteProgram(prog);return null}
 gl.useProgram(prog);gl.enable(gl.DEPTH_TEST);
 const loc=Object.fromEntries(['u','v','w','pose','origin','scale','cursor','extension'].map(k=>[k,gl.getUniformLocation(prog,k)]));
 for(const [kind,data] of [[gl.ARRAY_BUFFER,V],[gl.ELEMENT_ARRAY_BUFFER,T]]){
  const buf=gl.createBuffer();buffers.push(buf);gl.bindBuffer(kind,buf);gl.bufferData(kind,data,gl.STATIC_DRAW)
 }
 for(const [i,name] of ['pos','delta','n0','n1'].entries()){
  const id=gl.getAttribLocation(prog,name);
  gl.enableVertexAttribArray(id);gl.vertexAttribPointer(id,3,gl.FLOAT,false,48,12*i)
 }
 return {
  draw(W,H,hands,cursor){
   gl.viewport(0,0,gl.drawingBufferWidth,gl.drawingBufferHeight);
   gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
   gl.uniform3fv(loc.cursor,cursor);
   for(const {u,v,w,pose,scale,x,y,extension} of hands){
    gl.uniform3fv(loc.u,u);gl.uniform3fv(loc.v,v);gl.uniform3fv(loc.w,w);
    gl.uniform2f(loc.scale,scale*2/W,scale*2/H);
    gl.uniform2f(loc.origin,2*x/W-1,1-2*y/H);
    gl.uniform1f(loc.pose,pose);gl.uniform1f(loc.extension,extension);
    gl.drawElements(gl.TRIANGLES,T.length,gl.UNSIGNED_SHORT,0);
   }
  },
  destroy(){for(const b of buffers)gl.deleteBuffer(b);gl.deleteProgram(prog)}
 };
}
const clamp=x=>Math.min(1,Math.max(0,x));
function camera(k,W,H,progress,pose,mesh){
 const side=k?-1:1,reach=1-progress;
 const roll=(k?2.79:-.39)+side*(pose*.066+reach*.26);
 const yaw=k?.165:-.047;
 const pan=Math.min(.91,Math.atan2(H*.695,W))+(k?.028:-.017)+reach*.19;
 const ca=Math.cos(pan)*side,sa=Math.sin(pan)*side,cr=Math.cos(roll),sr=Math.sin(roll);
 const cy=Math.cos(yaw),sy=Math.sin(yaw);
 const u=[ca*cy,-sa*cr+ca*sy*sr,sa*sr+ca*sy*cr];
 const v=[sa*cy,ca*cr+sa*sy*sr,-ca*sr+sa*sy*cr],w=[-sy,sr*cy,cr*cy];
 const radius=Math.min(W*.18,H*.27)+Math.min(W,H)*.037;
 const scale=Math.min(.00207*W,.00345*H);
 // Continue only the tapered forearm on panoramic windows.
 const extension=Math.max(0,.5*W/scale-419);
 // Place the actual apex of the index finger on the diagonal at rest.
 const {V,tip}=mesh,i=tip;
 const projection=(axis,p)=>scale*(axis[0]*(V[i]+V[i+3]*p)+axis[1]*(V[i+1]+V[i+4]*p)+axis[2]*(V[i+2]+V[i+5]*p));
 const r=radius+reach*Math.max(scale*248,Math.min(W,H)*.66);
 const x=W*.5-r*ca-projection(u,0),y=H*.5+r*sa+projection(v,0);
 const tipX=(x+projection(u,pose))/W,tipY=(y-projection(v,pose))/H;
 return {u,v,w,pose,scale,x,y,extension,tipX,tipY,side:k?'right':'left'};
}
window.SwarmHands=function(canvas,{surface=canvas,keys=true,onHit,onTips}={}){
 let mesh,gpu,gl,raf=0,last=0,progress=0,target=0,paused=false,destroyed=false,shown=true,lost=false;
 let pointer=null,hit=-1,keyboard=-1,hoverNode=null,preCursor='',lastEvent=null;
 const pose=[0,0],motion=matchMedia('(prefers-reduced-motion: reduce)');
 const enabled=()=>!destroyed&&!lost&&shown&&!document.hidden&&target>0;
 const schedule=()=>{if(!raf&&enabled())raf=requestAnimationFrame(frame)};
 function cursor(node){
  if(node===hoverNode)return;
  if(hoverNode&&hoverNode.style.cursor==='none')hoverNode.style.cursor=preCursor;
  hoverNode=node;
  if(node){preCursor=node.style.cursor;node.style.cursor='none'}
 }
 function clear(){
  cursor(null);pointer=null;hit=-1;keyboard=-1;
  if(lastEvent){lastEvent=null;onHit?.(null)}
 }
 function leave(){
  if(pointer||hit>=0||keyboard>=0||hoverNode){clear();schedule()}
 }
 function initialize(){
  gl=canvas.getContext('webgl2',{alpha:true,antialias:true,depth:true,powerPreference:'low-power'});
  if(!gl||!window.swarmHandMesh)return false;
  if(!mesh){
   mesh=geometry();mesh.xy=new Float32Array(mesh.V.length/6);mesh.tip=0;
   for(let i=0;i<mesh.V.length;i+=12)if(mesh.V[i]>mesh.V[mesh.tip])mesh.tip=i;
  }
  gpu=device(gl,mesh);return !!gpu;
 }
 function frame(now){
  raf=0;
  if(!enabled())return;
  if(!gpu&&!initialize()){clear();lost=true;return}
  const rect=canvas.getBoundingClientRect(),W=rect.width,H=rect.height;
  if(!W||!H){clear();return}
  const dpr=Math.min(devicePixelRatio||1,2,Math.sqrt(4000000/(W*H)));
  const width=Math.max(1,Math.round(W*dpr)),height=Math.max(1,Math.round(H*dpr));
  if(canvas.width!==width)canvas.width=width;
  if(canvas.height!==height)canvas.height=height;
  const still=paused||motion.matches;
  const dt=last?Math.min(.067,(now-last)*.001):1/60;last=now;
  progress=still?target:Math.min(target,progress+dt/.61);
  const ease=1-Math.pow(1-progress,3);
  let moving=progress!==target;
  const hands=pose.map((p,i)=>{
   const aim=!still&&(hit===i||keyboard===i)?1:0;
   p+=(aim-p)*(1-Math.exp(-dt*(aim?13:10)));
   if(still||Math.abs(p-aim)<.002)p=aim;else moving=true;
   pose[i]=p;return camera(i,W,H,ease,p,mesh);
  });
  let marker=[0,0,0],node=null;
  hit=-1;
  if(pointer&&progress>.6&&!paused){
   const x=pointer.x-rect.left,y=pointer.y-rect.top;
   node=document.elementFromPoint(pointer.x,pointer.y);
   if(x>=0&&x<W&&y>=0&&y<H&&allowed(node)){
    const j=hands.findIndex(h=>inside(h,x,y,mesh));
    if(j>=0){
     hit=j;marker=[x*width/W,(H-y)*height/H,dpr];
     if(lastEvent?.side!==hands[j].side&&!still)moving=true;
    }
   }
  }
  gpu.draw(W,H,hands,marker);
  cursor(hit>=0&&pointer?.mouse?node:null);
  if(progress>.6){
   const pair=hands.map(h=>[clamp(h.tipX),clamp(h.tipY)]);
   onTips?.({left:pair[0],right:pair[1]});
  }
  const active=hit>=0?hit:keyboard;
  if(active>=0){
   const {tipX,tipY,side}=hands[active];
   lastEvent={x:hit<0?tipX:(pointer.x-rect.left)/W,y:hit<0?tipY:(pointer.y-rect.top)/H,tipX,tipY,side};
   onHit?.(lastEvent);
  }else if(lastEvent){lastEvent=null;pointer=null;onHit?.(null);moving=true}
  if(moving)schedule();
 }
 function allowed(node){
  return node?.style&&surface.contains(node)&&!node.closest('button,a,input,select,textarea,summary,dialog,[role="button"],[role="link"],[contenteditable]');
 }
 function move(e){
  if(!enabled()||paused||!e.isPrimary||!allowed(e.target))return leave();
  keyboard=-1;
  pointer={x:e.clientX,y:e.clientY,mouse:e.pointerType==='mouse'};schedule();
 }
 function key(e){
  if(!enabled()||paused||!keys||e.target!==surface||e.ctrlKey||e.metaKey||e.altKey)return;
  if(e.key==='Escape')return leave();
  if(!['ArrowLeft','ArrowRight'].includes(e.key))return;
  e.preventDefault();pointer=null;keyboard=e.key==='ArrowLeft'?0:1;schedule()
 }
 const listeners=[];
 const listen=(node,event,fn,opts)=>{node.addEventListener(event,fn,opts);listeners.push(()=>node.removeEventListener(event,fn,opts))};
 listen(window,'pointermove',move,{passive:true});listen(window,'pointerdown',move,{passive:true});
 listen(window,'pointerup',e=>{if(e.pointerType!=='mouse')leave()});
 listen(window,'pointerout',e=>{if(!allowed(e.relatedTarget))leave()});
 listen(window,'pointercancel',leave);listen(window,'blur',leave);listen(surface,'pointerleave',leave);
 listen(window,'scroll',leave,{passive:true,capture:true});
 listen(surface,'keydown',key);listen(surface,'blur',leave);
 listen(motion,'change',schedule);
 listen(document,'visibilitychange',()=>{if(document.hidden)leave();else schedule()});
 listen(canvas,'webglcontextlost',e=>{e.preventDefault();lost=true;gpu=null;clear()});
 listen(canvas,'webglcontextrestored',()=>{lost=false;schedule()});
 const resize=new ResizeObserver(schedule);resize.observe(canvas);
 const visibility=new IntersectionObserver(([e])=>{shown=e.isIntersecting;if(shown)schedule();else clear()});visibility.observe(canvas);
 return {
  setProgress(t){
   const next=clamp(Number(t)||0);if(next===target)return;
   target=next;
   if(!target){
    clear();last=progress=0;pose.fill(0);
    if(gl&&!lost)gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
   }else schedule()
  },
  setPaused(value){if(paused===!!value)return;paused=!!value;if(paused)clear();schedule()},
  destroy(){destroyed=true;clear();cancelAnimationFrame(raf);for(const stop of listeners)stop();visibility.disconnect();resize.disconnect();gpu?.destroy();mesh=gpu=gl=null}
 };
};
})();
