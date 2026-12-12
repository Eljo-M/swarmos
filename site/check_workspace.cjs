// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const {chromium}=require('playwright-core');
const {pathToFileURL}=require('node:url');
const {resolve}=require('node:path');
const assert=require('node:assert/strict');
const url=pathToFileURL(resolve(process.argv[2] || 'site/index.html')).href;
async function check(browser,width) {
  const page=await browser.newPage({viewport:{width,height:width>900?900:760},reducedMotion:'reduce',acceptDownloads:false});
  const errors=[],focusLoss=[];
  page.setDefaultTimeout(3000);
  page.on('pageerror',e=>errors.push(e.message));
  await page.route(/^https?:/,r=>{errors.push(r.request().url());return r.abort()});
  const press=key=>page.keyboard.press(key);
  const el=s=>page.locator(s);
  const focused=s=>page.evaluate(css=>document.activeElement.matches(css),s);
  const seek=async (selector,reverse=false)=>{
    for(let i=0;i<40;i++){
      if(await focused(selector))return;
      await press(reverse?'Shift+Tab':'Tab');
    }
    throw new Error('Unable to reach '+selector+' via keyboard');
  };
  async function settled(action) {
    await el('#approveDesk:enabled').waitFor();
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
    if(await focused('body'))focusLoss.push(action);
  }
  const open=async index=>{
    await el('#evidence[open]').waitFor();
    assert.equal(await focused('#checkpointTitle'),true);
    assert.equal(await el('#checkpointIndex').textContent(),'Checkpoint '+index+' / 3');
    assert.equal(await el('#backStep').isDisabled(),index===1);
    assert.equal(await el('#nextStep').isDisabled(),index===3);
    assert.equal(await el('#fields dd').count(),14);
    assert.equal(await el('#evidence').evaluate(e=>e.scrollWidth<=e.clientWidth),true);
  };
  try{
    await page.goto(url);
    await el('#chainStatus[data-state=ok]').waitFor();
    if(await el('#sections').isVisible()){
      await seek('#sections');await press('Enter');await press('Tab');
      assert(await focused('#navigation a:first-child'));
      await press('Escape');assert(await focused('#sections'));
      assert(!(await el('#navigation').isVisible()));
    }
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
    assert.deepEqual(await page.locator('#run,#review,#history').evaluateAll(nodes=>nodes.map(n=>n.id)),
                     ['run','review','history']);
    const workspaceLink='.hero a.secondary[href="#review"]';
    await seek(workspaceLink);
    await seek('#runSteps button:first-child');
    await page.waitForFunction(()=>document.getElementById('runNote').textContent.includes('78 bytes match'));
    assert.match(await el('#runNote').textContent(),/78 bytes match/);
    await press('Enter');
    assert.equal(await el('#runVerdict').textContent(),'CONTESTED');
    await press('Tab');await press('Enter');
    assert.equal(await el('#runVerdict').textContent(),'Blocked');
    await press('Tab');await press('Enter');
    assert.match(await el('#runBytes').textContent(),/const Cells = Rows \* Columns/);
    await press('Tab');await press('Enter');
    assert.equal(await el('#runVerdict').textContent(),'Restored');
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
    // Return to the hero to verify that the direct link skips the recording.
    await seek(workspaceLink,true);await press('Enter');
    await page.waitForFunction(()=>location.hash==='#review');
    await press('Tab');assert(await focused('#resetDesk'));
    await seek('#requests button:nth-of-type(2)');await press('Space');
    await settled('request');
    assert.equal(await el('#fileCount').textContent(),'1 of 4 to move');
    await seek('#fileRows button:nth-of-type(3)');await press('Enter');
    const draft=el('#textDraft'),original=await draft.inputValue();
    await seek('#textDraft'); await press('Control+End');await press('x');
    await el('#approveDesk:disabled').waitFor();
    await page.waitForFunction(()=>[...document.querySelectorAll('#fileRows code')].every(row=>/^[0-9a-f]{8}$/.test(row.textContent)));
    assert(await el('#approveDesk').isDisabled());
    assert.equal(await el('#fileCount').textContent(),'0 of 4 to move');
    await press('Backspace');await settled('recalculate');
    await seek('#approveDesk');await press('Enter');await settled('approve');
    assert.equal(await el('#fileCount').textContent(),'1 of 4 moved');
    await seek('#textDraft',true);await press('Control+End');await press('a');await settled('draft');
    await seek('#approveDesk');await press('Enter');
    assert.match(await el('#deskStatus').textContent(),/Restore blocked/);
    assert.equal(await draft.inputValue(),original+'a');
    await seek('#undoEdit',true);await press('Space');await settled('undo');
    assert.equal(await draft.inputValue(),original);
    await seek('#approveDesk');await press('Enter');await settled('restore');
    assert.match(await el('#deskStatus').textContent(),/Restored/);
    assert.equal(await draft.inputValue(),original);
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
    await seek('.sequence button:first-of-type');
    await press('End');assert(await focused('.sequence button:last-of-type'));
    await press('Home');await press('ArrowRight');assert(await focused('.sequence button:nth-of-type(2)'));
    await press('Enter');await open(2);
    await press('ArrowRight');await open(3);
    await seek('#backStep');await press('Enter');await open(2);
    await press('ArrowLeft');await open(1);
    await seek('#nextStep');await press('Space');await open(2);
    await press('Escape');await el('#evidence').waitFor({state:'hidden'});
    assert(await focused('.sequence button:nth-of-type(2)'));
    await press('ArrowLeft');await press('Space');await open(1);
    await seek('#dismiss',true);await press('Enter');await el('#evidence').waitFor({state:'hidden'});
    assert(await focused('.sequence button:first-of-type'));
    await seek('#traceDigest');
    for(const on of [true,false]){
      assert(await focused('#traceDigest'));
      await press(on?'Enter':'Space');
      await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
      assert.equal(await el('#traceDigest').getAttribute('aria-expanded'),String(on));
      assert.equal(await el('#matchText').isVisible(),on);
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
    }
    assert.deepEqual(errors,[]);
    return {width,workflow:true,focusLoss};
  }finally{await page.close()}
}
(async()=>{
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
  try{
    const results=[];
    for(const width of [1440,390,320,768])results.push(await check(browser,width));
    console.log(JSON.stringify({version:browser.version(),results}));
    if(results.some(r=>r.focusLoss.length))process.exitCode=2;
  }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
