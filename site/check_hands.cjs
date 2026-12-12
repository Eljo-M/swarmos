// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj and Frensis
'use strict';
const {chromium}=require('playwright-core');
const {resolve}=require('node:path');
const assert=require('node:assert/strict');

async function test(browser,width,height,reduced,dpr){
  const page=await browser.newPage({viewport:{width,height},deviceScaleFactor:dpr,
    offline:true,serviceWorkers:'block',reducedMotion:reduced?'reduce':'no-preference'});
  const errors=[];
  page.setDefaultTimeout(5000);
  page.on('pageerror',e=>errors.push(e.message));
  await page.setContent(`<!doctype html>
    <style>body{margin:0;overflow:hidden;background:#050915;height:100svh}
    canvas{position:absolute;inset:0;width:100%;height:100%;pointer-events:none}
    button{position:absolute;top:0;right:0}</style>
    <body tabindex=0><canvas id="hand"></canvas><canvas id="threads"></canvas><button>Control</button>`);
  for(const file of ['hand-data.js','hand-stage.js','filaments.js']){
    await page.addScriptTag({path:resolve(__dirname,file)});
  }
  await page.evaluate(()=>{
    window.b=document.body;
    window.hits=[];window.tips=[];
    window.light=SwarmLight(threads);window.strokes=0;
    const ctx=threads.getContext('2d'),stroke=ctx.stroke.bind(ctx);
    ctx.stroke=(...args)=>{strokes++;return stroke(...args)};
    window.gl=hand.getContext('webgl2',{alpha:true,depth:true,antialias:true});
    if(!gl)throw Error('These rendering tests require a browser with WebGL2.');
    window.stage=SwarmHands(hand,{surface:b,
      onHit:t=>{hits.push(t);light.hit(t)},
      onTips:t=>{tips.push(t);light.setTips(t)}
    });
    // Sum the *painted* filament luminosity on each side, including alpha.
    window.energy=()=>{
      const {width:w,height:h}=threads,sum=[0,0];
      const pixels=threads.getContext('2d').getImageData(0,0,w,h).data;
      for(let i=0;i<pixels.length;i+=4){
        const side=(i/4)%w<w/2?0:1;
        sum[side]+=pixels[i+2]*pixels[i+3]/65025;
      }
      return sum;
    };
    light.setProgress(1);stage.setProgress(1);
  });
  await page.waitForFunction(()=>tips.length);
  // Require six unchanged frames, not a fixed wall clock duration, on slow GPUs.
  await page.waitForFunction(()=>{
    if(window.lastCount===tips.length)window.settled++;
    else {window.lastCount=tips.length;window.settled=0}
    return window.settled>=6;
  });
  const tip=await page.evaluate(()=>tips.at(-1)),idle=await page.evaluate(()=>tips.length);
  const rest=await page.evaluate(()=>energy()),strokes=await page.evaluate(()=>window.strokes);
  assert(rest.every(v=>v>1),'Both fingertips should have a visible filament');
  await page.waitForTimeout(120);
  assert.equal(idle,await page.evaluate(()=>tips.length),'Idle hands should stop repainting');
  assert.equal(await page.evaluate(()=>window.strokes),strokes,'Idle light continued moving');
  for(const side of ['left','right']){
    const [x,y]=tip[side];
    assert(x>0&&x<1&&y>0&&y<1,'Missing on-screen fingertip');
    const distance=Math.hypot(width*(x-.5),height*(y-.5));
    assert(distance>Math.min(.18*width,.27*height),'Finger covers the central symbol');
    const unit=Math.min(.00207*width,.00345*height),sign=side==='left'?1:-1;
    const pan=Math.min(.91,Math.atan2(height*.695,width))+(side==='left'?-.017:.028);
    const mx=width*x-sign*unit*45*Math.cos(pan),my=height*y+sign*unit*45*Math.sin(pan);
    await page.mouse.move(mx,my);
    await page.waitForFunction(side=>hits.at(-1)?.side===side&&b.style.cursor==='none',side);
    const i=side==='left'?0:1;
    await page.waitForFunction(({i,rest})=>energy()[i]>rest[i]*1.4,{i,rest});
    const h=await page.evaluate(()=>hits.at(-1));
    assert(h&&h.side===side);
    if(reduced)assert(Math.hypot(h.tipX-x,h.tipY-y)<.00001,'Reduced motion shifted a finger');
    else assert(Math.hypot(h.tipX-x,h.tipY-y)>.0001,'Expected the finger to bend');
    await page.mouse.move(width/2,height/2);
    await page.waitForFunction(()=>!hits.at(-1)&&!b.style.cursor);
    await page.mouse.move(mx,my);
    await page.waitForFunction(()=>!!hits.at(-1));
    await page.mouse.move(width-8,5);
    await page.waitForFunction(()=>!hits.at(-1)&&!b.style.cursor);
  }
  if(width===1280){
    // An empty gap between index and middle lies inside the hand bounding box.
    await page.mouse.move(283,518);
    await page.waitForTimeout(120);
    assert.equal(await page.evaluate(()=>b.style.cursor),'');
    await page.mouse.move(87,583);
    await page.waitForFunction(()=>b.style.cursor==='none');
    const supported=await page.evaluate(()=>{
      const loss=gl.getExtension('WEBGL_lose_context');
      if(loss)loss.loseContext();
      return !!loss;
    });
    if(supported){
      await page.waitForFunction(()=>!b.style.cursor&&!hits.at(-1));
      // Test restoration using a fresh independent page in the next case.
      await page.evaluate(()=>{stage.destroy();light.destroy()});
      assert.deepEqual(errors,[]);
      await page.close();return;
    }
  }
  await page.evaluate(()=>b.focus());
  for(const [key,side] of [['ArrowRight','right'],['ArrowLeft','left']]){
    await page.keyboard.press(key);
    await page.waitForFunction(side=>hits.at(-1)?.side===side&&!b.style.cursor,side);
  }
  await page.keyboard.press('Escape');
  await page.waitForFunction(()=>!hits.at(-1)&&!b.style.cursor);
  await page.evaluate(()=>{stage.setPaused(true);light.setPaused(true)});
  await page.keyboard.press('ArrowLeft');
  assert.equal(await page.evaluate(()=>hits.at(-1)),null);
  await page.evaluate(()=>{
    stage.setPaused(false);light.setPaused(false);stage.setProgress(0);light.setProgress(0);
    stage.destroy();light.destroy();
  });
  assert.deepEqual(await page.evaluate(()=>energy()),[0,0]);
  assert.equal(await page.evaluate(()=>b.style.cursor),'');
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,
    chromiumSandbox:true,args:['--disable-background-networking']});
  try{
    for(const args of [[1280,720,false,1],[1440,900,false,1],[390,844,true,2],[320,600,false,1],
      [1920,800,false,1],[1024,768,false,1],[800,600,true,1],[1680,430,false,1]]){
      await test(browser,...args);
      console.log('OK',args[0]+'×'+args[1],args[2]?'reduced':'animated','DPR',args[3]);
    }
  }finally{await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
