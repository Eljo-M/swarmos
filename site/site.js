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
const motion = find('#motion');
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
let animate = !reduced.matches, visible = true, frame, previous = 0, clock = 0;
const tau = 2*Math.PI;
const {sin,cos} = Math;
// Local cursor coordinates relative to the tip. Paint in depth order so
// the nearest loop occludes the return path at the intersection.
const pointerBody=new Path2D('M0 0L.33 1.02L.45 .72L.67 1.03L.83 .91L.59 .61L.94 .56Z');
const pointerFace=new Path2D('M0 0L.49 .64L.33 1.02Z');
// The field follows a damped spring. Drag still controls the rigid rotation.
let aim = null, influence = 0, velocity = 0;
function point(e) {
  if (!animate || reduced.matches) return;
  const box = canvas.getBoundingClientRect();
  aim = [(e.clientX-box.left)/box.width, (e.clientY-box.top)/box.height];
}
let cursor = [.5,.5];
function settle(seconds) {
  const target = aim ? 1 : 0;
  const rate = 18;
  const decay = Math.exp(-rate*seconds);
  const delta = influence-target;
  const slope = velocity + rate*delta;
  influence = target + (delta + slope*seconds)*decay;
  velocity = (velocity-rate*slope*seconds)*decay;
  if (aim) cursor = cursor.map((x,i)=>aim[i]+(x-aim[i])*decay);
  if (!aim && influence<.0001) influence=velocity=0;
}
function clearPointer() {aim=null;influence=velocity=0;}
let yaw = 0, tilt = 0, held = null, loop = false;
const shape = find('#shape');
shape.onclick = () => {
  loop = !loop;
  // The two forms share the same shell once folded. Reveal the chosen
  // form immediately, including when the viewer has paused mid-transition.
  if (progress>.01) {
    stage.scrollIntoView({block:'start',behavior:'instant'});
    resetScene();
  }
  shape.textContent = loop?'Try knot':'Try loop';
  shape.setAttribute('aria-label',shape.textContent);
  find('#resetSpin').click();
};
function rotateField(dx,dy) {
  yaw = (yaw+dx)%tau;
  tilt = Math.max(-1.2,Math.min(1.2,tilt+dy));
  render();
}
canvas.addEventListener('pointerdown', e=>{
  if (e.button!==0||held) return;
  point(e);
  canvas.setPointerCapture(e.pointerId);
  held = {x:e.clientX,y:e.clientY,id:e.pointerId};
});
canvas.addEventListener('pointermove',e=>{
  if (!held && e.pointerType==='mouse') point(e);
  if (!held||held.id!==e.pointerId) return;
  point(e);
  rotateField((e.clientX-held.x)*.009,(e.clientY-held.y)*.009);
  held.x=e.clientX;held.y=e.clientY;
});
canvas.addEventListener('pointerleave',()=>{aim=null;});
canvas.addEventListener('lostpointercapture',()=>{held=null;aim=null;});
find('#resetSpin').onclick=()=>{clearPointer();yaw=tilt=clock=0;resize();};
canvas.onkeydown=e=>{
  const moves={ArrowLeft:[-.18,0],ArrowRight:[.18,0],ArrowUp:[0,-.18],ArrowDown:[0,.18]};
  if (e.key==='Home'){e.preventDefault();find('#resetSpin').click();}
  if (!Object.hasOwn(moves,e.key)) return;
  e.preventDefault();
  rotateField(...moves[e.key]);
};
// Sample the scroll position without intercepting wheel, touch or key events.
// Each band has its own critically damped response and keeps its momentum
// through reversals. The exact solution stays stable on slow frames.
const stage=find('.stageWrap'), cue=find('.scrollCue span');
const springs=Array.from({length:12},()=>({x:0,v:0}));
const clamp=x=>Math.min(1,Math.max(0,x));
const ease=x=>clamp(x)**2*(3-2*clamp(x));
let progress=0;
function advance(seconds){
  const runway=stage.offsetHeight-find('.hero').offsetHeight;
  const target=reduced.matches || !runway ? 0 : clamp((64-stage.getBoundingClientRect().top)/(runway+64));
  for(const [i,s] of springs.entries()){
    const rate=10+i, d=s.x-target, slope=s.v+rate*d, decay=Math.exp(-rate*seconds);
    s.x=target+(d+slope*seconds)*decay;
    s.v=(s.v-rate*slope*seconds)*decay;
  }
  progress=springs[5].x;
  const label=progress<.22?'Scroll to explore':progress<.64?'Scroll to unfold':'Inspect the recorded result';
  if(cue.textContent!==label)cue.textContent=label;
}
function resetScene(){
  progress=0;
  for (const s of springs) {s.x=0;s.v=0;}
}
function render() {
  const w=canvas.width, h=canvas.height;
  ctx.clearRect(0,0,w,h);
  if (!w || !h) return;
  const small=canvas.clientWidth<610, mid=canvas.clientWidth<935;
  const scale=Math.min(w*(small ? .94:mid ? .86:.74)/7.4,h/5.35);
  const lanes=small?3:5, count=small?30:43, total=lanes*count;
  const orb=ease((progress-.045)/.36)*(1-ease((progress-.6)/.34));
  const azimuth=yaw+.245*sin(clock*.55),pitch=tilt+.15*sin(clock*.77);
  const cy=cos(azimuth), sy=sin(azimuth), ct=cos(pitch), st=sin(pitch);
  const roll=(loop?-.15:-.33)+.035*sin(clock*.63)-.23*orb;
  const cr=cos(roll),sr=sin(roll);
  const items=[], lights=[];
  // Fit the fully projected geometry, including the back of the extruded
  // cursors. A single ratio keeps the knot rigid as the camera turns.
  let left=Infinity,top=Infinity,right=-Infinity,bottom=-Infinity;
  function include(p,r){
    left=Math.min(left,p.x-r);right=Math.max(right,p.x+r);
    top=Math.min(top,p.y-r);bottom=Math.max(bottom,p.y+r);
  }
  const project=(x,y,z)=>{
    const a=cy*x+sy*z,b=cy*z-sy*x,depth=b*ct-y*st,c=y*ct+st*b;
    const k=scale*15/(15-depth);
    return {x:w*.5+k*(a*cr-c*sr),y:h*.5+k*(a*sr+c*cr),depth};
  };
  // The luminous surface and cursor tracks share the same moving frame.
  // Offset rings along its normal, with a three-lobed twist around the tube.
  function section(t){
    const x=loop?3.37*sin(t):sin(t)+2*sin(2*t);
    const y=loop?1.58*sin(2*t):cos(t)-2*cos(2*t);
    const dx=loop?3.37*cos(t):cos(t)+4*cos(2*t);
    const dy=loop?3.16*cos(2*t):-sin(t)+4*sin(2*t);
    const length=Math.hypot(dx,dy);
    const band=.51+.20*cos(3*t-.8)+.05*sin(5*t+clock);
    return {x:1.11*x,y:.95*y,z:loop ? .82*cos(t) : -sin(3*t),dx,dy,nx:dy/length,ny:-dx/length,band};
  }
  const dissolve=ease((progress-.02)/.39);
  const rings=small?128:208, across=small?18:28;
  if(dissolve<1)for(let i=0;i<rings;i++){
    const t=tau*i/rings+clock*.042;
    const f=section(t);
    for(let j=0;j<across;j++){
      const a=tau*j/across+3*t+clock*.18;
      const r=f.band*(1+.20*cos(3*a+4*t)+.10*cos(5*a+clock));
      const lateral=r*cos(a);
      const z=f.z+r*sin(a);
      const x=f.x+f.nx*lateral, y=f.y+f.ny*lateral+.39*z;
      // Draw the surface inward as it fades so its vanishing outline
      // cannot change the camera framing at the end of the transition.
      const shrink=1-.82*dissolve;
      const p=project(shrink*x,shrink*y,shrink*z);
      const glint=Math.max(0,cos(3*t-clock*1.8+.5*cos(a)))**10;
      const light=clamp(.42+.22*p.depth+.17*cos(a+2*t)+.28*glint);
      const radius=Math.max(.49,scale*(.008+.013*light+.003*sin(3*a)));
      lights.push({...p,light,radius});
      include(p,radius);
    }
  }
  // A golden-angle shell distributes the pointers at nearly equal solid angles.
  // Closer to the viewer the same cursor subtends a larger angle.
  for(let j=0;j<total;j++){
    const lane=j%lanes, i=Math.floor(j/lanes);
    const {x:s,v:speed}=springs[(j*7)%springs.length];
    const gather=ease((s-.045)/.36), unfold=ease((s-.58)/.38);
    const seed=(j*2.39996323)%tau;
    const t=tau*(i+lane*.435)/count+clock*.37;
    const phase=lane*tau/(lanes-1)+t*2+clock*.66;
    const r=lane===0?0:.39+.085*sin(t*4);
    const f=section(t), {dx,dy}=f;
    const Z=f.z+r*sin(phase);
    const X=f.x+f.nx*r*cos(phase),Y=f.y+f.ny*r*cos(phase)+.39*Z;
    const lat=1-(j+.5)*2/total;
    const az=seed+clock*.62+gather*2.9;
    const radius=2.15+.045*sin(3*clock+j*.61);
    const ring=radius*Math.sqrt(1-lat*lat);
    // The shell unwinds into two counter-running strands above the sample.
    const strand=j%2, along=(j-strand)/total;
    const twist=along*tau*1.55-clock*.92+strand*Math.PI;
    const sweep=sin(Math.PI*unfold);
    const lift=sin(gather*Math.PI);
    const angle=seed*7+speed*.1;
    const spread=lift*(.7+.35*sin(seed))+sweep*.65;
    let x=((1-gather)*X+gather*ring*cos(az))*(1-unfold)+unfold*7.1*(along-.5);
    let y=((1-gather)*Y+gather*radius*lat)*(1-unfold)+unfold*(.87*sin(twist)+.75*(along-.5));
    let z=((1-gather)*Z+gather*ring*sin(az))*(1-unfold)+unfold*1.4*cos(twist);
    x+=spread*cos(angle);
    y+=spread*.65*sin(angle);
    z+=spread*sin(seed)*.87;
    const p=project(x,y,z);
    const ox=p.x, oy=p.y;
    const tangent=project(x+.03*dx,y+.03*dy,z);
    const direction=Math.atan2(tangent.y-oy,tangent.x-ox);
    const orbitAngle=seed+gather*2.9+Math.PI/2;
    const spin=direction+gather*(orbitAngle-direction)*(1-unfold)+unfold*(twist+clock*.92-direction)
               +gather*(1-unfold)*.45*sin(clock*.62+seed);
    const size=scale*(small ? .55:.455)*(lane===0?1.22:.92)*(1+.27*orb)*15/(15-p.depth);
    include(p,size);
    items.push({...p,angle:spin+.97,size,lane,bank:.84*sin(phase+seed*.16)+.3*sin(az)*orb,shine:cos(phase-.5)});
  }
  const fit=Math.min(1.16,.91*w/(right-left),.91*h/(bottom-top));
  const unit=scale*fit;
  function locate(p,radius){
    p.x=w/2+(p.x-(left+right)/2)*fit;
    p.y=h/2+(p.y-(top+bottom)/2)*fit;
    const u=p.x-cursor[0]*w,v=p.y-cursor[1]*h;
    const edge=Math.min(p.x,w-p.x,p.y,h-p.y)-radius;
    // Taper the vortex near the rim rather than clipping displaced particles.
    const force=influence*clamp(1-(u*u+v*v)/(unit*unit*3.1))**2*ease(edge/(unit*.8));
    p.x+=(.56*u-.24*v)*force;
    p.y+=(.56*v+.24*u)*force;
    return force;
  }
  // Soft illumination behind the shell and a contact glow beneath it.
  ctx.save();
  ctx.translate(w/2,h/2);
  ctx.scale(unit,unit);
  const halo=ctx.createRadialGradient(0,0,.35,0,0,4.8);
  halo.addColorStop(0,'rgba(64,156,255,'+(.14+.27*orb)+')');
  halo.addColorStop(.63,'rgba(21,98,210,.07)');
  halo.addColorStop(1,'rgba(17,80,183,0)');
  ctx.fillStyle=halo;
  ctx.fillRect(-5,-5,10,10);
  ctx.translate(0,2.64);
  ctx.scale(1-.33*orb,.062);
  const pool=ctx.createRadialGradient(0,0,0,0,0,3.6);
  pool.addColorStop(0,'rgba(107,200,255,.18)');
  pool.addColorStop(.3,'rgba(24,123,244,.14)');
  pool.addColorStop(1,'rgba(20,60,155,0)');
  ctx.fillStyle=pool;
  ctx.fillRect(-4,-4,8,8);
  ctx.restore();
  if(lights.length){
    const colors=['#103a74','#145796','#137ccc','#289bec','#53c5ff','#96e7ff','#e3fcff','#ffffff'];
    const paths=colors.map(()=>new Path2D());
    for(const p of lights){
      const force=locate(p,p.radius*fit*1.5);
      const r=p.radius*fit*(1+.5*force);
      const path=paths[Math.round(7*clamp(p.light+.58*force))];
      path.moveTo(p.x+r,p.y);
      path.arc(p.x,p.y,r,0,tau);
    }
    ctx.save();
    ctx.globalAlpha=1-dissolve;
    paths.forEach((path,i)=>{ctx.fillStyle=colors[i];ctx.fill(path);});
    ctx.restore();
  }
  items.sort((a,b)=>a.depth-b.depth);
  for (const p of items){
    if(p.lane!==0 && !dissolve)continue;
    const size=p.size*fit*(.61+.39*dissolve);
    const glow=locate(p,size);
    const light=clamp(.43+p.depth*.21+p.shine*.17+glow);
    const edge=Math.sin(p.bank);
    const spec=Math.max(0,Math.cos(p.bank*2.2+p.angle-.9))**8;
    ctx.save();
    ctx.globalAlpha=(p.lane===0?1:dissolve)*(.66+.34*light);
    ctx.translate(p.x,p.y);
    ctx.rotate(p.angle);
    ctx.scale(size*Math.cos(p.bank),size);
    ctx.translate(-.34,-.48);
    ctx.lineJoin='round';
    // The cursor's bank foreshortens its face and exposes the edge of
    // the extrusion. A narrow reflection sweeps across the polished ridge.
    const ex=.16*edge,ey=.062+.023*p.shine;
    ctx.translate(ex,ey);
    ctx.strokeStyle='#010919';
    ctx.lineWidth=.075;
    ctx.stroke(pointerBody);
    ctx.fillStyle='hsl(217 75% '+(8+light*24)+'%)';
    ctx.fill(pointerBody);
    ctx.translate(-ex/2,-ey/2);
    ctx.fillStyle='hsl(209 85% '+(20+light*34+spec*18)+'%)';
    ctx.fill(pointerBody);
    ctx.translate(-ex/2,-ey/2);
    const face=ctx.createLinearGradient(.05,.07,.58,.98);
    face.addColorStop(0,'hsl(193 100% '+(62+37*light)+'%)');
    face.addColorStop(.45,'hsl(207 94% '+(23+47*light+spec*24)+'%)');
    face.addColorStop(1,'hsl(223 89% '+(13+light*28)+'%)');
    ctx.fillStyle=face;
    ctx.fill(pointerBody);
    ctx.fillStyle='rgba(235,252,255,'+clamp(.09+light*.7+spec*.4)+')';
    ctx.fill(pointerFace);
    ctx.lineWidth=.022;
    ctx.strokeStyle='rgba(211,245,255,'+(.18+.76*light)+')';
    ctx.stroke(pointerBody);
    ctx.restore();
  }
}

