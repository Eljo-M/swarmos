// SPDX-License-Identifier: MIT
// Standalone synthetic WebView fixture. No model, real browser checks,
// external network, user windows or workspace files are accessed.
'use strict'
const path=require('node:path'),fs=require('node:fs'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),origin='https://swarm.test/'
async function check(browser,width,height,light){
 const p=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 p.setDefaultTimeout(3200)
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
  const url=r.request().url(),file=url.slice(origin.length)
  if(url===origin)return r.fulfill({contentType:'text/html',body:'<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src \'self\'; img-src data:; style-src \'self\' \'unsafe-inline\'"><link rel="stylesheet" href="app.css"><link rel="stylesheet" href="lab-replay.css"></head><body><main id="controls"></main><script src="shell.js"></script><script src="lab-replay.js"></script></body></html>'})
  if(url===origin+'shell.js'){
   const shared=fs.readFileSync(path.join(ui,'app.js'),'utf8').split('const icons=')[0]
   assert(shared.includes('function receiptFields'))
   return r.fulfill({contentType:'text/javascript',body:shared})
  }
  if(!url.startsWith(origin)||!['app.css','lab-replay.css','lab-replay.js'].includes(file)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(()=>{
  window.calls=[]
  window.__TAURI__={core:{invoke:async(cmd,args)=>{
   calls.push([cmd,args])
   if(cmd!=='lab_replay')throw Error('Unexpected IPC')
   if(window.hold)await new Promise(resolve=>window.resume=resolve)
   if(window.fail)throw Error('PRIVATE ERROR')
   return structuredClone(window.record)
  }}}
 })
 try{
  await p.goto(origin)
  await p.evaluate(light=>{
   document.documentElement.classList.toggle('light',light)
   const sha='a'.repeat(64),token='c'.repeat(32)
   function png(width,height){
    const c=document.createElement('canvas');c.width=width;c.height=height
    const g=c.getContext('2d')
    g.fillStyle='#f0f3f9';g.fillRect(0,0,width,height)
    g.fillStyle='#182868';g.font='20px sans-serif';g.fillText('Synthetic check',20,80)
    return c.toDataURL('image/png').split(',')[1]
   }
   const seats=[[1100,720],[390,780]].map(([width,height],slot)=>{
    const image=png(width,height)
    const events=[
     {step:0,id:'add',op:'click',ok:true,box:[0,0,105,36],point:[7,4],elapsed_ms:15,image},
     {step:1,id:'total',op:'text',ok:true,box:[30,49,64,32],point:null,elapsed_ms:515,image},
     {step:2,id:'save',op:'click',ok:true,box:[width-90,height-32,90,32],point:slot?null:[width-1,height-2],elapsed_ms:515,image},
     {step:3,id:'final',op:'value',ok:!slot,box:slot?null:[34,50,72,30],point:null,elapsed_ms:1700,image:null}
    ]
    return {slot,width,height,elapsed_ms:2000+slot*30,events}
   })
   const anchor={v:1,nonce:sha,final_hash:'b'.repeat(64),public_key:light?sha:'04'+sha+sha,count:12,run:token}
   const fields={anchor,plan_hash:sha,draft_hash:sha,policy:sha}
   window.record={...fields,version:1,seats}
   window.original=structuredClone(record)
   window.report=structuredClone({...fields,replay_version:1,seats:seats.map(({events,...s})=>({...s,results:events.map(({op,id,ok,box})=>({op,id,ok,box}))}))})
   labReplay(controls,{...report,replay_version:undefined})
   labReplay(controls,report)
  },light)
  const open=p.locator('.labReplayOpen'),d=p.locator('.labReplay')
  const seats=d.locator('.lrSeat'),desktop=seats.first(),mobile=seats.last()
  const action=(name)=>d.getByRole('button',{name,exact:true})
  const seek=async(seat,n)=>seat.locator('.lrList button').nth(n-1).press('Enter')
  const selected=seat=>seat.locator('[aria-current=step]').textContent()
  const fits=async()=>assert(await d.evaluate(n=>n.scrollWidth<=n.clientWidth+1))
  const tip=async(seat,expected)=>{
   const data=await seat.evaluate(s=>{
    const mark=s.querySelector('.lrStill'),arrow=mark.querySelector('svg'),img=mark.querySelector('img')
    const m=img.getBoundingClientRect(),tip=arrow.getScreenCTM()
    return [Math.round((tip.e-m.x)*img.naturalWidth/m.width),Math.round((tip.f-m.y)*img.naturalHeight/m.height),arrow.getAnimations().length]
   })
   assert.deepEqual(data,[...expected,0])
  }
  const shut=async()=>{
   await p.keyboard.press('Escape');await d.waitFor({state:'detached'})
   assert(await open.evaluate(n=>n===document.activeElement))
  }
  assert.equal(await open.count(),1)
  assert.equal(await p.evaluate(()=>calls.length),0)
  await open.press('Enter')
  await d.locator('.lrPair').waitFor()
  assert.equal(await action('Desktop previous step').innerText(),'‹')
  assert.match(await desktop.locator('.lrHead').textContent(),/1100 × 720/)
  assert.deepEqual(await p.evaluate(()=>calls),[['lab_replay',{run:'c'.repeat(32)}]])
  assert.match(await d.locator('.lrNote').textContent(),/screenshots precede.*separately/i)
  await fits()
  assert.equal(await d.locator('svg').count(),2)
  await tip(desktop,[7,4]);await tip(mobile,[7,4])
  await action('Desktop next step').click()
  assert.equal(await desktop.locator('svg').count(),0)
  assert.match(await desktop.locator('.lrInfo').textContent(),/Check text #total/)
  await seek(desktop,3)
  await tip(desktop,[1099,718])
  assert.equal(await selected(mobile),'1')
  await seek(mobile,3)
  assert.equal(await mobile.locator('svg').count(),0)
  assert.match(await mobile.locator('.lrInfo').textContent(),/No click point recorded/)
  await p.keyboard.press('End')
  assert.equal(await mobile.locator('img,svg,.lrBox').count(),0)
  assert.match(await mobile.locator('.lrInfo').textContent(),/Failed.*No target bounds/)
  await p.keyboard.press('Home')
  assert.equal(await selected(mobile),'1')
  await seek(desktop,1)
  await desktop.locator('select').selectOption('3')
  await mobile.locator('select').selectOption('2')
  assert.equal(await mobile.locator('select').inputValue(),'2')
  await action('Desktop play').click()
  await p.waitForFunction(()=>document.querySelector('.lrSeat time').textContent==='+515 ms')
  await action('Desktop pause').click()
  assert.equal(await selected(desktop),'3')
  assert.equal(await selected(mobile),'1')
  await action('Desktop play').click()
  await action('Desktop replay').waitFor()
  assert.equal(await selected(desktop),'4')
  assert.equal(await desktop.locator('img,svg').count(),0)
  await fits()
  await action('Mobile play').click()
  await shut()
  assert.equal(await p.evaluate(()=>calls.length),1)
  await p.evaluate(()=>window.hold=true)
  await open.click();await p.waitForFunction(()=>!!window.resume);await shut()
  await p.evaluate(()=>{hold=false;resume()})
  assert.equal(await d.count(),0)
  await p.evaluate(()=>window.fail=true)
  await open.click()
  await d.getByText(/Unable to verify/).waitFor()
  assert.doesNotMatch(await d.innerText(),/PRIVATE ERROR/)
  await shut()
  await p.evaluate(()=>window.fail=false)
  if(width===840){
   const cases=await p.evaluate(async()=>{
    const faults=[
     r=>r.version=2,r=>r.plan_hash='c'.repeat(64),r=>r.draft_hash='0'.repeat(64),r=>r.policy='a',
     r=>r.anchor.public_key='0'.repeat(64),r=>r.anchor.nonce='0'.repeat(64),r=>r.anchor.count++,
     r=>r.anchor.final_hash='d'.repeat(64),r=>r.anchor.run='1'.repeat(32),r=>r.seats.reverse(),
     (_,s)=>s.elapsed_ms--,(_,s)=>s.events.pop(),(_,s,e)=>e[0].step=1,
     (_,s,e)=>e[1].elapsed_ms=-1,(_,s,e)=>e[2].elapsed_ms=501,(_,s,e)=>e[3].elapsed_ms=2200,
     (_,s,e)=>e[0].op='fill',(_,s,e)=>e[1].id='<img src=x>',(_,s,e)=>e[0].box=[0,0,2,2],
     (_,s,e)=>e[0].point=[105,30],(_,s,e)=>e[1].point=[32,50],(_,s,e)=>e[0].point=[2.2,5],
     (_,s,e)=>e[0].image='https://example.test/frame.png',(_,s,e)=>e[1].image='a'.repeat(131073),
     (r,s,e)=>e[0].image=r.seats[1].events[0].image,(_,s,e)=>e[0].image=btoa('<svg></svg>'),
     (_,s,e)=>e[0].image=btoa(atob(e[0].image).replace('IDAT','acTL')),
     (r,s,e)=>r.seats[1].events[3].image=e[0].image
    ]
    for(const [i,f] of faults.entries()){
     window.record=structuredClone(original)
     const s=record.seats[0]
     f(record,s,s.events)
     document.querySelector('.labReplayOpen').click()
     const d=document.querySelector('.labReplay')
     for(let k=0;k<30&&d.textContent.includes('Checking');k++)await new Promise(r=>setTimeout(r,10))
     if(!d.textContent.includes('Unable to verify')||d.querySelector('img,svg,.lrPair'))throw Error('Accepted invalid case '+i)
     d.close();d.remove()
    }
    return faults.length
   })
   assert(cases>=25)
  }
  assert.deepEqual(errors,[])
  console.log('PASS Lab replay · separate clocks, exact tip pixels, no invented frames, receipt guards',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
