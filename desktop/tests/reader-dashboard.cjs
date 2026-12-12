// SPDX-License-Identifier: MIT
// Real desktop code, synthetic windows and signed report shapes. No system
// input, user profiles, native windows, external requests or model.
'use strict'
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),url='https://swarm.test/'
async function check(browser,width,height,light){
 const p=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 p.setDefaultTimeout(4500)
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
  const u=r.request().url(),f=u.slice(url.length)
  if(!u.startsWith(url)||!/^[-.a-z]+\.(css|js|html)$/.test(f)){errors.push(u);return r.abort()}
  return r.fulfill({path:path.join(ui,f)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  const d={id:'Display 2',x:-1280,y:-168,width:1280,height:800,dpi:96,primary:false}
  const windows=['Calculator','Paint','Word','Notepad'].map((app,i)=>({app,id:String(i+1).repeat(32),title:['','Layout','Project brief','Notes'][i]}))
  const anchor=(count,run)=>({v:1,run,count,nonce:'a'.repeat(64),final_hash:'b'.repeat(64),public_key:light?'c'.repeat(64):'04'+'c'.repeat(128)})
  const run='3'.repeat(32),approval='9'.repeat(64)
  let stream,plan
  window.calls=[]
  window.__TAURI__={event:{listen:async(name,f)=>{if(name==='parallel-step')stream=f;return ()=>{}}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',can_gpu:false,vulkan:false,threads:4,ram_mib:8192,free_mib:4096,adapters:[],recommend_4b:false}
   if(cmd==='displays')return [d]
   if(cmd==='office_status')return {word:'missing',excel:'missing'}
   if(cmd==='notepad_status')return {notepad:'missing'}
   calls.push([cmd,args])
   if(cmd==='halt')return
   if(cmd==='access_list')return {windows,anchor:anchor(2,'1'.repeat(32))}
   if(cmd==='parallel_preview'){
    plan={run,approval,overlay:args.overlay,windows:args.targets.map(id=>windows.find(w=>w.id===id)),expires_utc_ms:Date.now()+80000}
    return plan
   }
   if(cmd==='parallel_run'){
    const emit=(slot,stage,elapsed_ms,key=run)=>stream({payload:{run:key,slot,stage,elapsed_ms}})
    window.emit=emit
    for(const i of [0,1,2,3])emit(i,'starting',i*19+1)
    emit(3,'unavailable',190)
    emit(0,'observed',820)
    emit(0,'starting',5)
    emit(2,'observed',6)
    emit(1,'observed',555,'f'.repeat(32))
    await new Promise(resolve=>window.doneReaders=resolve)
    const lanes=plan.windows.map((_,slot)=>{
     const controls=[{label:'Ruler',role:'CheckBox',state:slot?'on':'off'},{label:'Zoom',role:'Button',state:'ready'}]
     const markers=plan.overlay?[{index:1,x:-1280+slot*400,y:-168+slot*180,elapsed_ms:200},{index:0,x:-1070+slot*400,y:34+slot*153,elapsed_ms:630}]:[]
     return {slot,scan:slot===3?null:{start_us:slot*50000,end_us:slot*50000+120000,markers,controls}}
    })
    return {approval,anchor:anchor(3+lanes.length,run),timeline:{version:1,lanes,max_pair_overlap_us:70000}}
   }
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const id=x=>p.locator('#'+x),idle=()=>p.waitForFunction(()=>!busy&&!scanning&&!readingDisplays)
 const capture=async phase=>{
  if(!process.env.READER_SHOTS||![390,840,1330].includes(width)||light!==(width===390))return
  const folder=path.resolve(ui,'../../work/reader-ux')
  fs.mkdirSync(folder,{recursive:true})
  await p.screenshot({path:path.join(folder,'after-'+width+'-'+phase+'.png')})
 }
 try{
  await p.goto(url+'index.html');await idle()
  await p.evaluate(()=>openAccess({compare:true}));await idle()
  await id('findWindows').click();await idle()
  const picker=id('parallelPicker'),report=id('readerResult')
  assert(await picker.evaluate(el=>el.open))
  for(const box of await id('readerChoices').locator('input').all())await box.check()
  await id('readerMarkers').check()
  await id('readerReview').click();await idle()
  await picker.locator('.readerCard').evaluate(e=>e.scrollIntoView({block:'start'}))
  await capture('review')
  await id('readerContinue').click()
  await p.waitForFunction(()=>window.doneReaders)
  await capture('running')
  const live=picker.locator('.readerCard'),lines=live.locator('.readerIdentity')
  assert(await id('stop').isVisible())
  assert.match(await live.innerText(),/2 of 4 readers returned/)
  assert.match(await id('pcResult').textContent(),/2 of 4 readers returned/)
  assert.match(await lines.nth(0).textContent(),/Reader 1 · Calculator.*Read returned · \+820 ms/)
  assert.match(await lines.nth(1).textContent(),/Reader 2 · Paint.*Starting · \+20 ms/)
  assert.match(await lines.nth(2).textContent(),/Reader 3 · Word.*Starting · \+39 ms/)
  assert.match(await lines.nth(3).textContent(),/Reader 4 · Notepad.*Unavailable · \+190 ms/)
  assert.doesNotMatch(await live.innerText(),/verified|read complete/i)
  assert(await live.evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  assert(!await report.isVisible())
  await p.evaluate(()=>{emit(1,'observed',820);emit(3,'observed',990);emit(2,'observed',990)})
  assert.match(await live.innerText(),/Checking the report/)
  assert.match(await lines.nth(3).textContent(),/Unavailable/)
  assert(!await report.isVisible())
  await p.evaluate(()=>doneReaders());await idle()
  await report.waitFor()
  await report.evaluate(e=>e.scrollIntoView({block:'start'}))
  await capture('report')
  assert.match(await report.textContent(),/3 of 4 windows read.*Verified read-only report.*70 ms/)
  assert.match(await report.textContent(),/No clicks/)
  assert.equal(await report.locator('.readerReport').count(),4)
  assert.equal(await report.locator('.readerBoard i').count(),6)
  assert.equal(await report.locator('img,svg,canvas').count(),0)
  const status=report.locator('.readerSelected'),moves=report.locator('.readerStops button')
  assert.match(await status.textContent(),/Reader 1 · Calculator.*Zoom.*-1280, -168.*200 ms/)
  const point=async()=>report.locator('.readerBoard').evaluate(el=>{
   const b=el.getBoundingClientRect(),m=el.querySelector('.readerPin').getBoundingClientRect()
   return [Math.round((m.x+m.width/2-b.x)*1280/b.width-1280),Math.round((m.y+m.height/2-b.y)*800/b.height-168)]
  })
  assert.deepEqual(await point(),[-1280,-168])
  await moves.first().press('End')
  assert.deepEqual(await point(),[-270,340])
  assert.match(await status.textContent(),/Reader 3 · Word.*Ruler.*630 ms/)
  await p.keyboard.press('ArrowLeft')
  assert.deepEqual(await point(),[-480,192])
  await p.keyboard.press('Home')
  assert.equal(await moves.first().getAttribute('aria-pressed'),'true')
  await moves.nth(2).click()
  assert.match(await status.textContent(),/Reader 2 · Paint.*Zoom/)
  assert(await report.evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  assert(await report.locator('.readerBoard').evaluate(el=>!el.getAnimations({subtree:true}).length))
  await p.evaluate(()=>emit(0,'starting',9000))
  assert.match(await status.textContent(),/Reader 2 · Paint/)
  assert.deepEqual(await p.evaluate(()=>calls.map(([name])=>name)),['access_list','parallel_preview','parallel_run'])
  // An interrupted post-approval run cannot replace a previously reviewed result.
  await id('findWindows').click();await idle()
  assert(!await report.isVisible())
  if(!await picker.evaluate(el=>el.open))await picker.locator('summary').first().click()
  for(const box of await id('readerChoices').locator('input').all())await box.check()
  await id('readerReview').click();await idle()
  await p.evaluate(()=>window.doneReaders=null)
  await id('readerContinue').click();await p.waitForFunction(()=>window.doneReaders)
  await id('stop').click()
  await p.evaluate(()=>{emit(1,'observed',2000);doneReaders()});await idle()
  assert(!await report.isVisible())
  assert.equal(await report.locator('button').count(),0)
  assert.equal(await p.evaluate(()=>calls.at(-1)[0]),'halt')
  assert.deepEqual(errors,[])
  console.log('PASS Windows reader dashboard',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
