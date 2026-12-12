// SPDX-License-Identifier: MIT
// node desktop/tests/research_export.cjs. All data, writes and IPC simulated,
// no model, file exports, clipboard, Office automation or network traffic.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,serviceWorkers:'block',reducedMotion:'reduce'})
 p.setDefaultTimeout(4000)
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',route=>{
  const url=route.request().url(),file=url.slice(base.length)
  if(!url.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){
   errors.push(url)
   return route.abort()
  }
  return route.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[];window.subscriptions=0
  const run='1'.repeat(32),saved='2'.repeat(32),sha='a'.repeat(64),hash='b'.repeat(64)
  const anchor={run,v:1,nonce:sha,public_key:light?'04'+sha+sha:sha,final_hash:sha,count:5}
  const topic='Distributed systems'
  let step
  window.__TAURI__={event:{listen:async(type,fn)=>{
   if(type!=='research-export-step')return ()=>{}
   subscriptions++;step=fn
   return ()=>{subscriptions--;step=null}
  }},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='research_collect'){
    const providers=['Crossref','OpenAlex'].map(name=>({name,status:'read',hash:sha,returned:5}))
    const sources=[1,2,3].map(id=>({id,title:'Research <button>'+id+'</button>',authors:'Author '+id,year:2021,venue:'Journal',
     doi:'10.1234/paper'+id,url:'https://doi.org/10.1234/paper'+id,provider:'Crossref',locator:'/message/items/'+(id-1),digest:sha,
     kind:id===1?'abstract':'metadata',excerpt:id===1?'Excerpt <img src=x>':''}))
    return {run,anchor,query:topic,requested:30,complete:false,abstracts:1,metadata_only:2,retrieved_utc_ms:1743465600000,providers,sources}
   }
   if(cmd==='research_preview'){
    if(window.waitPreview)await new Promise(resolve=>window.previewReady=resolve)
    const r={run,ids:args.ids,topic,date:'2025-04-01',hash,
     findings:[{title:'Finding <b>1</b>',text:'Untrusted <img src=x> summary',citations:args.ids}],
     cautions:['Partial coverage.']}
    switch(window.fault){
     case 'run':r.run=saved;break
     case 'ids':r.ids=[2];break
     case 'hash':r.hash='invalid';break
     case 'citations':r.findings[0].citations=[4];break
     case 'topic':r.topic='changed';break
     case 'date':r.date='2025-03-31';break
     case 'oversize':r.findings[0].citations=[1,2,3,1,2,3];break
     case 'expired':throw Error('Expired')
    }
    return r
   }
   if(cmd==='halt'||cmd==='reveal')return
   if(cmd==='research_export'){
    const emit=(slot,stage,source_run=run)=>step({payload:{slot,stage,source_run}})
    emit(0,'render');emit(0,'verified',saved);emit(2,'render');emit(2,'verified');emit(2,'render')
    if(window.hold)await new Promise(resolve=>window.release=resolve)
    const r={source_run:run,plan_hash:hash,anchor:{...anchor,count:11,run:saved},folder:'research-'+saved,
     files:['Study.pdf','Briefing.pptx','Evidence.xlsx'].map(name=>({name,bytes:500,hash:sha}))}
    switch(window.fault){
     case 'stale':r.plan_hash=sha;break
     case 'source':r.source_run=saved;break
     case 'folder':r.folder='wrong';break
     case 'missing':r.files.pop();break
     case 'duplicate':r.files[0]=r.files[1];break
     case 'bytes':r.files[1].bytes=0;break
     case 'anchor':r.anchor.count=10;break
     case 'swap':r.anchor.public_key=light?sha:'04'+sha+sha;break
     case 'nonce':r.anchor.nonce='04'+sha+sha;break
     case 'digest':r.files[0].hash='invalid';break
     case 'reject':throw Error('Could not export')
    }
    return r
   }
   throw Error('Unexpected IPC')
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning)
  const el=s=>p.locator(s),modal=el('.researchExport')
  const button=name=>modal.getByRole('button',{name,exact:true})
  await el('#prompt').fill('Deep research on Distributed systems')
  await el('#prompt').press('Enter')
  await el('.rsForm button.primary').click()
  await el('.rsExport').waitFor()
  await el('.rsSave').nth(2).click();await el('.rsSave').nth(1).click()
  await el('.rsExport').press('Enter')
  assert.equal(await p.evaluate(()=>calls.length),1)
  // Dismissing a pending preview must not replace a subsequently opened one.
  await p.evaluate(()=>window.waitPreview=true)
  await button('Review export').click()
  await p.waitForFunction(()=>window.previewReady)
  await p.keyboard.press('Escape')
  await modal.waitFor({state:'detached'})
  await el('.rsExport').click()
  await p.evaluate(()=>{window.waitPreview=false;previewReady()})
  assert.equal(await el('.rxReport').count(),0)
  assert(await button('Review export').isVisible())
  await modal.locator('select').selectOption('saved')
  assert.match(await modal.textContent(),/0 with abstract excerpts · 2 metadata only/)
  await button('Review export').press('Enter')
  assert.deepEqual(await p.evaluate(()=>calls.slice(2)),[['research_preview',{run:'1'.repeat(32),ids:[2,3]}]])
  await el('.rxReport summary').press('Enter')
  assert.equal(await el('.rxReport .rxCites>div').count(),2)
  assert.equal(await modal.locator('img,a,h4 b,.rxCites button').count(),0)
  assert.match(await modal.textContent(),/Partial coverage/)
  assert(await modal.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  // Exercise a bookmark mutation even though native modal focus normally
  // prevents it. The stale write decision must be retired, never remapped.
  await p.evaluate(()=>document.querySelectorAll('.rsSave')[1].click())
  await button('Save three files').click()
  assert.match(await el('.rxMessage').textContent(),/selection changed/)
  assert.equal(await p.evaluate(()=>calls.length),3)
  await button('Review export').click()
  await button('Change sources').click()
  await modal.locator('select').selectOption('all')
  await button('Review export').click()
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['research_preview',{run:'1'.repeat(32),ids:[1,2,3]}])
  await p.keyboard.press('Escape')
  await modal.waitFor({state:'detached'})
  assert(await el('.rsExport').evaluate(e=>document.activeElement===e))
  // If the parent tab changed, old approval controls cannot write.
  await el('.rsExport').click()
  await button('Review export').click()
  await p.evaluate(()=>tab('log'))
  await button('Save three files').click()
  await modal.waitFor({state:'detached'})
  assert.equal(await p.evaluate(()=>calls.filter(([cmd])=>cmd==='research_export').length),0)
  await p.evaluate(()=>tab('chat'))
  await el('.rsExport').click()
  await p.evaluate(async()=>{
   const click=()=>document.querySelector('.rxBody .primary').click()
   for(const fault of ['run','ids','hash','citations','topic','date','oversize','expired','stale','source','folder','missing','duplicate','bytes','anchor','swap','nonce','digest','reject']){
    window.fault=fault;click()
    await new Promise(resolve=>setTimeout(resolve,10))
    if(document.querySelector('.rxReport')){
     if(['run','ids','hash','citations','topic','date','oversize','expired'].includes(fault))throw Error('Bad preview accepted')
     click()
    }
    while(busy)await new Promise(resolve=>setTimeout(resolve,8))
    if(!document.querySelector('.rxMessage').textContent||document.querySelector('.rxResult')||
       document.querySelectorAll('#chatProof details').length!==1||subscriptions)throw Error('Invalid export accepted '+fault)
   }
   window.fault='';window.hold=true
  })
  await button('Review export').click()
  await button('Save three files').click()
  await p.waitForFunction(()=>window.release)
  await p.keyboard.press('Escape')
  assert(await modal.isVisible())
  assert.deepEqual(await el('.rxProgress span').allTextContents(),['Rendering','Queued','Bytes verified'])
  await button('Stop').click()
  await p.evaluate(()=>{window.hold=false;release()})
  await p.waitForFunction(()=>!busy)
  assert.match(await el('.rxMessage').textContent(),/stopped/)
  assert.equal(await el('.rxResult').count(),0)
  assert.equal(await p.evaluate(()=>calls.at(-1)[0]),'halt')
  await button('Review export').click()
  await p.evaluate(()=>{const b=document.querySelector('.rxBody .primary');b.click();b.click()})
  await el('.rxResult').waitFor()
  assert.deepEqual(await p.evaluate(()=>calls.slice(-2).map(x=>x[0])),['research_preview','research_export'])
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)[1]),{run:'1'.repeat(32),ids:[1,2,3],approval:'b'.repeat(64)})
  assert.equal(await el('.rxResult details').count(),3)
  assert.equal(await el('#chatProof details').count(),2)
  await button('Open folder ↗').click()
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['reveal',{kind:'research-'+'2'.repeat(32)}])
  await button('Export receipt').click()
  assert.match(await el('#chatProof details[open]').textContent(),/2222222/)
  await p.evaluate(()=>tab('chat'))
  await el('.rsExport').click()
  await el('.rxHistory>summary').click()
  assert(await button('Open folder ↗').isVisible())
  assert(await modal.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  assert(await p.evaluate(()=>subscriptions===0&&calls.every(([cmd])=>['research_collect','research_preview','research_export','halt','reveal'].includes(cmd))))
  assert.deepEqual(errors,[])
  console.log('PASS local research preview, selection, approval, stop, rejected outputs, receipts',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
