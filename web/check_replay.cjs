// SPDX-License-Identifier: MIT
// CHROMIUM must point to a local executable. Only file URLs are permitted.
'use strict';
const {chromium} = require('playwright-core');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {createHash,createPublicKey,verify} = require('node:crypto');

const read = name => fs.readFileSync(path.join(__dirname,name),'utf8');
const url = name => pathToFileURL(path.join(__dirname,name)).href;
const page = read('replay.html'), script = read('replay.js');
const embedded = /<script type="application\/json" id="recording">([\s\S]*?)<\/script>/;
const recording = JSON.parse(page.match(embedded)[1]);
const original = JSON.parse(read('index.html').match(/const capture=([\s\S]*?);\s*function dagScene/)[1]);
const digest = data => createHash('sha256').update(JSON.stringify(data)).digest('hex');
assert.deepEqual(recording,original,'Recording must match the Observatory fixture');
assert.equal(recording.events.length,44);
assert.ok(script.includes(digest(recording)));
assert.doesNotMatch(script,/\b(fetch|WebSocket|XMLHttpRequest|EventSource|sendBeacon|postMessage|eval)\b/);
assert.match(page,/connect-src 'none'/);

const receipts = [39,44].map(n=>recording.events[n-1].data);
const key = createPublicKey({
  key:Buffer.from('302a300506032b6570032100'+receipts[0].public_key_hex,'hex'),
  format:'der',type:'spki'
});
for (const d of receipts) {
  const body = Buffer.from(d.body_hex || d.restored_root,'hex');
  const header = Buffer.alloc(17);
  header.writeUInt8(d.kind);
  header.writeBigUInt64BE(BigInt(d.unix_ms),1);
  header.writeBigUInt64BE(BigInt(body.length),9);
  const bytes = Buffer.concat([Buffer.from('SwarmOS/receipt/v2'),header,body]);
  assert.ok(verify(null,bytes,key,Buffer.from(d.signature_hex,'hex')));
}
const errors = [];
async function open(browser,width,alter,updatePin=false) {
  const p = await browser.newPage({
    viewport:{width,height:width>900?900:800},offline:true,
    reducedMotion:'reduce',serviceWorkers:'block',acceptDownloads:false
  });
  p.setDefaultTimeout(5000);
  p.on('pageerror', e=>errors.push(e.message));
  p.on('websocket', s=>errors.push(s.url()));
  p.on('request', r=>{ if (!r.url().startsWith('file:')) errors.push(r.url()); });
  await p.route(/^https?:/,r=>r.abort());
  if (alter === 'unsupported') {
    await p.addInitScript(()=>Object.defineProperty(globalThis,'crypto',{value:{}}));
  } else if (alter) {
    const copy = structuredClone(recording);
    alter(copy.events);
    await p.route('**/replay.html', r=>r.fulfill({
      contentType:'text/html',
      body:page.replace(embedded, block=>block.replace(embedded.exec(block)[1], JSON.stringify(copy)))
    }));
    // In-memory changes to the outer checksum isolate the inner receipt/consistency checks.
    if (updatePin) await p.route('**/replay.js',r=>r.fulfill({
      contentType:'application/javascript',body:script.replace(digest(recording),digest(copy))
    }));
  }
  await p.goto(url('replay.html'));
  await p.waitForSelector('#integrity[data-result]');
  return p;
}

async function exercise(browser,width) {
  const p = await open(browser,width);
  try {
    assert.equal(await p.getAttribute('#integrity','data-result'),'ok');
    assert.equal(await p.locator('form,iframe,input:not([type=range]),textarea,a').count(),0);
    assert.equal(await p.textContent('#title'),'Release contested');
    assert.equal(await p.locator('.quote').count(),3);
    await p.locator('#seek').press('Home');
    await p.locator('#seek').press('ArrowRight');
    assert.equal(await p.inputValue('#seek'),'2');
    await p.locator('#next').press('Enter');
    assert.equal(await p.inputValue('#seek'),'3');
    await p.locator('#prev').press('Space');
    assert.equal(await p.inputValue('#seek'),'2');
    await p.locator('#chapters button').last().press('Enter');
    assert.equal(await p.inputValue('#seek'),'44');
    assert.equal(await p.textContent('#play'),'Replay');
    await p.locator('#inspect summary').press('Space');
    const result = await p.evaluate(()=>{
      const slider = document.getElementById('seek');
      const data = [], problems = [];
      for (let n=1;n<=Number(slider.max);n++) {
        slider.value = n;
        slider.dispatchEvent(new Event('input'));
        const value = JSON.parse(document.getElementById('raw').textContent);
        data.push(value);
        if (document.documentElement.scrollWidth>innerWidth || !document.getElementById('title').textContent)
          problems.push(n);
      }
      return {data,problems};
    });
    assert.deepEqual(result.data, recording.events);
    assert.deepEqual(result.problems,[]);
    await p.locator('#evidence summary').press('Enter');
    await p.evaluate(()=>window.scrollTo(0,document.body.scrollHeight));
    assert.ok(await p.evaluate(()=>['#integrity','header strong'].every(s=>{
      const r=document.querySelector(s).getBoundingClientRect();
      return r.width>0 && r.top>=0 && r.bottom<innerHeight && r.right<=innerWidth;
    })));
    if (width===390) {
      await p.click('#play');
      await p.waitForFunction(()=>Number(document.getElementById('seek').value)>1);
      await p.click('#play');
      const paused=await p.inputValue('#seek');
      await p.waitForTimeout(1100);
      assert.equal(await p.inputValue('#seek'),paused);
    }
    console.log('PASS',width,'px · 44 events, keyboard, layout, persistent status');
  } finally { await p.close(); }
}

(async () => {
  assert.ok(process.env.CHROMIUM,'Set CHROMIUM to the local browser executable');
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,
    args:['--disable-background-networking','--host-resolver-rules=MAP * ~NOTFOUND']});
  try {
    for (const width of [320,390,768,1024,1440]) await exercise(browser,width);
    const flip = v => (parseInt(v[0],16)^1).toString(16) + v.slice(1);
    const failures=[
      ['edited event', rows=>rows[0].data.detail='Changed',false],
      ['execution signature', rows=>rows[38].data.signature_hex=flip(rows[38].data.signature_hex),true],
      ['rollback signature', rows=>rows[43].data.signature_hex=flip(rows[43].data.signature_hex),true],
      ['restored root', rows=>rows[42].data.root=flip(rows[42].data.root),true],
      ['merged code', rows=>rows[37].data.source_code+=' ',true],
      ['evidence', rows=>rows[18].data.graph.evidence[0].source+=' ',true],
      ['no Web Crypto','unsupported',false]
    ];
    for (const [label,alter,pin] of failures) {
      const p=await open(browser,390,alter,pin);
      try {
        assert.equal(await p.getAttribute('#integrity','data-result'),'error',label);
        assert.equal(await p.isVisible('#viewer'),false);
        assert.ok(await p.isVisible('#checks'));
        console.log('PASS blocked',label);
      } finally { await p.close(); }
    }
    assert.deepEqual(errors,[]);
    console.log('PASS',browser.version(),'no remote requests, sockets or uncaught errors');
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1});
