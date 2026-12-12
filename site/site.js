// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const find = s => document.querySelector(s);
const steps = [
  ['Scouts  /  Shared workspace', 'Both scouts finish', 'Each scout submits to a separate slot. The verifier receives the submissions together and checks the quoted bytes against the source records.'],
  ['Evidence  /  Claim graph', 'The release is contested', 'A correction conflicts with the approval. The verifier keeps the contradiction visible even though both collection tasks succeeded.'],
  ['Policy  /  Outbox', 'Record the dispute locally', 'The workflow commits an audit digest. The release stays contested and the external action is blocked. Restoring a workspace could never recall a message already delivered.']
];
function choose(group, selected) {
  group.querySelectorAll('button').forEach(b => b.setAttribute('aria-pressed', b === selected ? 'true' : 'false'));
}
const menu = find('#sections');
const compactNav = matchMedia('(max-width:930px)');
let lastHeaderControl;
document.addEventListener('focusin',e=>{lastHeaderControl=e.target.closest('header button, header a');});
compactNav.onchange=()=>{
  const target = document.activeElement===document.body ? lastHeaderControl : document.activeElement;
  setMenu(false);
  if (!target) return;
  if (compactNav.matches && target.matches('#navigation a,.repo')) menu.focus();
  if (!compactNav.matches && target===menu) find('#navigation a').focus();
};
document.querySelectorAll('a[href^="#"]').forEach(a=>{
  const section=document.getElementById(a.hash.slice(1));
  if (!section) return;
  section.tabIndex=-1;
  a.addEventListener('click',e=>{
    if (!e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey) section.focus({preventScroll:true});
  });
});
function setMenu(open) {
  menu.setAttribute('aria-expanded',String(open));
}
menu.onclick = () => setMenu(menu.getAttribute('aria-expanded')!=='true');
document.addEventListener('keydown',e=>{
  if (e.key==='Escape' && menu.getAttribute('aria-expanded')==='true') {
    setMenu(false);
    menu.focus();
  }
});
for (const event of ['click','focusin']) {
  document.addEventListener(event,e=>{
    if (e.target!==menu && (!e.target.closest('#navigation') || event==='click')) setMenu(false);
  });
}
const switcher = find('.flow .switch');
switcher.querySelectorAll('button').forEach((el, i) => {
  el.onclick = () => {
    choose(switcher, el);
    ['#trail','#decision','#explain'].forEach((id,k) => find(id).textContent = steps[i][k]);
  };
});
switcher.firstElementChild.click();
find('#mutations').textContent = results.mutations.toLocaleString('en-US');
find('#pool').textContent = (100*results.pool).toFixed(1)+'%';
const delays = find('.delays');
let metric = 0;
const controls = find('.metric');
controls.querySelectorAll('button').forEach((btn, i) => {
  btn.onclick = () => {
    metric = i;
    choose(controls,btn);
    delays.querySelector('[aria-pressed="true"]').click();
  };
});
for (const row of results.timings) {
  const button = document.createElement('button');
  button.textContent = row.delay+' ms';
  delays.append(button);
  const ratio = (row.baseline/row.asyncMs).toFixed(2)+'×';
  button.onclick = () => {
    choose(delays, button);
    const bars = find('#bars');
    bars.replaceChildren();
    const [heading,baseline,asyncValue] = [
      ['Elapsed time / both trials', row.baseline, row.asyncMs],
      ['Foreground wait / p95', row.baselineP95, row.asyncP95],
      ['Hits / '+row.demands+' calls', row.baselineHits, row.asyncHits]
    ][metric];
    find('#metricTitle').textContent = heading;
    for (const [name,time] of [['Demand only',baseline],['Async prefetch',asyncValue]]) {
      const group = document.createElement('div');
      const label = document.createElement('p');
      const ms = document.createElement('span');
      const bar = document.createElement('i');
      const precision = metric===1 ? 3 : 1;
      ms.textContent = metric===2 ? time.toString() :
        time.toLocaleString('en-US',{minimumFractionDigits:precision,maximumFractionDigits:precision})+' ms';
      label.append(name, ms);
      bar.style.width = 100*time/(metric===2 ? row.demands : Math.max(baseline,asyncValue))+'%';
      group.append(label, bar);
      bars.append(group);
    }
    find('#ratio').textContent = [
      ratio+' elapsed speedup with '+row.delay+' ms of simulated service per call.',
      'The p95 wait fell by '+(baseline-asyncValue).toFixed(3)+' ms. This excludes review time.',
      (asyncValue-baseline)+' more requests were served from cache. The total work stayed the same.'
    ][metric];
  };
  if (row.delay === 20) {
    button.click();
    find('#speed').textContent = ratio;
  }
}

