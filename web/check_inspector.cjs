// SPDX-License-Identifier: MIT
// Offline. Uses the checked-in recording and an in-memory test socket.
'use strict';
const {chromium}=require('playwright-core');
const assert=require('node:assert/strict');
const fs=require('node:fs'), path=require('node:path');
const {pathToFileURL}=require('node:url');
const file=path.join(__dirname,'index.html'), html=fs.readFileSync(file,'utf8');
const tape=JSON.parse(html.match(/const capture=([\s\S]*?);\s*function dagScene/)[1]);
assert.equal(tape.events.length,44);
assert.doesNotMatch(html,/\bVirtual cursors\b|\.pointer\.action|@keyframes ripple|VERIFIED RUN\s*\//i);
async function test(browser,width,height,hosted){
 const p=await browser.newPage({viewport:{width,height},reducedMotion:hosted?'reduce':'no-preference'});
 p.setDefaultTimeout(3500);
 const faults=[],unexpected=[],url=hosted?'https://inspector.invalid/':pathToFileURL(file).href;
 p.on('pageerror',e=>faults.push(String(e)));
 await p.route('**/*',route=>{
  if(route.request().url()===url&&route.request().resourceType()==='document')
   return hosted?route.fulfill({body:html,contentType:'text/html'}):route.continue();
  unexpected.push(route.request().url());return route.abort();
 });
 await p.addInitScript(()=>{
  window.sockets=[];
  window.WebSocket=class {
   constructor(url){this.url=url;this.readyState=0;window.sockets.push(this)}
   open(){this.readyState=1;this.onopen()}
   sendRecord(record){this.onmessage({data:JSON.stringify(record)})}
   close(){this.readyState=3;this.onclose()}
  };
 });
 const get=s=>p.locator(s).textContent();
 const seek=n=>p.locator('#deskRange').evaluate((el,n)=>{el.value=n;el.dispatchEvent(new Event('input'))},n);
 const panels=()=>p.locator('#toDesktop').click();
 const graph=()=>p.locator('#details').click();
 try{
  await p.goto(url);
  assert.equal(await p.evaluate(()=>window.sockets.length),0);
  assert.equal(await get('#deskSource'),'Recorded sample');
  assert.match(await get('#deskCount'),/^Event 44 of 44 · Paused/);
  assert.match(await get('#pages'),/Contested/);
  assert.equal(await p.locator('#cursors, .pointer').count(),0);
  assert.equal(await p.evaluate(()=>document.getAnimations().length),0);
  assert.ok(await p.evaluate(()=>Array.from(document.querySelectorAll('.deck,.osbar')).every(x=>x.scrollWidth<=x.clientWidth+1)));
  await seek(1);
  assert.equal(await p.locator('.taskrow').count(),0);
  assert.equal(await p.locator('#pages q').count(),0);
  assert.doesNotMatch(await get('#codeLines'),/Rows|Cells|Columns/);
  assert.equal(await p.locator('#agentFilter').isDisabled(),true);
  await seek(8);
  assert.equal(await p.locator('.taskrow.busy').count(),2);
  await p.selectOption('#agentFilter','minutes');
  assert.match(await get('#consoleLog'),/minutes/);
  assert.doesNotMatch(await get('#consoleLog'),/register/);
  await seek(2);
  assert.match(await get('#consoleLog'),/No matching events/);
  await p.selectOption('#agentFilter','');
  await seek(18);
  assert.equal(await p.locator('#pages q').count(),0);
  await p.click('#deskNext');
  assert.equal(await p.locator('#pages q').count(),3);
  const expanded=p.locator('.browser .winbar button');
  await expanded.click();
  assert.equal(await expanded.getAttribute('aria-expanded'),'true');
  await p.keyboard.press('Escape');
  assert.equal(await expanded.getAttribute('aria-expanded'),'false');
  await seek(37);
  assert.match(await get('#codeLines'),/No source/);
  await seek(38);
  assert.match(await get('#codeLines'),/package grid/);
  await p.click('#deskPlay');
  await p.click('#deskPlay');
  const paused=await get('#deskCount');
  assert.match(paused,/Paused/);
  await p.waitForTimeout(1050);
  assert.equal(await get('#deskCount'),paused);
  await seek(44);
  await graph();
  await p.click('#verifySignature');
  await p.getByText(/Signature valid for this digest/).waitFor();
  await p.click('#flipByte');
  await p.getByText(/Changed copy rejected/).waitFor();
  const changed=structuredClone(tape);
  const receipt=changed.events[38].data;
  receipt.signature_hex=(receipt.signature_hex[0]==='a'?'b':'a')+receipt.signature_hex.slice(1);
  changed.events[37].data.source_code='<img src="https://example.invalid" onerror="alert(1)">';
  await p.setInputFiles('#file',{name:'Recorded locally.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(changed))});
  await p.getByText('Recorded locally.json · Local replay').waitFor();
  await p.click('#verifySignature');
  await p.getByText(/Signature rejected/).waitFor();
  await panels();
  assert.equal(await get('#deskSource'),'Imported records');
  assert.doesNotMatch(await get('#worktype'),/verified/i);
  assert.match(await get('#codeLines'),/<img/);
  assert.equal(await p.locator('#codeLines img').count(),0);
  if(hosted){
   await graph();
   await p.click('#connect');
   await p.evaluate(()=>{
    const socket=sockets[0];socket.open();
    socket.sendRecord({seq:1,at:'2025-12-03T09:10:11Z',kind:'dag',data:{sequence:1,task_id:'new',role:'editor',to:'running'}});
   });
   await p.waitForFunction(()=>document.getElementById('count').textContent==='1 / 1');
   await panels();
   assert.equal(await get('#deskSource'),'Daemon stream');
   assert.match(await get('#steps'),/new · editor/);
   assert.doesNotMatch(await get('#steps'),/plan|review|minutes/);
   await p.evaluate(()=>sockets[0].sendRecord({seq:2,at:'2025-12-03T09:12:13Z',kind:'dag',data:{sequence:2,task_id:'new',role:'editor',to:'failed'}}));
   await p.locator('#steps').getByText('Failed').waitFor();
   assert.match(await get('#deskCount'),/09:12:13.000 UTC/);
   await p.evaluate(()=>sockets[0].close());
   assert.equal(await get('#deskSource'),'Daemon recording');
  }
  assert.deepEqual(faults,[]);
  assert.deepEqual(unexpected,[]);
  console.log('PASS daemon inspector',width,height,hosted?'test socket':'local file');
 }finally{await p.close()}
}
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
 try{for(const [w,h,hosted] of [[390,760,false],[840,580,true],[1330,850,true]])await test(browser,w,h,hosted)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
