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
const colors = ['#9fbaf6','#789aed','#5279ed','#355fe8','#244de2','#1c42d1','#1435b2','#0b279c','#071b76'];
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
let yaw = 0, tilt = 0, held = null, loop = true;
const shape = find('#shape');
shape.onclick = () => {
  loop = !loop;
  shape.textContent = loop?'Try knot':'Try loop';
  shape.setAttribute('aria-label',loop?'Switch to knot':'Switch to loop');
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
function render() {
  const w = canvas.width, h = canvas.height;
  ctx.clearRect(0,0,w,h);
  const scale = Math.min(w/7.9,h/7.35);
  ctx.save();
  ctx.translate(w*.5,h*.51);
  ctx.scale(scale*1.11, scale*.95);
  ctx.rotate((loop?-.15:-.33)+.06*sin(clock*.45));
  const transform = ctx.getTransform().inverse();
  const mouse = transform.transformPoint({x:w*cursor[0],y:h*cursor[1]});
  const cy=cos(yaw), sy=sin(yaw), ct=cos(tilt), st=sin(tilt);
  const layers = colors.map(()=>new Path2D());
  for (let i=0; i<360; i++) {
    const t = tau*i/360+clock*.085;
    const x = loop?3.37*sin(t):sin(t)+2*sin(2*t);
    const y = loop?1.58*sin(2*t):cos(t)-2*cos(2*t);
    const z = loop ? .82*cos(t):-sin(3*t);
    const dx = loop?3.37*cos(t):cos(t)+4*cos(2*t), dy = loop?3.16*cos(2*t):-sin(t)+4*sin(2*t);
    const length = Math.hypot(dx,dy);
    const band = .51+.20*cos(3*t-.8)+.05*sin(5*t+clock);
    for (let j=0; j<48; j++) {
      const a = tau*j/48+3*t+clock*.18;
      const r = band*(1+.20*cos(3*a+4*t)+.10*cos(5*a+clock));
      const lateral = r*cos(a);
      const baseZ = z+r*sin(a);
      const baseX = x+dy*lateral/length;
      const baseY = y-dx*lateral/length;
      let px = cy*baseX+sy*baseZ;
      const zTurn = cy*baseZ-sy*baseX;
      const depth = zTurn*ct-baseY*st;
      let py = ct*baseY+st*zTurn+.46*depth;
      const u = px-mouse.x, v = py-mouse.y;
      const falloff = Math.max(0,1-(u*u+v*v)/3.1);
      const force = influence*falloff*falloff;
      px += (.56*u-.24*v)*force;
      py += (.56*v+.24*u)*force;
      const light = .48+.23*depth+.145*cos(a+2*t)+.44*force;
      const path = layers[Math.max(0,Math.min(8,Math.round(8*light)))];
      const radius = Math.max(.004,.009+.013*light+.003*sin(3*a));
      path.moveTo(px+radius,py);
      path.arc(px,py,radius,0,tau);
    }
  }
  layers.forEach((path,i) => {ctx.fillStyle=colors[i];ctx.fill(path);});
  ctx.restore();
}
function resize(){
  const ratio = Math.min(devicePixelRatio, 2);
  canvas.width = Math.round(canvas.clientWidth*ratio);
  canvas.height = Math.round(canvas.clientHeight*ratio);
  render();
}
function tick(now) {
  if (now-previous >= 1000/24) {
    const elapsed = Math.min(75, now-previous)/1000;
    settle(elapsed);
    clock += elapsed;
    previous=now;
    render();
  }
  frame=requestAnimationFrame(tick);
}
function update(){
  cancelAnimationFrame(frame);
  if (!animate || document.hidden || !visible || reduced.matches) {clearPointer();render();}
  motion.setAttribute('aria-label', animate?'Pause animation':'Play animation');
  motion.querySelector('path').setAttribute('d',animate?'M4 2h3v12H4zm5 0h3v12H9Z':'M3 1 14 8 3 15Z');
  if (animate && visible && !document.hidden) frame=requestAnimationFrame(tick);
}
motion.onclick = () => {animate=!animate;update();};
reduced.onchange = () => {animate=!reduced.matches;update();};
new ResizeObserver(resize).observe(canvas);
new IntersectionObserver(entries=>{visible=entries[0].isIntersecting;update();}).observe(canvas);
document.addEventListener('visibilitychange',update);
resize();
update();
