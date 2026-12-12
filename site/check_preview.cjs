// SPDX-License-Identifier: MIT
// The expected hashes come from each original screenshot record. Run entirely
// offline against the relative assets in this checkout, with CHROMIUM set.
'use strict';
const { chromium }=require('playwright-core');
const { pathToFileURL }=require('node:url');
const { join }=require('node:path');
const { readFileSync }=require('node:fs');
const { createHash }=require('node:crypto');
const assert=require('node:assert/strict');
const hashes={
  "0-loaded.png": "73fb292fe20970f437a005cf71b624dbb701fd2df724fd97676b7c9b4098fae5",
  "0-interaction.png": "e907bd1dfac7ac6f6b54734e8df8de80ccac91c3ada542ede94bfc625fccc3f4",
  "0-checked.png": "7d1770528e58842ad76b3718dbbb0fe8829f77baf6aedf847ab2bad0f6a099cc",
  "1-loaded.png": "f290cf5ea4319e086e4e5004c6c24361ef399d6179dc4d5f46a77b3648ebfa09",
  "1-interaction.png": "29067eaf33a2958fb30015e2cee7d37fd9abd45d292eb39163ad3525e588b3ef",
  "1-checked.png": "3d4a4eacca377a50a6b4c42437b1b1db6b3a47a909c3c2c3a2a54f9e292ab852"
};
const pageURL=pathToFileURL(join(__dirname,'index.html')).href;
let bytes=0;
for (const [file,sha] of Object.entries(hashes)){
  const raw=readFileSync(join(__dirname,'assets','planner',file));
  assert.equal(createHash('sha256').update(raw).digest('hex'),sha,file);
  bytes+=raw.length;
  let at=8;
  while(at<raw.length){
    assert(['IHDR','IDAT','IEND'].includes(raw.toString('ascii',at+4,at+8)),'Unexpected PNG metadata');
    at+=12+raw.readUInt32BE(at);
  }
  assert.equal(at,raw.length);
}
assert(bytes<240000);
console.log(bytes+' bytes, six original digests matched');

async function test(browser,width,height){
  const p=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',
    reducedMotion:'reduce',hasTouch:width<800});
  const errors=[],loads=new Set();
  p.setDefaultTimeout(5000);
  p.on('pageerror',e=>errors.push(e.message));
  p.on('request',r=>{
    const u=new URL(r.url());
    if (u.protocol!=='file:')errors.push(u.protocol);
    if (u.pathname.includes('/assets/planner/'))loads.add(u.pathname.split('/').pop());
  });
  const el=s=>p.locator(s);
  const complete=()=>p.waitForFunction(()=>!document.querySelector('.testContent').hasAttribute('aria-busy'));
  const dimensions=()=>p.evaluate(()=>['.mast header','.demoRow','#testViewer','.testContent','.testControls'].every(sel=>{
    const n=document.querySelector(sel);
    return n.scrollWidth<=n.clientWidth+1;
  })&&document.documentElement.scrollWidth===innerWidth);
  try {
    await p.goto(pageURL);
    await p.waitForFunction(()=>document.querySelector('#chainStatus').dataset.state==='ok');
    assert.equal(loads.size,0,'Hero must not fetch any browser test images');
    assert(await dimensions(),'Page overflow at '+width);
    if(width<=930)await el('#sections').click();
    await el('#navigation a[href="#demo"]').click();
    await p.waitForFunction(()=>document.querySelectorAll('.demoPair img[data-ready]').length===2);
    assert.deepEqual([...loads].sort(),['0-checked.png','1-checked.png']);
    await p.keyboard.press('Tab');
    assert(await el('#compareTest').evaluate(n=>document.activeElement===n));
    if(width<800)await el('#compareTest').tap();
    else await p.keyboard.press('Enter');
    await complete();
    assert(await dimensions(),'Modal overflow at '+width);
    assert.match(await el('#testStatus').textContent(),/20 trays.+12/);
    assert.match(await el('.testNote').textContent(),/224 ms/);
    assert.equal(await el('.testControls button:focus').textContent(),'Result');
    assert.equal(await el('.testBay i:visible').count(),0);
    await p.keyboard.press('ArrowLeft');
    await complete();
    assert.equal(await el('.testBay i:visible').count(),2);
    assert(await el('.testBay').evaluateAll(bays=>bays.every((bay,i)=>{
      const img=bay.querySelector('img'),box=img.getBoundingClientRect();
      const marker=bay.querySelector('i').getBoundingClientRect();
      const [x,y,w,h]=i?[274,380,390,780]:[719,219,1100,720];
      return img.naturalWidth===w&&img.naturalHeight===h&&
       Math.abs(marker.left+marker.width/2-box.left-box.width*x/w)<.5&&
       Math.abs(marker.top+marker.height/2-box.top-box.height*y/h)<.5;
    })));
    await p.keyboard.press('Home');
    await complete();
    assert.match(await el('#testStatus').textContent(),/16 trays/);
    assert.deepEqual([...loads].sort(),Object.keys(hashes).sort());
    await el('.testControls').evaluate(n=>{
      const b=n.querySelectorAll('button');b[1].click();b[0].click();b[2].click();
    });
    await complete();
    assert.equal(await el('.testBay i:visible').count(),0);
    assert(await el('.testBay img').evaluateAll(list=>list.every(img=>img.src.endsWith('-checked.png'))));
    assert(await dimensions());
    await p.keyboard.press('Escape');
    await p.waitForFunction(()=>document.activeElement.id==='compareTest');
    assert.equal(await el('#testViewer[open]').count(),0);
    if (width===1280){
      await p.goto('about:blank');
      await p.route('**/0-loaded.png',r=>r.abort());
      await p.goto(pageURL);
      await el('#compareTest').click();await complete();
      await p.keyboard.press('Home');await complete();
      assert.match(await el('#testStatus').textContent(),/could not be loaded/);
      assert.equal(await el('.testBay img:visible,.testBay i:visible').count(),0);
      await p.keyboard.press('End');await complete();
      assert.match(await el('#testStatus').textContent(),/20 trays/);
      await el('#testClose').click();
    }
    assert.deepEqual(errors,[]);
    console.log('PASS recorded desktop comparison '+width+'×'+height);
  }finally{await p.close()}
}
(async()=>{
  const b=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
  try {for(const [w,h] of [[320,680],[390,844],[844,390],[931,680],[1280,720],[1440,900]])await test(b,w,h)}
  finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
