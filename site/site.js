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
for (const row of results.timings) {
  const button = document.createElement('button');
  button.textContent = row.delay+' ms';
  delays.append(button);
  const ratio = (row.baseline/row.asyncMs).toFixed(2)+'×';
  button.onclick = () => {
    choose(delays, button);
    const bars = find('#bars');
    bars.replaceChildren();
    for (const [name,time] of [['Demand only',row.baseline],['Async prefetch',row.asyncMs]]) {
      const group = document.createElement('div');
      const label = document.createElement('p');
      const ms = document.createElement('span');
      const bar = document.createElement('i');
      ms.textContent = time.toLocaleString('en-US',{minimumFractionDigits:1,maximumFractionDigits:1})+' ms';
      label.append(name, ms);
      bar.style.width = 100*time/Math.max(row.baseline,row.asyncMs)+'%';
      group.append(label, bar);
      bars.append(group);
    }
    find('#ratio').textContent = ratio+' elapsed speedup with '+row.delay+' ms of simulated service per call.';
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
function render() {
  const w = canvas.width, h = canvas.height;
  ctx.clearRect(0,0,w,h);
  const scale = Math.min(w/7.9,h/7.35);
  ctx.save();
  ctx.translate(w*.5,h*.51);
  ctx.scale(scale*1.11, scale*.95);
  ctx.rotate(-.33+.06*sin(clock*.45));
  const layers = colors.map(()=>new Path2D());
  for (let i=0; i<360; i++) {
    const t = tau*i/360+clock*.085;
    const x = sin(t)+2*sin(2*t), y = cos(t)-2*cos(2*t), z = -sin(3*t);
    const dx = cos(t)+4*cos(2*t), dy = -sin(t)+4*sin(2*t);
    const length = Math.hypot(dx,dy);
    const band = .51+.20*cos(3*t-.8)+.05*sin(5*t+clock);
    for (let j=0; j<48; j++) {
      const a = tau*j/48+3*t+clock*.18;
      const r = band*(1+.20*cos(3*a+4*t)+.10*cos(5*a+clock));
      const lateral = r*cos(a);
      const depth = z+r*sin(a);
      const px = x+dy*lateral/length;
      const py = y-dx*lateral/length+.46*depth;
      const light = .48+.23*depth+.145*cos(a+2*t);
      const path = layers[Math.max(0,Math.min(8,Math.round(8*light)))];
      const radius = .009+.013*light+.003*sin(3*a);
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
    clock += Math.min(75, now-previous)/1000;
    previous=now;
    render();
  }
  frame=requestAnimationFrame(tick);
}
function update(){
  cancelAnimationFrame(frame);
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
