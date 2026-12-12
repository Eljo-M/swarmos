// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {resolve} = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('playwright-core');
const input = process.argv[2] || resolve(__dirname, 'index.html');
const target = /^(?:https?|file):/i.test(input) ? new URL(input) : pathToFileURL(resolve(input));
const local = target.protocol === 'file:';
assert.ok(local ? !target.hostname : ['localhost','127.0.0.1','[::1]'].includes(target.hostname),
          'Use a local preview');
target.hash = '';

// Sample the actual painted bitmap. A locator screenshot can scroll the page
// to center the element and inadvertently change the physics under test.
async function frame(page) {
  const png = await page.evaluate(() => {
    const c = document.querySelector('.hero canvas.weave');
    const rgba = c.getContext('2d').getImageData(0,0,c.width,c.height).data;
    if (!rgba.some((v,i) => i % 4 === 3 && v)) throw Error('Empty canvas');
    return c.toDataURL('image/png').split(',')[1];
  });
  return createHash('sha256').update(Buffer.from(png,'base64')).digest('hex');
}
async function seek(page, fraction) {
  const desired = await page.evaluate(f => {
    const y = Math.round(innerHeight * f);
    scrollTo({top:y,behavior:'instant'});
    return y;
  }, fraction);
  // Let the browser dispatch native scroll and intersection events before
  // advancing the virtual frame clock by exactly the same amount in both runs.
  await page.waitForTimeout(80);
  await page.clock.runFor(480);
  await page.evaluate(()=>{if(animate){clock=.48;render();}});
  const y = await page.evaluate(() => scrollY);
  assert.ok(Math.abs(y - desired) <= 1, 'Expected scroll ' + desired + ', got ' + y);
  return frame(page);
}
async function layout(page, full) {
  const report = await page.evaluate(() => {
    const hero = document.querySelector('.stageWrap .hero');
    const wrap = hero.closest('.stageWrap');
    const bounds = hero.getBoundingClientRect();
    const clipped = [],covered=[];
    for (const node of hero.querySelectorAll('canvas,h1,button,a')) {
      if(getComputedStyle(node).display==='none'&&node.matches('.handLayer,.lightLayer'))continue;
      const r = node.getBoundingClientRect();
      if (!r.width || !r.height || r.left < -1 || r.right > innerWidth+1 ||
          r.top < bounds.top-1 || r.bottom > bounds.bottom+1)
        clipped.push(node.id || node.tagName);
      if(node.matches('button,a,.weave')&&(r.top<0||r.bottom>innerHeight+1||
        !node.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))))covered.push(node.id||node.className);
    }
    const scene=hero.querySelector('.visual').getBoundingClientRect();
    const layers=[...hero.querySelectorAll('.handLayer,.lightLayer')].map(node=>{
      const r=node.getBoundingClientRect();
      return {inert:getComputedStyle(node).pointerEvents==='none'&&node.getAttribute('aria-hidden')==='true'&&node.tabIndex<0,
        hidden:!r.width&&!r.height,aligned:['left','top','width','height'].every(k=>Math.abs(r[k]-scene[k])<1)};
    });
    const links=[...hero.querySelectorAll('a')].map(a=>a.getAttribute('href'));
    return {clipped, covered,layers,links, overflow:document.documentElement.scrollWidth - innerWidth,
      runway:wrap.offsetHeight - hero.offsetHeight, position:getComputedStyle(hero).position,top:bounds.top+scrollY};
  });
  assert.equal(report.overflow,0,'Horizontal overflow');
  assert.deepEqual(report.clipped,[],'Hero content clipped: ' + report.clipped.join(', '));
  assert.deepEqual(report.covered,[],'Hero actions inaccessible on initial paint');
  assert.deepEqual(report.links,['#demo','#review'],'Missing Windows recording or sample workspace shortcut');
  assert.equal(await page.locator('#navigation a[href="#run"]').count(),1,'Missing replay navigation');
  assert.equal(await page.locator('#run a[href="../web/replay.html"]').count(),1,'Missing full replay');
  assert.equal(report.layers.length,2);
  assert(report.layers.every(l=>l.inert&&(full?l.aligned:l.hidden)),'Stage layers intercept input or have incorrect bounds');
  assert.ok(Math.abs(report.runway)<=1,'An extra scroll runway was inserted');
  assert(['relative','static'].includes(report.position),'Hero must move with document flow');
  return report.top;
}
async function open(browser, viewport, reduced, errors, full, noGL=false) {
  const page = await browser.newPage({viewport, offline:local, serviceWorkers:'block',
    hasTouch:viewport.width < 700, reducedMotion:reduced ? 'reduce' : 'no-preference'});
  page.setDefaultTimeout(5000);
  page.on('pageerror', e => errors.push(e.message));
  await page.route('**/*', route => {
    const u = new URL(route.request().url());
    if (local ? u.protocol === 'file:' && !u.hostname : u.origin === target.origin) return route.continue();
    errors.push('Unexpected request to ' + u.origin);
    return route.abort();
  });
  const time = Date.UTC(2026,11,12);
  if(noGL)await page.addInitScript(()=>{
    const original=HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext=function(type,...args){
      return type==='webgl2'?null:original.call(this,type,...args);
    };
  });
  await page.clock.install({time:new Date(time)});
  await page.clock.pauseAt(new Date(time + 2000));
  await page.goto(target.href);
  await page.waitForTimeout(100);
  await page.clock.runFor(320);
  assert(await page.evaluate(()=>document.body.classList.contains('cinematic')),'Expected the cinematic stage first');
  if(!full){
    await page.locator('#stageStyle').press('Space');
    await page.clock.runFor(80);
    assert(!await page.evaluate(()=>document.body.classList.contains('cinematic')));
  }
  const shape=page.getByRole('button',{name:'Try loop',exact:true});
  assert.equal(await shape.count(),1,'The assembled knot must be the first view');
  const first=await frame(page);
  await page.evaluate(()=>render());
  assert.equal(await frame(page),first,'The first view was unstable on a stopped clock');
  await shape.press('Space');
  const alternate=await frame(page);
  await page.getByRole('button',{name:'Try knot',exact:true}).press('Enter');
  assert.notEqual(await frame(page),alternate,'Shape switch did not change the initial view');
  if (reduced) assert.equal(await frame(page),first,'Reduced-motion knot did not round trip');
  await page.evaluate(()=>scrollTo({top:0,behavior:'instant'}));
  // Let layout observers settle, then compare both views from the reset orientation.
  await page.locator("#resetSpin").evaluate(button=>button.click());
  assert.equal(await page.locator('#motion').getAttribute('aria-label'),
               reduced ? 'Play animation' : 'Pause animation');
  return page;
}
async function keyboard(page) {
  await page.clock.resume();
  const canvas = page.locator('.hero canvas.weave');
  const recording = page.locator('.hero .primary[href="#demo"]');
  const link = page.locator('.hero .secondary[href="#review"]');
  await canvas.focus();
  assert.equal(await canvas.evaluate(e => document.activeElement === e),true);
  for (let i=0; i<9; i++) {
    await page.keyboard.press('Tab');
    if (await recording.evaluate(e => e === document.activeElement)) break;
  }
  assert.ok(await recording.evaluate(e=>e===document.activeElement),'Tab did not reach the Windows recording');
  await page.keyboard.press('Enter');
  await page.waitForFunction(()=>{
    const box=document.querySelector('#demo').getBoundingClientRect();
    const title=document.querySelector('#demoTitle').getBoundingClientRect();
    return location.hash==='#demo'&&box.top>=0&&box.top<=40&&title.bottom<innerHeight;
  });
  await page.keyboard.press('Tab');
  assert.ok(await page.evaluate(()=>document.activeElement.id==='compareTest'),'Recording not reachable');
  await page.keyboard.press('Shift+Tab');
  assert.ok(await link.evaluate(e => e === document.activeElement),'Tab did not reach workspace');
  // Shift+Tab can start a smooth focus scroll back to the hero. Wait for
  // that transition to finish before the next navigation supersedes it.
  await page.waitForFunction(()=>{
    const r=document.activeElement.getBoundingClientRect();
    const atRest=scrollY===window.lastScroll;
    window.lastScroll=scrollY;
    window.stableFrames=atRest?(window.stableFrames||0)+1:0;
    return r.top>=0&&r.bottom<=innerHeight&&window.stableFrames>=4;
  });
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => {
    const title = document.querySelector('#reviewTitle');
    const r = title.getBoundingClientRect();
    return location.hash === '#review' && r.top >= 0 && r.bottom < innerHeight &&
      title.contains(document.elementFromPoint(r.left+r.width/2, r.top+r.height/2)) &&
      document.querySelector('.hero').getBoundingClientRect().bottom <= 60;
  });
  await page.keyboard.press('Tab');
  assert.ok(await page.evaluate(() => !!document.activeElement.closest('#review')),
            'Tab after the anchor left the workspace');
}
async function inputChecks(page, full, reduced, touch, noGL=false){
  const mark=page.locator('.weave'),shell=page.locator('.visual');
  await mark.focus();
  const initial=await frame(page);
  await page.keyboard.press('ArrowLeft');
  assert.notEqual(await frame(page),initial,'Keyboard turn had no visible effect');
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+ArrowRight');
  await page.clock.runFor(200);
  assert(await page.evaluate(()=>influence>.7&&!stageAim),'Keyboard lens triggered hand action or did not respond');
  await page.keyboard.press('Escape');
  await page.clock.runFor(320);
  assert(await page.evaluate(()=>influence<.04),'Lens remained latched');
  const box=await mark.boundingBox();
  const x=box.x+box.width/2,y=box.y+box.height/2;
  if(touch){
    const session=await page.context().newCDPSession(page);
    const gesture=(type,x)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:x==null?[]:[{x,y}]});
    await gesture('touchStart',x);
    await gesture('touchMove',x+box.width*.31);
    await gesture('touchEnd');
    await session.detach();
    assert(await page.evaluate(()=>Math.abs(yaw)>.1&&!held&&scrollY===0),'Touch drag lost capture or scrolled');
    assert((await mark.evaluate(c=>getComputedStyle(c).touchAction)).includes('pan-y'),'Native vertical touch scroll disabled');
  }
  const handEnabled=full&&!noGL&&!reduced;
  assert.equal(await shell.evaluate(node=>node.tabIndex>=0),handEnabled,'Unavailable hand controls remained in Tab order');
  if(handEnabled){
    await shell.focus();
    await page.keyboard.press('ArrowLeft');
    await page.clock.runFor(250);
    assert(await page.evaluate(()=>stageGlow>.6&&stageSide===1&&find('.visual').classList.contains('contact')),'Left fingertip missed');
    await page.keyboard.press('ArrowRight');
    await page.clock.runFor(96);
    assert(await page.evaluate(()=>stageSide===-1),'Right fingertip missed');
    await page.keyboard.press('Escape');
    await page.clock.runFor(350);
    assert(await page.evaluate(()=>stageGlow<.08&&!stageAim),'Escape did not release contact');
    const area=await shell.boundingBox();
    const unit=Math.min(.00207*area.width,.00345*area.height);
    const pan=Math.min(.91,Math.atan2(area.height*.695,area.width))-.017;
    const radius=Math.min(.18*area.width,.27*area.height)+.037*Math.min(area.width,area.height)+45*unit;
    const fingerX=area.x+area.width/2-radius*Math.cos(pan);
    const fingerY=area.y+area.height/2+radius*Math.sin(pan);
    await page.mouse.move(fingerX,fingerY);
    await page.clock.runFor(120);
    assert(await page.evaluate(()=>stageAim&&getComputedStyle(find('.visual')).cursor==='none'),'Finger did not replace cursor');
    await page.mouse.move(x,y);
    await page.clock.runFor(80);
    assert(await page.evaluate(()=>!stageAim&&getComputedStyle(find('.visual')).cursor!=='none'),'Cursor not restored at the knot');
    await page.mouse.move(1,1);
  }
}
async function exercise(browser, width, height, reduced, full) {
  const viewport = {width,height}, errors=[];
  let idle;
  if (!reduced) {
    // A second render without scrolling isolates the effect of the scroll
    // from the continuously spinning scene at an identical animation time.
    const control = await open(browser,viewport,false,errors,full);
    try { idle = [await frame(control),await seek(control,0)]; }
    finally { await control.close(); }
  }
  const p = await open(browser,viewport,reduced,errors,full);
  try {
    const top = await layout(p,full);
    const start = await frame(p);
    const mid = await seek(p,.34);
    const delta=await p.evaluate(()=>find('.hero').getBoundingClientRect().top+scrollY);
    assert(Math.abs(top-delta)<1,'Hero was pinned instead of scrolling with the document');
    if (reduced) {
      assert.equal(start,mid,'Reduced-motion scroll changed pixels');
      assert.equal(await seek(p,0),start,'Reduced-motion return changed pixels');
    } else {
      assert.equal(start,idle[0],'Unmatched initial conditions');
      assert.notEqual(mid,start,'Scroll did not change the canvas');
      assert.notEqual(mid,idle[1],'Only autoplay changed the canvas');
      const farther=await seek(p,.44);
      assert.notEqual(farther,mid,'Visible knot did not continue to respond to scroll');
      assert.notEqual(farther,idle[1],'Scroll matched idle animation');
      await seek(p,.34);
      const motion = p.locator('#motion');
      await motion.press('Space');
      assert.equal(await motion.getAttribute('aria-label'),'Play animation');
      await p.clock.runFor(120);
      assert(await p.evaluate(()=>find('.visual').tabIndex<0),'Paused hand is a dead tab stop');
      const paused = await frame(p);
      assert.equal(await seek(p,0),paused,'Paused canvas changed on reverse scroll');
      assert.equal(await seek(p,.46),paused,'Paused canvas changed on forward scroll');
      await motion.press('Enter');
      assert.equal(await motion.getAttribute('aria-label'),'Pause animation');
      await p.clock.runFor(320);
      const resumed = await frame(p);
      assert.notEqual(resumed,paused,'Animation did not resume');
      assert.notEqual(await seek(p,0),resumed,'Return scroll did not change the canvas');
    }
    await inputChecks(p,full,reduced,width<700);
    await keyboard(p);
    assert.deepEqual(errors,[]);
    console.log(JSON.stringify({width,height,reduced,full,keyboard:true,
      start:start.slice(0,12),idle:idle?.[1].slice(0,12),mid:mid.slice(0,12)}));
  } finally { await p.close(); }
}
// Exercise the real motion preference and WebGL context events on a landscape
// phone. The minimal view stays open between transitions.
async function stageLabels(browser,webgl) {
  const page=await browser.newPage({viewport:{width:844,height:390},offline:local,
    reducedMotion:'no-preference',serviceWorkers:'block'});
  const errors=[];
  page.setDefaultTimeout(6000);
  page.on('pageerror',e=>errors.push(e.message));
  try {
    await page.route('**/*',route=>{
      const url=new URL(route.request().url());
      return (local?url.protocol==='file:'&&!url.hostname:url.origin===target.origin)
        ?route.continue():route.abort();
    });
    await page.goto(target.href);
    const stage=page.locator('#stageStyle'),motion=page.locator('#motion');
    const check=async expected=>{
      const labels=await stage.evaluate(b=>[b.title,b.getAttribute('aria-label')]);
      assert.deepEqual(labels,[expected,expected]);
    };
    const full='Switch to minimal view',dark='Show dark stage';
    const playing=webgl?'Show interactive hands':dark;
    assert.equal(await page.evaluate(()=>!!document.querySelector('.handLayer').getContext('webgl2')),webgl);
    await check(full);
    await stage.click();
    await check(playing);
    await motion.click();
    await check(dark);
    await motion.click();
    await check(playing);
    for(const reduce of [true,false]){
      await page.emulateMedia({reducedMotion:reduce?'reduce':'no-preference'});
      await page.waitForFunction(label=>document.querySelector('#motion').getAttribute('aria-label')===label,
        reduce?'Play animation':'Pause animation');
      await check(reduce?dark:playing);
    }
    if(webgl){
      for(const lost of [true,false]){
        await page.evaluate(lost=>{
          const canvas=document.querySelector('.handLayer');
          window.transitionSeen=false;
          canvas.addEventListener(lost?'webglcontextlost':'webglcontextrestored',()=>{window.transitionSeen=true},{once:true});
          if(lost){
            window.loss=canvas.getContext('webgl2').getExtension('WEBGL_lose_context');
            window.loss.loseContext();
          }else window.loss.restoreContext();
        },lost);
        await page.waitForFunction(()=>window.transitionSeen);
        await check(lost?dark:playing);
      }
    }
    await stage.click();
    await check(full);
    assert.deepEqual(errors,[]);
    console.log('Stage labels passed at 844x390 with WebGL2 '+(webgl?'enabled':'disabled'));
  }finally{await page.close()}
}
(async () => {
  const fallbackBrowser=await chromium.launch({headless:true,chromiumSandbox:true,
    executablePath:process.env.CHROMIUM,args:['--disable-background-networking','--disable-webgl']});
  try{await stageLabels(fallbackBrowser,false)}finally{await fallbackBrowser.close()}
  const browser = await chromium.launch({headless:true,chromiumSandbox:true,
    executablePath:process.env.CHROMIUM,
    args:['--disable-background-networking','--disable-accelerated-2d-canvas']});
  let failures = 0;
  try {
    await stageLabels(browser,true);
    if(process.argv.includes('--labels-only'))return;
    for (const [w,h] of [[1440,900],[390,844],[320,740]]) {
      for (const reduced of [false,true]) for(const full of [true,false]){
        try { await exercise(browser,w,h,reduced,full); }
        catch (e) { failures++; console.error({w,h,reduced,full},e); }
      }
    }
    const errors=[];
    const fallback=await open(browser,{width:1280,height:720},false,errors,true,true);
    try{
      await layout(fallback,true);
      await inputChecks(fallback,true,false,false,true);
      await keyboard(fallback);
      assert.deepEqual(errors,[]);
      console.log('WebGL2 unavailable, knot controls and links passed');
    }finally{await fallback.close()}
  } finally { await browser.close(); }
  assert.equal(failures,0,'Scroll checks failed');
})().catch(e => { console.error(e); process.exitCode=1; });