function resize(){
  const ratio = Math.min(devicePixelRatio, 2, Math.sqrt(1800000/(canvas.clientWidth*canvas.clientHeight)));
  canvas.width = Math.round(canvas.clientWidth*ratio);
  canvas.height = Math.round(canvas.clientHeight*ratio);
  render();
}
function tick(now) {
  if (now-previous >= 1000/40) {
    const elapsed = Math.min(75, now-previous)/1000;
    settle(elapsed); advance(elapsed);
    clock += elapsed;
    previous=now;
    render();
  }
  frame=requestAnimationFrame(tick);
}
function update(){
  cancelAnimationFrame(frame);
  if (!animate) cue.textContent='Paused · Drag to turn';
  canvas.setAttribute('aria-label','Cursor sculpture. '+(animate && !reduced.matches?'Scroll to unfold it. ':'')+
    'Drag or use the arrow keys to turn. Home resets the angle.');
  if (!animate || document.hidden || !visible || reduced.matches) {clearPointer();render();}
  motion.setAttribute('aria-label', animate?'Pause animation':'Play animation');
  motion.querySelector('path').setAttribute('d',animate?'M4 2h3v12H4zm5 0h3v12H9Z':'M3 1 14 8 3 15Z');
  if (animate && visible && !document.hidden) frame=requestAnimationFrame(tick);
}
let pausedByUser=false;
motion.onclick = () => {animate=!animate;pausedByUser=!animate;update();};
reduced.onchange = () => {if (reduced.matches) resetScene();animate=!reduced.matches && !pausedByUser;update();};
new ResizeObserver(resize).observe(canvas);
new IntersectionObserver(entries=>{visible=entries[0].isIntersecting;update();}).observe(canvas);
document.addEventListener('visibilitychange',update);
resize();
update();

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
