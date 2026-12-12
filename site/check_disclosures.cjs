// SPDX-License-Identifier: MIT
// Offline regression for the evidence index, including first-load fragment URLs.
'use strict';
const {chromium}=require('playwright-core');
const assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const {join}=require('node:path');
const url=pathToFileURL(join(__dirname,'index.html')).href;
const sections=['lab','system','results','mix','models'];

async function check(browser,width,height){
 const page=await browser.newPage({viewport:{width,height},offline:true,reducedMotion:'reduce',hasTouch:width<700});
 const errors=[];
 page.setDefaultTimeout(4000);
 page.on('pageerror',e=>errors.push(e.message));
 page.on('request',r=>{if(/^https?:/.test(r.url()))errors.push(r.url())});
 const el=s=>page.locator(s);
 const text=s=>el(s).textContent();
 const at=async s=>{
  await el(s).waitFor();
  const {y,height:h}=await el(s).boundingBox();
  assert(y>=-1&&y+h<=height+1,`${s} outside viewport (${y}, ${h}) at ${width}`);
 };
 try{
  await page.goto(url);
  const length=await page.evaluate(()=>document.documentElement.scrollHeight);
  if(width>=1100)assert(length<=5050,`Collapsed height ${length} at ${width}`);
  for(const s of ['#run','#review','#history','#paper','#mutations','#pool','#speed']){
   assert(await el(s).isVisible(),s);
   assert((await text(s)).trim().length,s);
  }
  assert.deepEqual(await el('.study').evaluateAll(nodes=>nodes.map(n=>n.id)),sections);
  assert.equal(await el('.study[open]').count(),0);
  await el('.runLinks a[href="#models"]').press('Enter');
  await at('#models[open]>summary');
  await page.keyboard.press('Tab');
  assert(await el('#models>summary').evaluate(n=>n===document.activeElement));
  await page.keyboard.press('Space');
  assert.equal(await el('#trial').isVisible(),false);
  await page.keyboard.press('Enter');
  const initial=await text('#replies');
  await el('#trial').selectOption('1');
  assert.notEqual(await text('#replies'),initial);
  await el('.scoring button:last-child').click();
  assert.equal(await el('.scoring button:last-child').getAttribute('aria-pressed'),'true');
  if(width<=930)await el('#sections').click();
  await el('#navigation a[href="#results"]').click();
  await at('#results[open]>summary');
  const ratio=await text('#ratio');
  await el('.delays button:first-child').click();
  assert.notEqual(await text('#ratio'),ratio);
  await el('.metric button:nth-child(2)').click();
  assert.match(await text('#metricTitle'),/p95/);
  for(const s of ['lab','system','mix']){
   const row=el('#'+s+'>summary');
   if(width<700)await row.tap();
   else await row.press('Enter');
  }
  assert.equal(await el('.study[open]').count(),5);
  const example=await text('#which');
  await el('#next').click();
  assert.notEqual(await text('#which'),example);
  await el('.flow .switch button:last-child').click();
  assert.match(await text('#decision'),/dispute/);
  await el('#balance').press('End');
  assert.equal(await text('#share'),'100.00%');
  for(const row of await el('.studyBody details>summary').all())await row.press('Enter');
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
  // Test startup separately from the click handlers for local links.
  for(const id of width===1440?[...sections,'audit']:['audit']){
   await page.goto('about:blank');
   await page.goto(url+'#'+id);
   await at(id==='audit'?'#audit':'#'+id+'[open]>summary');
   assert.equal(await el('.study[open]').count(),1);
  }
  await el('#audit').click();
  await el('#audit:enabled').waitFor();
  assert.match(await text('#auditCount'),/^32 \/ 32 original pairs passed/);
  assert.deepEqual(errors,[]);
  console.log(`PASS ${width}×${height}, ${length}px collapsed`);
 }finally{await page.close()}
}
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
 try{
  for(const [w,h] of [[1440,900],[1280,720],[810,900],[390,844],[320,680]])await check(browser,w,h);
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
