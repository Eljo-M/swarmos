// SPDX-License-Identifier: MIT
// node desktop/tests/research_export.cjs. All data, writes and IPC simulated,
// no model, file exports, clipboard, Office automation or network traffic.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'
// Generate an indexed and a true-color 1600 x 900 fixture without Office.
function sample(indexed){
 const zlib=require('node:zlib')
 const word=v=>{const n=Buffer.alloc(4);n.writeUInt32BE(v);return n}
 const chunk=(tag,data)=>{
  const bytes=Buffer.concat([Buffer.from(tag),data])
  return Buffer.concat([word(data.length),bytes,word(zlib.crc32(bytes))])
 }
 const width=1600,height=900,stride=1+width*(indexed?1:3)
 const raw=Buffer.alloc(stride*height)
 for(let y=0;y<height;y++)raw.fill(indexed?1:222,y*stride+1,y*stride+stride)
 for(let y=55;y<100;y++)raw.fill(0,y*stride+101,y*stride+600)
 const hdr=Buffer.concat([word(width),word(height),Buffer.from([8,indexed?3:2,0,0,0])])
 return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',hdr),
  ...(indexed?[chunk('PLTE',Buffer.from([46,84,130,212,239,250]))]:[]),
  chunk('IDAT',zlib.deflateSync(raw)),chunk('IEND',Buffer.alloc(0))])
}
const examples=[sample(true),sample(false)].map((bytes,i)=>({
 image:bytes.toString('base64'),file:{name:'Slide-0'+(i+1)+'.png',bytes:bytes.length,hash:require('node:crypto').createHash('sha256').update(bytes).digest('hex')}
}))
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
 await p.addInitScript(({light,examples})=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[];window.subscriptions=0
  const run='1'.repeat(32),saved='2'.repeat(32),sha='a'.repeat(64),hash='b'.repeat(64)
  const anchor={run,v:1,nonce:sha,public_key:light?'04'+sha+sha:sha,final_hash:sha,count:5}
  const topic='Distributed systems'
  let step,slides
  window.__TAURI__={event:{listen:async(type,fn)=>{
   if(type==='powerpoint-step'){
    subscriptions++;slides=fn
    return ()=>{subscriptions--;slides=null}
   }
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
   if(cmd==='powerpoint_slide'){
    const {run:id,slide}=args
    const page={...structuredClone(examples[slide-1]),anchor:{...anchor,run:id,count:6},
     source_run:saved,source_hash:sha,width:1600,height:900,slide,total:2}
    if(window.holdImage)await new Promise(resolve=>window.resumeImage=resolve)
    switch(window.imageFault){
     case 'pin':page.anchor.final_hash=hash;break
     case 'key':page.anchor.public_key='c'.repeat(64);break
     case 'name':page.file.name='Slide-20.png';break
     case 'hash':page.file.hash='c'.repeat(64);break
     case 'bytes':page.file.bytes++;break
     case 'source':page.source_hash=hash;break
     case 'run':page.source_run=id;break
     case 'order':page.slide=2;break
     case 'total':page.total=19;break
     case 'dimension':page.height=40;break
     case 'image':page.image=page.image.slice(0,100)+'AABB'+page.image.slice(104);break
     case 'url':page.image='https://example.test/image.png';break
     case 'revoked':throw Error('Stale PRIVATE FILE')
    }
    return page
   }
   if(cmd==='powerpoint_export'){
    const source=args.run,id='3'.repeat(32)
    const emit=(stage,slide=0,total=2,source_run=source)=>slides({payload:{source_run,stage,slide,total}})
    emit('opened',0,99)
    emit('opened',0,3,run)
    emit('opened')
    emit('rendered',1)
    emit('rendered',2,3)
    emit('rendered',-1)
    emit('closed',0,2,run)
    emit('opened')
    if(window.waitSlides)await new Promise(resolve=>window.slidesReady=resolve)
    emit('rendered',2)
    if(window.closing)await new Promise(resolve=>window.finishClosing=resolve)
    emit('closed')
    const r={source_run:source,source_hash:sha,folder:'slides-'+id,width:1600,height:900,
     anchor:{...anchor,run:id,count:6},files:examples.map(row=>structuredClone(row.file))}
    switch(window.slideFault){
     case 'key':r.anchor.public_key='c'.repeat(64);break
     case 'nonce':r.anchor.nonce='invalid';break
     case 'same':r.anchor.run=source;r.folder='slides-'+source;break
     case 'count':r.anchor.count=5;break
     case 'folder':r.folder='slides-'+run;break
     case 'source':r.source_run=run;break
     case 'deck':r.source_hash=hash;break
     case 'dimensions':r.height=1200;break
     case 'missing':r.files.pop();r.anchor.count=5;break
     case 'duplicate':r.files[0].hash=r.files[1].hash;break
     case 'oversize':r.files[0].bytes=8388609;break
     case 'name':r.files[0].name='../Hidden.png';break
     case 'denied':throw Error('SECRET · cancelled')
     case 'open':throw 'PowerPoint must be closed before starting. No existing session is authorized.'
    }
    return r
   }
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
 },{light,examples})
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
  const render=button('Render slides with PowerPoint')
  assert(await render.isVisible())
  assert.match(await el('.rxSlides').innerText(),/Close desktop PowerPoint first/)
  await p.evaluate(async()=>{
   for(const fault of ['key','nonce','same','count','folder','source','deck','dimensions','missing','duplicate','oversize','name','denied','open']){
    window.slideFault=fault
    document.querySelector('.rxSlides button').click()
    while(busy)await new Promise(resolve=>setTimeout(resolve,5))
    const box=document.querySelector('.rxSlides')
    if(!box.querySelector('[role=status]')||/SECRET/.test(box.textContent)||subscriptions||
      document.querySelectorAll('#chatProof details').length!==2||box.querySelector('details'))throw Error('Invalid render accepted '+fault)
   }
   window.slideFault='';window.waitSlides=true
  })
  assert.match(await el('.rxSlides [role=status]').innerText(),/Close desktop PowerPoint/)
  await render.press('Enter')
  await p.waitForFunction(()=>window.slidesReady)
  assert.equal(await el('.rxSlides [role=status]').textContent(),'Rendered slide 1 of 2')
  assert(await button('Review export').isDisabled())
  await p.keyboard.press('Escape')
  await p.evaluate(()=>{window.waitSlides=false;slidesReady()})
  await p.waitForFunction(()=>!busy)
  assert(await modal.isVisible())
  assert.match(await el('.rxSlides [role=status]').textContent(),/stopped/i)
  assert.equal(await p.evaluate(()=>calls.at(-1)[0]),'halt')
  assert.equal(await el('#chatProof details').count(),2)
  const callsBefore=await p.evaluate(()=>calls.length)
  await p.evaluate(()=>window.closing=true)
  await p.evaluate(()=>{const b=document.querySelector('.rxSlides button');b.click();b.click()})
  await p.waitForFunction(()=>window.finishClosing)
  assert.match(await el('.rxSlides [role=status]').textContent(),/2 of 2 rendered.*Waiting for PowerPoint to close/)
  assert.equal(await button('Inspect slides').count(),0)
  if(width===840)await el('.rxWait').getByText(/since the last slide/).waitFor({timeout:2400})
  await p.evaluate(()=>{window.closing=false;finishClosing()})
  await button('Open images ↗').waitFor()
  assert.deepEqual(await p.evaluate(n=>calls.slice(n),callsBefore),[['powerpoint_export',{run:'2'.repeat(32)}]])
  assert.equal(await render.count(),0)
  assert.equal(await el('#chatProof details').count(),3)
  const viewer=el('.rxViewer'),inspect=button('Inspect slides')
  const image=viewer.locator('img'),ready=async n=>{
   await viewer.getByText('Slide '+n+' matches the signed file',{exact:false}).waitFor()
   assert.equal(await image.count(),1)
   assert.deepEqual(await image.evaluate(x=>[x.naturalWidth,x.naturalHeight]),[1600,900])
   assert.match(await viewer.locator('code').textContent(),new RegExp(examples[n-1].file.hash))
   assert(await viewer.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  }
  const closeViewer=async()=>{
   await p.keyboard.press('Escape')
   await viewer.waitFor({state:'detached'})
   assert(await inspect.evaluate(el=>el===document.activeElement))
  }
  await inspect.press('Enter');await ready(1)
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['powerpoint_slide',{run:'3'.repeat(32),slide:1}])
  await p.keyboard.press('End');await ready(2)
  await viewer.getByRole('button',{name:'Actual size'}).click()
  assert.equal(await image.evaluate(x=>x.getBoundingClientRect().width),1600)
  await p.keyboard.press('ArrowRight')
  await p.waitForFunction(()=>document.querySelector('.rxFrame').scrollLeft>0)
  await viewer.getByRole('button',{name:'Fit'}).click()
  await p.keyboard.press('Home');await ready(1)
  await p.evaluate(()=>window.imageFault='revoked')
  await viewer.getByRole('button',{name:'Next'}).click()
  await viewer.getByText(/could not be verified/).waitFor()
  assert.equal(await image.count(),0)
  assert.doesNotMatch(await viewer.textContent(),/PRIVATE FILE/)
  await p.evaluate(()=>window.imageFault='')
  await viewer.getByRole('button',{name:'Check again'}).click()
  await ready(2);await closeViewer()
  if(width===840){
   for(const fault of ['pin','key','name','hash','bytes','source','run','order','total','dimension','image','url']){
    await p.evaluate(f=>window.imageFault=f,fault)
    await inspect.click()
    await viewer.getByText(/could not be verified/).waitFor()
    assert.equal(await image.count(),0)
    await closeViewer()
   }
  }
  await p.evaluate(()=>{window.imageFault='';window.holdImage=true})
  await inspect.click();await p.waitForFunction(()=>window.resumeImage)
  await closeViewer()
  const beforeRetry=await p.evaluate(()=>calls.length)
  await inspect.click()
  assert.equal(await p.evaluate(()=>calls.length),beforeRetry)
  await p.evaluate(()=>{window.holdImage=false;resumeImage()})
  await ready(1)
  assert.equal(await p.evaluate(()=>calls.length),beforeRetry+1)
  await closeViewer()
  await el('.rxSlides summary').press('Enter')
  assert.match(await el('.rxSlides').innerText(),/Slide-02.png/)
  assert(await modal.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  await button('Open images ↗').click()
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['reveal',{kind:'slides-'+'3'.repeat(32)}])
  await button('Slides receipt').click()
  assert.match(await el('#chatProof details[open]').filter({hasText:'PowerPoint images'}).textContent(),/3333333/)
  await p.evaluate(()=>tab('chat'))
  await el('.rsExport').click()
  await el('.rxHistory>summary').click()
  assert(await button('Open images ↗').isVisible())
  assert.equal(await render.count(),0)
  assert.equal(await p.evaluate(()=>subscriptions),0)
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
