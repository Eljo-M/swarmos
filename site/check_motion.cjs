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
    const c = document.querySelector('.hero canvas');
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
async function layout(page, reduced, mid) {
  const report = await page.evaluate(() => {
    const hero = document.querySelector('.stageWrap .hero');
    const wrap = hero.closest('.stageWrap');
    const bounds = hero.getBoundingClientRect();
    const clipped = [];
    for (const node of hero.querySelectorAll('canvas,h1,button,a')) {
      const r = node.getBoundingClientRect();
      if (!r.width || !r.height || r.left < -1 || r.right > innerWidth+1 ||
          r.top < bounds.top-1 || r.bottom > bounds.bottom+1)
        clipped.push(node.id || node.tagName);
    }
    const canvas = hero.querySelector('canvas').getBoundingClientRect();
    return {clipped, overflow:document.documentElement.scrollWidth - innerWidth,
      runway:wrap.offsetHeight - hero.offsetHeight, position:getComputedStyle(hero).position,
      canvasOnScreen:canvas.top >= -1 && canvas.bottom <= innerHeight+1};
  });
  assert.equal(report.overflow,0,'Horizontal overflow');
  assert.deepEqual(report.clipped,[],'Hero content clipped: ' + report.clipped.join(', '));
  if (reduced) assert.ok(Math.abs(report.runway) <= 1,'Reduced motion has an extra scroll runway');
  else {
    assert.equal(report.position,'sticky');
    assert.ok(report.runway > 1,'Missing scroll runway');
    if (mid) assert.ok(report.canvasOnScreen,'Animated canvas left viewport');
  }
  return report.runway;
}
async function open(browser, viewport, reduced, errors) {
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
  await page.clock.install({time:new Date(time)});
  await page.clock.pauseAt(new Date(time + 2000));
  await page.goto(target.href);
  await page.waitForTimeout(100);
  await page.clock.runFor(320);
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
  const canvas = page.locator('.hero canvas');
  const link = page.locator('.hero .primary[href="#review"]');
  await canvas.focus();
  assert.equal(await canvas.evaluate(e => document.activeElement === e),true);
  for (let i=0; i<9; i++) {
    await page.keyboard.press('Tab');
    if (await link.evaluate(e => e === document.activeElement)) break;
  }
  assert.ok(await link.evaluate(e => e === document.activeElement),'Tab did not reach workspace');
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
async function exercise(browser, width, height, reduced) {
  const viewport = {width,height}, errors=[];
  let idle;
  if (!reduced) {
    // A second render without scrolling isolates the effect of the scroll
    // from the continuously spinning scene at an identical animation time.
    const control = await open(browser,viewport,false,errors);
    try { idle = [await frame(control),await seek(control,0)]; }
    finally { await control.close(); }
  }
  const p = await open(browser,viewport,reduced,errors);
  try {
    const runway = await layout(p,reduced,false);
    const start = await frame(p);
    const mid = await seek(p,.46);
    await layout(p,reduced,true);
    if (reduced) {
      assert.equal(start,mid,'Reduced-motion scroll changed pixels');
      assert.equal(await seek(p,0),start,'Reduced-motion return changed pixels');
    } else {
      assert.equal(start,idle[0],'Unmatched initial conditions');
      assert.notEqual(mid,start,'Scroll did not change the canvas');
      assert.notEqual(mid,idle[1],'Only autoplay changed the canvas');
      const strands=await seek(p,.99);
      assert.notEqual(strands,mid,'Shell did not unwind into strands');
      assert.notEqual(strands,idle[1],'Unwinding matched idle animation');
      await seek(p,.46);
      const motion = p.locator('#motion');
      await motion.press('Space');
      assert.equal(await motion.getAttribute('aria-label'),'Play animation');
      await p.clock.runFor(120);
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
    await keyboard(p);
    assert.deepEqual(errors,[]);
    console.log(JSON.stringify({width,height,reduced,runway,keyboard:true,
      start:start.slice(0,12),idle:idle?.[1].slice(0,12),mid:mid.slice(0,12)}));
  } finally { await p.close(); }
}
(async () => {
  const browser = await chromium.launch({headless:true,chromiumSandbox:true,
    executablePath:process.env.CHROMIUM,
    args:['--disable-background-networking','--disable-accelerated-2d-canvas']});
  let failures = 0;
  try {
    for (const [w,h] of [[1440,900],[390,844],[320,740]]) {
      for (const reduced of [false,true]) {
        try { await exercise(browser,w,h,reduced); }
        catch (e) { failures++; console.error({w,h,reduced},e); }
      }
    }
  } finally { await browser.close(); }
  assert.equal(failures,0,'Scroll checks failed');
})().catch(e => { console.error(e); process.exitCode=1; });