// A parametric illustration, independent of the measured charts.
const canvas = find('canvas');
const ctx = canvas.getContext('2d');
const stage=find('.stageWrap'), cue=find('.scrollCue span');
const motion=find('#motion'),shape=find('#shape'),reset=find('#resetSpin');
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
let animate=!reduced.matches,visible=true,previous=0,frame=0,clock=0;
let yaw=0,tilt=0,held=null,manual=null,rate=0,form=1,progress=0,aim=null,cursor=[.5,.5],influence=0,velocity=0;
let loop=false,stageGlow=0,stageAim=0,stageSide=1,cinema=false;
const dark=matchMedia('(prefers-color-scheme:dark)'),coarse=matchMedia('(hover:none)');
const {sin,cos,hypot}=Math,tau=2*Math.PI;
const clamp=x=>Math.max(0,Math.min(1,x));
const ease=x=>clamp(x)**2*(3-2*clamp(x));
const mix=(x,y,t)=>x+(y-x)*t;
const paperInk=['#b4c9f8','#9ab6fa','#7f9df7','#6285f6','#466beb','#3358e6','#2148dc','#1a3ecf','#0e31ba','#0b279c','#071b76'];
const nightInk=['#29468d','#355bb3','#406bdd','#6387f7','#779bff','#82afff','#94c1ff','#a3cdff','#b6dcff','#d0eaff','#eaf5ff'];
// Seven corners, including a visible stem and two notches. The tip lies along
// the tangent, with a little roll through the sides of the tubular braid.
function glyph(path,x,y,size,angle){
 const u=cos(angle)*size,v=sin(angle)*size;
 path.moveTo(x+.59*u,y+.59*v);
 path.lineTo(x-.19*u-.36*v,y-.19*v+.36*u);
 path.lineTo(x-.057*u-.12*v,y-.057*v+.12*u);
 path.lineTo(x-.41*u-.12*v,y-.41*v+.12*u);
 path.lineTo(x-.41*u+.12*v,y-.41*v-.12*u);
 path.lineTo(x-.057*u+.12*v,y-.057*v-.12*u);
 path.lineTo(x-.19*u+.36*v,y-.19*v-.36*u);
 path.closePath();
}
function render(){
 const w=canvas.width,h=canvas.height;
 if(!w||!h)return;
 ctx.clearRect(0,0,w,h);
 const small=canvas.clientWidth<490;
 const count=small?100:170,lanes=small?12:21;
 const colors=cinema||dark.matches?nightInk:paperInk;
 const layers=colors.map(()=>new Path2D());
 const near=colors.map(()=>new Path2D());
 const scale=Math.min(w/7.9,h/7.35);
 const k=ease(form),out=ease((progress-.56)/.44);
 const rotation=mix(-.15,-.33,k)*(1-out)+.06*sin(clock*.45);
 const rc=cos(rotation),rs=sin(rotation);
 const cy=cos(yaw),sy=sin(yaw),ct=cos(tilt),st=sin(tilt);
 const sx=1.11*scale,syy=.95*scale;
 const mx=(cursor[0]-.5)*w/sx,my=(cursor[1]-.51)*h/syy;
 const mouseX=mx*rc+my*rs,mouseY=my*rc-mx*rs;
 let reach=1;
 for(let j=0;j<lanes;j++){
   const phase=tau*j/lanes;
   for(let i=0;i<count;i++){
     const t=tau*(i+j*.055)/count+clock*.091;
     // The two original paths use a phase offset to align their turns.
     const q=t+.55;
     const a=phase+3*t+clock*.18+1.65*k;
     const offset=.057*sin(phase+t*2)*sin(Math.PI*k);
     const b=clamp(k+offset);
     let x=mix(3.37*sin(t),sin(q)+2*sin(2*q),b);
     let y=mix(1.58*sin(2*t),cos(q)-2*cos(2*q),b);
     let z=mix(.82*cos(t),-sin(3*q),b);
     const ax=3.37*cos(t),ay=3.16*cos(2*t);
     const bx=cos(q)+4*cos(2*q),by=-sin(q)+4*sin(2*q);
     let dx=mix(ax,bx,b),dy=mix(ay,by,b);
     let dz=mix(-.82*sin(t),-3*cos(3*q),b);
     // Blend endpoint normals independently. The interpolated tangent can
     // vanish during a topology change and would abruptly flip a whole row.
     const lenA=hypot(ax,ay),lenB=hypot(bx,by);
     const p=mix(t,q,b);
     const band=.51+.20*cos(3*p-.8)+.05*sin(5*p+clock);
     const r=band*(1+.20*cos(3*a+4*p)+.10*cos(5*a+clock));
     const lateral=r*cos(a);
     x+=mix(ay/lenA,by/lenB,b)*lateral;
     y-=mix(ax/lenA,bx/lenB,b)*lateral;
     z+=r*sin(a);
     if(out){
       const az=2*t+.42*clock;
       const blend=clamp(out+.11*sin(phase)*sin(out*Math.PI));
       x=mix(x,3.44*sin(t)+.13*cos(a),blend);
       y=mix(y,1.15*sin(az)+.38*phase-.38*Math.PI+.19*cos(a),blend);
       z=mix(z,cos(t)+.32*sin(a),blend);
       dx=mix(dx,3.44*cos(t),blend);dy=mix(dy,2.3*cos(az),blend);dz=mix(dz,-sin(t),blend);
     }
     let px=cy*x+sy*z;
     const turned=cy*z-sy*x;
     const depth=turned*ct-y*st;
     let py=ct*y+st*turned+.46*depth;
     const u=px-mouseX,v=py-mouseY;
     const f=influence?influence*Math.exp(-1.18*(u*u+v*v)):0;
     px+=(.86*u-.22*v)*f;
     py+=(.86*v+.22*u)*f;
     const dx0=cy*dx+sy*dz,dz0=cy*dz-sy*dx,dy0=ct*dy+st*dz0+.46*(ct*dz0-st*dy);
     const angle=Math.atan2(dy0,dx0)+.165*sin(a+2*t)+.32*f;
     const spark=stageGlow*(.5+.5*cos(3*t+phase*.12-clock*4.4*stageSide));
     const light=clamp(.47+.26*depth+.14*cos(a+2*p)+.25*f+.35*spark);
     const size=(small?.146:.091)*(.56+.73*light)*(1+1.08*f+.18*spark);
     const xx=sx*(px*rc-py*rs),yy=syy*(px*rs+py*rc);
     reach=Math.max(reach,(Math.abs(xx)+size*sx*.65)/(.49*w),(Math.abs(yy)+size*sx*.65)/(.474*h));
     glyph((f>.18&&light>.53?near:layers)[Math.round(light*10)],xx,yy,size*scale,angle+rotation);
   }
 }
 ctx.save();
 ctx.translate(w*.5,h*.51);ctx.scale(1/reach,1/reach);
 for(let i=0;i<layers.length;i++){ctx.fillStyle=colors[i];ctx.fill(layers[i]);}
 // The local lens separates foreground stems from their neighbours.
 if(influence>.18){
   ctx.lineJoin='round';
   ctx.lineWidth=scale*(small?.033:.021)*influence;
   ctx.strokeStyle=cinema||dark.matches?'#081122':'#f8f9f6';
   for(let i=5;i<near.length;i++){
     ctx.stroke(near[i]);ctx.fillStyle=colors[i];ctx.fill(near[i]);
   }
 }
 ctx.restore();
}
function resize(){
 if(!canvas.clientWidth||!canvas.clientHeight)return;
 const ratio=Math.min(2.5,Math.max(devicePixelRatio,1.65),Math.sqrt(1800000/(canvas.clientWidth*canvas.clientHeight)));
 canvas.width=Math.round(canvas.clientWidth*ratio);
 canvas.height=Math.round(canvas.clientHeight*ratio);
 render();
}
function position(){
 const height=stage.offsetHeight;
 // The artwork moves with the page. Scrolling never pins the viewport.
 return reduced.matches||!height?0:clamp(-stage.getBoundingClientRect().top/(height*.77));
}
function label(){
 const nextLoop=(manual?manual.goal:form)<.5;
 if(loop!==nextLoop){
   loop=nextLoop;
   shape.textContent=loop?'Try knot':'Try loop';
   shape.setAttribute('aria-label',shape.textContent);
 }
 const message=!animate?'Paused · Drag to turn':'Scroll to explore';
 if(cue.textContent!==message)cue.textContent=message;
}
function advance(dt){
 stageGlow=mix(stageAim,stageGlow,Math.exp(-dt*9));
 const target=position();
 if(manual&&Math.abs(manual.at-target)>.02)manual=null;
 progress=mix(manual?0:Math.max(target,.50*stageGlow),progress,Math.exp(-dt*9.5));
 const wanted=manual?manual.goal:1-ease(progress/.53);
 // Independent, critically damped responses give the larger silhouette a
 // slower return than the local focus. Stable through scroll reversals.
 const r=7,d=form-wanted,slope=rate+r*d,falloff=Math.exp(-dt*r);
 form=wanted+(d+slope*dt)*falloff;
 rate=(rate-r*slope*dt)*falloff;
 const focus=aim?1:0,decay=Math.exp(-dt*18);
 const delta=influence-focus,push=velocity+18*delta;
 influence=focus+(delta+push*dt)*decay;
 velocity=(velocity-18*push*dt)*decay;
 if(aim)cursor=aim.map((p,i)=>mix(p,cursor[i],decay));
 else if(influence<.0001)influence=velocity=0;
 label();
}
function tick(now){
 const dt=previous?Math.min(.06,Math.max(0,(now-previous)/1000)):0;
 previous=now;
 if(!held)clock+=dt;
 advance(dt);
 render();frame=requestAnimationFrame(tick);
}
function update(){
 cancelAnimationFrame(frame);previous=0;
 if(!animate||!visible||document.hidden){aim=null;influence=velocity=0;stageGlow=stageAim=0;render()}
 find('.spinHint').textContent=coarse.matches?'Touch or drag':animate?'Hover or drag':'Hold or drag';
 label();
 window.onStageMotion?.(animate);
 motion.setAttribute('aria-label',animate?'Pause animation':'Play animation');
 motion.querySelector('path').setAttribute('d',animate?'M4 2h3v12H4zm5 0h3v12H9Z':'M3 1 14 8 3 15Z');
 if(animate&&visible&&!document.hidden)frame=requestAnimationFrame(tick);
}
function resetView(){
 yaw=tilt=clock=rate=0;aim=null;influence=velocity=0;
 if(manual){form=manual.goal;progress=0;}
 label();render();
}
function turn(dx,dy){
 yaw=(yaw+dx)%tau;tilt=Math.max(-1.2,Math.min(1.2,tilt+dy));render();
}
function bend(x,y){
 aim=[clamp(x),clamp(y)];
 if(influence<.01||!animate)cursor=aim.slice();
 if(!animate){influence=1;render();}
}
function point(e){
 const r=canvas.getBoundingClientRect();bend((e.clientX-r.left)/r.width,(e.clientY-r.top)/r.height);
}
function clear(){
 aim=null;
 if(!animate&&influence){influence=velocity=0;render();}
}
canvas.addEventListener('pointerdown',e=>{
 if(e.button!==0||held)return;
 held={x:e.clientX,y:e.clientY,id:e.pointerId};
 canvas.setPointerCapture(e.pointerId);point(e);
});
canvas.addEventListener('pointermove',e=>{
 if(!held&&e.pointerType==='mouse'&&animate)point(e);
 if(held?.id!==e.pointerId)return;
 point(e);turn((e.clientX-held.x)*.009,(e.clientY-held.y)*.009);
 held.x=e.clientX;held.y=e.clientY;
});
canvas.addEventListener('pointerleave',clear);
canvas.addEventListener('lostpointercapture',()=>{held=null;clear()});
canvas.addEventListener('blur',clear);
canvas.onkeydown=e=>{
 const moves={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]};
 if(e.altKey||e.ctrlKey||e.metaKey)return;
 if(e.key==='Home')resetView();
 else if(e.key==='Escape')clear();
 else if(Object.hasOwn(moves,e.key)){
  const [a,b]=moves[e.key];
  if(e.shiftKey){const [x,y]=aim||[.5,.5];bend(x+.08*a,y+.08*b)}
  else turn(.18*a,.18*b);
 }else return;
 e.preventDefault();
};
shape.onclick=()=>{
 manual={at:position(),goal:loop?1:0};
 if(!animate){form=manual.goal;progress=rate=0;}
 else advance(1/60);
 label();render();
};
reset.onclick=resetView;
let pausedByUser=false;
motion.onclick=()=>{animate=!animate;pausedByUser=!animate;update()};
reduced.onchange=()=>{
 animate=!reduced.matches&&!pausedByUser;
 form=manual?.goal??1;rate=progress=0;resetView();update();
};
dark.onchange=render;
coarse.onchange=update;
new ResizeObserver(resize).observe(canvas);
new IntersectionObserver(([e])=>{visible=e.isIntersecting;update()}).observe(canvas);
document.addEventListener('visibilitychange',update);
resize();update();

