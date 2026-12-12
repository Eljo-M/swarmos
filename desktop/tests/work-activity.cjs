// SPDX-License-Identifier: MIT
// Observe real UI behavior against an offline, synthetic Tauri event stream.
'use strict'
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,require('node:path').dirname(require('node:path').dirname(process.execPath))]}))
const path=require('node:path'),assert=require('node:assert/strict')
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'
async function check(browser,width,height,light){
 const p=await browser.newPage({offline:true,serviceWorkers:'block',viewport:{width,height},reducedMotion:light?'reduce':'no-preference'})
 p.setDefaultTimeout(5000)
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
  const url=r.request().url(),file=url.slice(base.length)
  if(!url.startsWith(base)||!/^[-.a-z]+\.(js|html|css)$/.test(file)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  const listeners={},model={id:'fixture',provider:'Bundled',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',bytes:411000000,parts:1}
  const jobs=[{role:'Writer',tool:'report',task:'Prepare a short report',after:null},
   {role:'Writer',tool:'mail',task:'Write an invitation draft',after:null},
   {role:'Editor',tool:'checklist',task:'List keys from report',after:0}]
  let sequence=0,plan
  window.calls=[]
  window.emit=(slot,stage,extra={})=>listeners['work-step']({payload:{plan_hash:plan?.plan_hash,slot,stage,message:'SECRET <img src=x>',...extra}})
  window.__TAURI__={event:{listen:async(k,fn)=>{listeners[k]=fn;return ()=>delete listeners[k]}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [model]
   if(['online_saved','displays'].includes(cmd))return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
   calls.push(cmd)
   if(cmd==='work_plan')return {jobs,note:'Test'}
   if(cmd==='work_preview'){
    const n=String(++sequence)
    plan={jobs:args.jobs,files:['Notes.md','Draft.eml','List.md'],model_label:'Fixture',plan_hash:n.padStart(64,'0'),folder:'work-'+n.padStart(32,'0')}
    return plan
   }
   if(cmd==='work_run'&&args.approval===plan.plan_hash){
    return new Promise(resolve=>{window.finish=flaw=>{
     window.finish=null
     const anchor={v:1,count:11,nonce:'4'.repeat(64),public_key:light?'04'+'e'.repeat(128):'b'.repeat(64),final_hash:'f'.repeat(64),run:plan.folder.slice(5)}
     const data={plan_hash:args.approval,folder:plan.folder,anchor,message:'Check the draft',complete:flaw!=='stop',issues:[],
       results:jobs.map(({role,tool},slot)=>({slot,role,tool,text:'PRIVATE DRAFT '+slot,file:plan.files[slot],hash:'e'.repeat(64)}))}
     if(flaw==='stop')data.results.splice(1)
     if(flaw==='swap')data.plan_hash='0'.repeat(64)
     if(flaw==='slot')data.results[0].slot=1
     if(flaw==='hash')data.results[2].hash='wrong'
     if(flaw==='key')data.anchor.public_key='3'.repeat(60)
     resolve(data)
    }})
   }
   if(['halt','new_thread'].includes(cmd))return
   throw Error('Unexpected request '+cmd)
  }}}
 },light)
 try{
  const id=x=>p.locator('#'+x),click=x=>id(x).click(),idle=()=>p.waitForFunction(()=>!busy&&!scanning)
  const rows=p.locator('.laneProgress'),log=p.locator('.waHistory'),trace=id('workFollowing')
  const start=async()=>{
   await click('workPreview');await click('workRun');await p.waitForFunction(()=>!!window.finish)
   assert.equal(await rows.count(),3)
   assert.match(await trace.textContent(),/Waiting for the first update/)
  }
  const finish=async problem=>{await p.evaluate(problem=>finish(problem),problem);await idle()}
  await p.goto(base+'index.html');await idle()
  await id('prompt').fill('Prepare a report, an invitation and a checklist.')
  await click('planWork');await idle();await start()
  await p.evaluate(()=>{
   emit(0,'verified',{plan_hash:null});emit(0,'working',{plan_hash:'1'})
   emit(0,'working',{message:4});emit('0','verified');emit(4,'verified')
   emit(0,'invalid');emit(0,'working',{plan_hash:'c'.repeat(64)})
  })
  assert.equal(await rows.first().getAttribute('data-observed'),null)
  await p.evaluate(()=>{emit(0,'waiting');emit(0,'working');emit(0,'waiting');emit(0,'working');emit(2,'waiting')})
  assert.match(await trace.textContent(),/Queued \+\d+ ms.*Started/)
  assert.equal((await trace.textContent()).split('Started').length,2)
  assert.equal(await rows.first().getAttribute('data-observed'),'working')
  assert.equal(await trace.locator('.waTrack').innerText(),'Working')
  assert.match(await trace.textContent(),/Fixture/)
  assert.doesNotMatch(await id('workDelivery').textContent(),/SECRET/)
  assert.equal(await rows.first().evaluate(e=>getComputedStyle(document.querySelector('.waTrack'),'::before').transitionDuration=== '0s'),light)
  await rows.nth(1).click()
  await click('activityToggle')
  assert.match(await id('activitySelected').textContent(),/2 · Writer/)
  await p.keyboard.press('End')
  assert.match(await trace.textContent(),/3 · Editor.*After task 1.*receives draft/)
  assert.equal(await trace.locator('.waTrack').innerText(),'Queued')
  await click('activityClose')
  await rows.last().press('Home')
  assert.equal(await rows.first().getAttribute('aria-pressed'),'true')
  await rows.first().press('ArrowDown')
  assert.equal(await rows.nth(1).getAttribute('aria-pressed'),'true')
  await p.evaluate(()=>{emit(0,'verified');emit(0,'failed');emit(1,'working')})
  assert.equal(await rows.first().getAttribute('data-observed'),'verified')
  await p.keyboard.press('Escape')
  await p.evaluate(()=>{emit(1,'verified');emit(2,'working')})
  assert.equal(await rows.nth(1).getAttribute('data-observed'),'working')
  await finish('stop')
  assert.equal(await log.count(),1)
  assert.match(await log.first().textContent(),/unsigned.*Stop was requested/)
  assert.doesNotMatch(await log.first().textContent(),/SECRET|PRIVATE|Write an invitation/)
  assert.equal(await rows.nth(1).getAttribute('aria-pressed'),'true')
  await click('workEdit');await start()
  assert.ok(await rows.first().evaluate(b=>{
   const view=b.parentElement.getBoundingClientRect(),target=b.getBoundingClientRect()
   return target.left>=view.left-1&&target.right<=view.right+1
  }),'new run starts with a hidden selected agent')
  await p.evaluate(()=>emit(0,'verified',{plan_hash:'1'.padStart(64,'0')}))
  assert.equal(await rows.first().getAttribute('data-observed'),null)
  await p.evaluate(()=>emit(1,'working'))
  await finish('ok')
  assert.equal(await log.count(),2)
  assert.match(await log.first().textContent(),/No progress updates captured/)
  assert.doesNotMatch(await log.first().textContent(),/PRIVATE|SECRET|Stop was requested/)
  await click('workReceipt')
  await log.first().locator('summary').click()
  assert.equal(await log.first().locator('.waRecord').count(),3)
  assert.ok(await log.first().evaluate(n=>n.scrollWidth<=n.clientWidth+1))
  await p.locator('[data-tab="work"]').click()
  for(const tamper of ['slot','swap','hash','key']){
   await click('workEdit');await start()
   await p.evaluate(()=>emit(0,'working'))
   await finish(tamper)
   assert.equal(await log.count(),2)
   assert.equal(await id('workReceipt').isVisible(),false)
   assert.equal(await id('workOpen').isVisible(),false)
   assert.match(await id('workStatus').innerText(),/Unconfirmed/)
   assert.doesNotMatch(await id('artifactText').textContent(),/PRIVATE/)
  }
  p.once('dialog',d=>d.accept())
  await p.keyboard.press('Control+n')
  await p.waitForFunction(()=>current==='chat'&&!busy)
  assert.equal(await log.count(),0)
  assert.equal(await trace.count(),0)
  assert.equal(await p.locator('#chatProof>details').count(),2)
  assert.equal(await p.evaluate(()=>calls.filter(x=>x==='halt').length),1)
  assert.deepEqual(errors,[])
  console.log('PASS Work follow, old plans, partial results, integrity and account-free reset',width,height,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
