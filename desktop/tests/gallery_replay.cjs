// SPDX-License-Identifier: MIT
// node desktop/tests/gallery_replay.cjs. Offline synthetic snapshots only.
// Exercise the chat gallery through its public entry point. No live searches.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,
  reducedMotion:light?'reduce':'no-preference',serviceWorkers:'block'})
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
  window.requests=[]
  const sha='a'.repeat(64),run='1'.repeat(32)
  window.createMovie=(count=7,workers=7,complete=true)=>{
   const anchor={run,v:1,nonce:sha,final_hash:sha,public_key:light?'04'+sha+sha:sha,count:count*3+2}
   const events=[],sources=[]
   function add(t,slot,stage){
    const agent=slot%workers
    events.push({seq:events.length+1,elapsed_ms:t,slot,agent,stage})
    if(stage==='ready')sources.push({slot,agent,title:'Picture <b>'+slot+'</b> \u202e',author:'<img src=x>',license:'CC BY-SA',
     source:'https://commons.wikimedia.org/wiki/File:Photo_'+slot+'.jpg',hash:(slot+1).toString(16).repeat(64)})
   }
   for(let i=0;i<workers;i++)add(0,i,'search')
   let t=0
   for(let group=0;group<count;group+=workers){
    const slots=Array.from({length:Math.min(workers,count-group)},(_,i)=>group+i)
    for(const slot of slots)add(t+=10,slot,'target')
    for(const slot of [...slots].reverse())add(t+=12,slot,'fetch')
    for(const slot of slots){
     if(slot===1)for(const stage of ['retry','target','fetch'])add(t+=4,slot,stage)
     if(!complete&&slot===count-1)continue
     add(t+=10,slot,!complete&&slot===count-2?'failed':'ready')
    }
   }
   window.movie={version:1,query:'Bunnies',anchor,workers,count,complete,events,sources}
  }
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   requests.push([cmd,structuredClone(args)])
   if(cmd==='gallery_run'){
    const preview=document.createElement('canvas').toDataURL('image/jpeg')
    const {query,anchor,count,complete,sources}=movie
    return structuredClone({query,anchor,count,complete,timeline_version:window.legacy?undefined:1,
     photos:sources.map(s=>({...s,preview,file:s.slot+'.jpg',width:320,height:180}))})
   }
   if(cmd==='gallery_replay'){
    if(window.rejectReplay)throw Error('Unavailable')
    if(window.hold)await new Promise(resolve=>window.resolveCall=resolve)
    return structuredClone(movie)
   }
   throw Error('Unexpected IPC')
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning)
  await p.evaluate(async()=>{
   tab('chat')
   $('welcome').hidden=$('starters').hidden=true
   window.showMovie=()=>{
    const node=line('','turn'),work=line('','contributions'),status=line('','status')
    node.append(work,status);$('messages').replaceChildren(node)
    const {query,count,workers}=movie
    return runGallery({query,count,workers},{node,work,status})
   }
   createMovie();window.legacy=true;await showMovie()
  })
  const el=s=>p.locator(s),open=el('.grOpen'),modal=el('dialog.galleryReplay'),play=el('.grControls .primary')
  const fit=()=>p.evaluate(()=>['.galleryReplay','.grPlot','.grPlot li','.grDetail','.grControls','.grCredits'].every(s=>
   [...document.querySelectorAll(s)].every(e=>e.scrollWidth<=e.clientWidth+1)))
  assert.equal(await open.count(),0)
  await p.evaluate(async()=>{window.legacy=false;window.hold=true;await showMovie()})
  assert.equal(await open.count(),1)
  await p.evaluate(()=>{const b=document.querySelector('.grOpen');b.click();b.click()})
  await p.waitForFunction(()=>window.resolveCall)
  assert.equal(await modal.count(),0)
  assert.deepEqual(await p.evaluate(()=>requests.slice(2)),[['gallery_replay',{run:'1'.repeat(32)}]])
  await p.evaluate(()=>{window.hold=false;resolveCall()})
  await modal.waitFor()
  assert.equal(await el('.grPlot li').count(),7)
  assert.equal(await el('.grTrack i').count(),31)
  assert.equal(await el('.grPast').count(),1)
  assert.equal(await el('.grCredits li').count(),0)
  assert.equal(await play.textContent(),'Play')
  const playTop=(await play.boundingBox()).y
  assert(await fit())
  await p.keyboard.press('ArrowRight')
  assert.equal(await el('.grPast').count(),2)
  assert.match(await el('.grControls output').textContent(),/^0\.000 s/)
  await p.keyboard.press('End')
  assert.match(await el('.grSummary').textContent(),/7 \/ 7 saved/)
  assert(Math.abs((await play.boundingBox()).y-playTop)<2,'playback controls moved as sources appeared')
  await el('.grCredits summary').press('Enter')
  assert.equal(await el('.grCredits li').count(),7)
  assert.equal(await modal.locator('img,a,canvas,video,iframe,.grCredits b b').count(),0)
  assert.doesNotMatch(await modal.textContent(),/\u202e/)
  assert.match(await modal.textContent(),/<img src=x>/)
  assert(await fit())
  await p.keyboard.press('Home')
  assert.equal(await el('.grCredits li').count(),0)
  await el('.grScrub').evaluate(e=>{e.value=23;e.dispatchEvent(new Event('input'))})
  assert.equal(await el('.grPast').count(),23)
  assert.match(await el('.grDetail').textContent(),/Retry/)
  await p.keyboard.press('Home')
  await el('.grControls select').selectOption('0.25')
  await play.click()
  assert.equal(await play.textContent(),'Pause')
  await play.click()
  const paused=await el('.grPast').count()
  await p.waitForTimeout(100)
  assert.equal(await el('.grPast').count(),paused)
  await el('.grControls select').selectOption('3')
  await play.click()
  await p.waitForFunction(()=>document.querySelector('.grControls .primary').textContent==='Restart')
  assert.equal(await el('.grPast').count(),31)
  await p.keyboard.press('Escape')
  await modal.waitFor({state:'detached'})
  assert(await open.evaluate(b=>document.activeElement===b))
  await p.evaluate(async()=>{
   const original=structuredClone(movie)
   for(const mutate of [
    r=>r.version=9,r=>r.events[1].seq=1,r=>r.events[0].stage='ready',r=>r.events[3].agent=1,
    r=>r.events[10].elapsed_ms=0,r=>r.anchor.final_hash='b'.repeat(64),r=>r.query='other',
    r=>r.anchor.public_key='04'+'b'.repeat(128),r=>r.anchor.public_key='c'.repeat(64),
    r=>r.sources.pop(),r=>r.sources[0].hash='e'.repeat(64),r=>r.sources[0].title='replaced',
    r=>r.sources.push(r.sources[0]),()=>window.rejectReplay=true]){
    window.movie=structuredClone(original)
    mutate(movie)
    const b=document.querySelector('.grOpen');b.click()
    while(b.hasAttribute('aria-disabled'))await new Promise(resolve=>setTimeout(resolve,5))
    if(document.querySelector('.galleryReplay')||!document.querySelector('.grError').textContent.includes('unavailable'))
     throw Error('Malformed replay opened')
   }
   window.rejectReplay=false
   createMovie(5,2,false)
   await showMovie()
  })
  await open.press('Enter')
  await modal.waitFor()
  await p.keyboard.press('End')
  assert.match(await el('.grSummary').textContent(),/3 \/ 5 saved.*Partial run/)
  assert.equal(await el('.grCredits li').count(),3)
  assert.equal(await el('.grPlot li').count(),2)
  await modal.getByRole('button',{name:'Close'}).click()
  await modal.waitFor({state:'detached'})
  assert(await p.evaluate(()=>requests.every(([cmd,args])=>cmd==='gallery_run'||cmd==='gallery_replay'&&Object.keys(args).join()==='run'&&args.run===movie.anchor.run)))
  assert.deepEqual(errors,[])
  console.log('PASS verified gallery replay, step, clock ties, rejection, partial runs',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