// Read-only extracts of the bundled Observatory capture, independent of the sample folder.
const captured = [
  [
    "Claim review",
    "CONTESTED",
    "release\ncounter:4cf5f099125980ee05ab25311210c6e02d07237e26fb1c82ea575a60c7236adb",
    "The release claim and a correction conflict. Both stay in the local record for review."
  ],
  [
    "Publish request",
    "Blocked",
    "Operation     publish\nPrincipal     auditor\nVisibility    internal\nReason        confidential",
    "The policy denied publication. Event 25 recorded a local audit entry with zero external actions."
  ],
  [
    "grid.go",
    "Build passed",
    "package grid\n\nconst Rows = 6\n\nconst Columns = 7\n\nconst Cells = Rows * Columns\n",
    "Two coders edited the grid. Compile-time checks passed."
  ],
  [
    "Workspace roots",
    "Restored",
    "Original   c7278a29ebba44076a76ffd2ba1238359502bbe9d44a6d9da5c0fcc60e90bcd2\nEdited     322e01276c9356ff1da44b05e4390a4b476df6b4f710cbc80b436382d1f6479c\nRestored   c7278a29ebba44076a76ffd2ba1238359502bbe9d44a6d9da5c0fcc60e90bcd2",
    "Restored grid.go byte for byte from the signed CoW root."
  ]
];
const gridDigest = 'dd8f5fe0356535151d78ef941fa869711675372903ccd2cf5e56553e07dfc637';
const runSteps = find('#runSteps');
const runOutput = find('.runOutput');
let selection=0;
runSteps.querySelectorAll('button').forEach((button,index)=>{
  button.onclick=async()=>{
    const revision=++selection;
    choose(runSteps,button);
    const [name,result,value,note]=captured[index];
    runOutput.classList.toggle('warning',index<2);
    find('#runFile').textContent=name;
    find('#runVerdict').textContent=result;
    find('#runBytes').textContent=value;
    find('#runNote').textContent=note;
    if (index!==2) return;
    try {
      const bytes = new TextEncoder().encode(value);
      const hash = new Uint8Array(await crypto.subtle.digest('SHA-256',bytes));
      if (revision!==selection) return;
      const hex = Array.from(hash,v=>v.toString(16).padStart(2,'0')).join('');
      if (hex!==gridDigest) throw Error();
      find('#runNote').textContent=note+' All '+bytes.length+' bytes match the recorded SHA-256.';
    } catch {
      if (revision!==selection) return;
      runOutput.classList.add('warning');
      find('#runVerdict').textContent='Unverified';
      find('#runNote').textContent='Could not confirm the file checksum. Inspect the original recording.';
    }
  };
});
runSteps.querySelector('[aria-pressed=true]').click();
