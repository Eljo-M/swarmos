// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj and Frensis
'use strict';
(()=>{
 const clamp=t=>Math.min(1,Math.max(0,t));
 const ease=t=>1-(1-clamp(t))**3;
 const smooth=t=>clamp(t)**2*(3-2*clamp(t));

 // Each curve starts exactly at a measured fingertip. It curls tangentially
 // toward the knot. The thinner filaments wrap the same curve in projection.
 function thread(ctx,W,H,tip,drive,time,side,level){
  const R=Math.min(.16*W,.24*H), unit=Math.max(.48,Math.min(1.36,R/178));
  const x=tip[0]*W-W/2,y=tip[1]*H-H/2;
  const r0=Math.hypot(x,y),angle=Math.atan2(y,x);
  const sweep=2.21+.46*drive;
  const pulse=time<1?Math.sin(time*Math.PI)**.65:0;
  const front=smooth(time*.95);
  const samples=84,paths=Array.from({length:7},()=>new Path2D());
  let head;
  for(let i=0;i<=samples;i++){
   const t=i/samples,falloff=Math.sin(Math.PI*t)**.82;
   const arc=angle+sweep*(.052*t+.948*t**1.54);
   const r=r0+(R-r0)*(1-(1-t)**3.6)+R*.046*falloff*Math.sin(7*t+side*.8);
   const cos=Math.cos(arc),sin=Math.sin(arc);
   const offset=unit*falloff*(5+8*drive+3*pulse);
   const phase=t*8.8+side*.53-drive*.77+Math.sin(Math.PI*time)*1.96;
   for(let j=0;j<paths.length;j++){
    const theta=phase+j*1.232;
    const d=j===0?0:offset*(.42+j*.105)*Math.sin(theta+t*j*.64);
    const e=j===0?0:offset*.37*Math.cos(theta-.5*j);
    const px=cos*(r+d)-sin*e,py=sin*(r+d)+cos*e;
    if(i)paths[j].lineTo(px,py);else paths[j].moveTo(px,py);
    if(!j&&i===Math.round(front*samples))head=[px,py];
   }
  }
  const intensity=.25+.44*drive+.14*pulse;
  ctx.globalAlpha=level;
  function halo(x,y,size,amount){
   const g=ctx.createRadialGradient(x,y,0,x,y,size);
   g.addColorStop(0,'rgba(168,245,255,'+amount+')');
   g.addColorStop(.09,'rgba(30,185,255,'+amount*.87+')');
   g.addColorStop(.27,'rgba(30,110,255,'+amount*.55+')');
   g.addColorStop(.6,'rgba(19,74,255,'+amount*.14+')');
   g.addColorStop(1,'rgba(6,30,255,0)');
   ctx.fillStyle=g;ctx.fillRect(x-size,y-size,size*2,size*2);
  }
  const color=(rgb,amount)=>{
   const g=ctx.createConicGradient(angle-.035,0,0);
   for(const [p,a] of [[0,1],[.2,.9],[.55,.59],[.82,.2],[1,0]]){
    g.addColorStop((.035+p*sweep)/(2*Math.PI),'rgba('+rgb+','+amount*a+')');
   }
   return g;
  };
  function line(path,stroke,width){
   ctx.strokeStyle=stroke;ctx.lineWidth=width;ctx.stroke(path);
  }
  // A feathered bundle shares one outer bloom instead of blurring each
  // strand. All colors fade before the opposite gesture.
  for(const [size,opacity] of [[36,.03],[21,.054],[11,.09],[5,.16],[2.4,.38]]){
   line(paths[0],color('21,100,255',intensity*opacity),size*unit);
  }
  const fine=color('50,140,255',intensity*.92),ice=color('102,213,255',intensity*.94);
  for(let i=1;i<paths.length;i++)line(paths[i],i%3?fine:ice,(.59+.13*(i%2))*unit);
  line(paths[0],color('125,227,255',intensity),Math.max(.82,1.1*unit));
  if(pulse>0){
   const [a,b]=head;
   const g=ctx.createRadialGradient(a,b,0,a,b,R*.47);
   g.addColorStop(0,'rgba(189,246,255,'+pulse*.76+')');
   g.addColorStop(.53,'rgba(62,171,255,'+pulse*.52+')');
   g.addColorStop(1,'rgba(28,84,255,0)');
   for(const i of [0,2,4])line(paths[i],g,(i?.84:1.9)*unit);
   halo(a,b,43*unit,pulse*.58);
  }
  halo(x,y,(38+drive*22)*unit,.35+.38*drive);
  halo(x,y,(9+drive*3)*unit,.65);
 }

 window.SwarmLight=function(canvas){
  canvas.style.pointerEvents='none';
  const ctx=canvas.getContext('2d',{alpha:true});
  let tips=null,active=null,paused=false,progress=0,visible=true,disposed=false,raf=0,last=0;
  const left={drive:0,t:1},right={drive:0,t:1};
  const motion=matchMedia('(prefers-reduced-motion: reduce)');
  function schedule(){
   if(ctx&&tips&&progress&&visible&&!disposed&&!raf&&!document.hidden)raf=requestAnimationFrame(paint)
  }
  function reset(){
   left.drive=right.drive=0;left.t=right.t=1;last=0;active=null;
  }
  function paint(now){
   raf=0;
   if(!visible||disposed||!progress||!tips||document.hidden)return;
   const {width:W,height:H}=canvas.getBoundingClientRect();
   if(!W||!H)return;
   const dpr=Math.min(devicePixelRatio||1,2,Math.sqrt(4000000/(W*H)));
   const w=Math.round(W*dpr),h=Math.round(H*dpr);
   if(canvas.width!==w)canvas.width=w;
   if(canvas.height!==h)canvas.height=h;
   const dt=last?Math.max(0,Math.min(.066,(now-last)/1000)):1/60;last=now;
   const still=paused||motion.matches;
   ctx.setTransform(w/W,0,0,h/H,w/2,h/2);
   ctx.clearRect(-W/2,-H/2,W,H);
   ctx.globalCompositeOperation='lighter';
   let moving=false;
   for(const [state,key] of [[left,'left'],[right,'right']]){
    const aim=active===key&&!paused?1:0;
    state.t=still?1:Math.min(1,state.t+dt/.85);
    state.drive+=(aim-state.drive)*(1-Math.exp(-dt*(aim?14:9)));
    if(still||Math.abs(aim-state.drive)<.004)state.drive=aim;else moving=true;
    if(state.t<1)moving=true;
    thread(ctx,W,H,tips[key],state.drive,state.t,key==='right',ease(progress));
   }
   if(moving)schedule();
  }
  const resize=new ResizeObserver(schedule);resize.observe(canvas);
  const observer=new IntersectionObserver(([entry])=>{
   visible=entry.isIntersecting;if(visible)schedule();else reset()
  });
  observer.observe(canvas);
  motion.addEventListener('change',schedule);document.addEventListener('visibilitychange',schedule);
  return {
   setTips(next){
    if(!next||!['left','right'].every(key=>Array.isArray(next[key])&&next[key].length===2&&next[key].every(Number.isFinite)))return;
    if(tips&&['left','right'].every(key=>next[key].every((v,i)=>v===tips[key][i])))return;
    tips={left:next.left.slice(),right:next.right.slice()};
    // Catch the same hand frame rather than leaving a one-frame gap.
    if(ctx&&progress&&!disposed){cancelAnimationFrame(raf);paint(performance.now())}
   },
   hit(event){
    const key=event?.side==='left'||event?.side==='right'?event.side:null;
    if(paused||active===key)return;
    active=key;
    if(key)(key==='left'?left:right).t=0;
    schedule();
   },
   setProgress(t){
    const next=clamp(Number(t)||0);
    if(progress===next)return;
    progress=next;
    if(!next){reset();ctx?.resetTransform();ctx?.clearRect(0,0,canvas.width,canvas.height)}
    else schedule()
   },
   setPaused(b){if(paused!==!!b){paused=!!b;if(paused)reset();schedule()}},
   destroy(){
    disposed=true;cancelAnimationFrame(raf);
    resize.disconnect();observer.disconnect();
    motion.removeEventListener('change',schedule);document.removeEventListener('visibilitychange',schedule);
    ctx?.resetTransform();ctx?.clearRect(0,0,canvas.width,canvas.height)
   }
  };
 };
})();
