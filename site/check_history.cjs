// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
const {chromium}=require('playwright-core'),fs=require('fs'),path=require('path'),assert=require('node:assert/strict'),{pathToFileURL}=require('url');
(async()=>{
const root=path.resolve(__dirname,'..');
const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-accelerated-2d-canvas']});
const summary=[];
try{
for (const width of [1440,390,320,768,1024]){
 const p=await browser.newPage({viewport:{width,height:width>1000?960:840},reducedMotion:'reduce',hasTouch:width<700});
 p.setDefaultTimeout(4000);
 const errors=[];
 p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>{if(/^https?:/.test(r.url()))errors.push(r.url())});
 await p.goto(pathToFileURL(path.join(root,'site/index.html')).href);
 const e=s=>p.locator(s), seq=e('.sequence button'),dialog=e('#evidence');
 await e('#chainStatus[data-state=ok]').waitFor();
 await e('#traceDigest').press('Enter');
 await e('#matchText').waitFor();
 assert.equal(await e('.returnLink path').evaluate(el=>el.getAnimations().length),0);
 const pathData=await e('.returnLink path').getAttribute('d');
 assert.ok(pathData.includes(width<741?' V ':' H '));
 assert.equal(await seq.first().locator('code').textContent(),await seq.last().locator('code').textContent());
 await e('#traceDigest').press('Space');
 assert.equal(await e('#matchText').isVisible(),false);
 assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth),width);
 const motion=e('#motion');
 assert.equal(await motion.getAttribute('aria-label'),'Play animation');
 const canvas=e('canvas.weave');
 const hash=async()=>canvas.evaluate(async c=>{const d=c.getContext('2d').getImageData(0,0,c.width,c.height);return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',d.data))).join()});
 const initial=await hash();
 await canvas.hover();await p.waitForTimeout(190);assert.equal(await hash(),initial);
 if(width>=1000){
  await p.emulateMedia({reducedMotion:'no-preference'});
  await canvas.hover();await p.waitForFunction(()=>influence>.7);
  await p.mouse.move(1,1);await p.waitForFunction(()=>influence===0);
  await motion.click();await p.waitForTimeout(130);const held=await hash();await canvas.hover();await p.waitForTimeout(200);assert.equal(await hash(),held);
 } else if(width<700){
  const box=await canvas.boundingBox();const client=await p.context().newCDPSession(p);
  const drag=async(type,x)=>client.send('Input.dispatchTouchEvent',{type,touchPoints:x?[{x:box.x+box.width*x,y:box.y+box.height*.5}]:[]});
  await drag('touchStart',.3);await drag('touchMove',.45);await drag('touchMove',.6);await drag('touchEnd');await p.waitForTimeout(110);
  assert.notEqual(await hash(),initial);
 }
 await seq.first().focus();await p.keyboard.press('ArrowRight');await p.keyboard.press('Enter');await dialog.waitFor();
 assert.equal(await e('#checkpointTitle').textContent(),'Change the note');
 await p.keyboard.press('ArrowRight');assert.equal(await e('#checkpointTitle').textContent(),'Recover the original');
 assert.equal(await dialog.evaluate(el=>el.scrollWidth===el.clientWidth),true);
 await p.keyboard.press('Escape');await dialog.waitFor({state:'hidden'});assert.ok(await seq.nth(1).evaluate(b=>b===document.activeElement));
 if(width<700){await seq.first().tap();await e('#dismiss').tap();}
 const [dl]=await Promise.all([p.waitForEvent('download'),e('#saveProof').click()]);
 assert.ok(fs.readFileSync(await dl.path()).equals(Buffer.from(await p.evaluate(()=>checkpointProof.rows.map(r=>JSON.stringify(r)).join('\n')+'\n'))));
 assert.deepEqual(errors,[]);
 console.log('PASS',width);
 summary.push({width,errors});await p.close();
}
const p=await browser.newPage();
await p.route('**/proof.js',r=>r.fulfill({contentType:'application/javascript',body:fs.readFileSync(path.join(root,'site/proof.js'),'utf8').replace(/("signature": ")([a-f0-9])/,(_,k,x)=>k+(parseInt(x,16)^1).toString(16))}));
await p.goto(pathToFileURL(path.join(root,'site/index.html')).href);
await p.locator('#chainStatus[data-state=fail]').waitFor({timeout:4000});
assert.equal(await p.locator('.sequence button:disabled').count(),3);
console.log('PASS altered signature');
console.log(JSON.stringify(summary))
}finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
