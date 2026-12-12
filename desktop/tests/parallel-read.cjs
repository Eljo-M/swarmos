// SPDX-License-Identifier: MIT
// Strict local IPC fixtures. No app, provider, model, user documents or accounts.
'use strict'
const path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function scenario(browser,width,light){
 const page=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 page.setDefaultTimeout(5000)
 page.on('pageerror',e=>errors.push(e.message))
 await page.route('**/*',r=>{
  const url=r.request().url(),file=url.slice(base.length)
  if(!url.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await page.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  const calls=window.calls=[],captured=window.captured=[]
  window.subscriptions=0
  let listener
  window.__TAURI__={event:{listen:async(name,cb)=>{
   if(name!=='read-step')return ()=>{}
   listener=cb;subscriptions++
   return ()=>{listener=null;subscriptions--}
  }},core:{invoke:async(cmd,args)=>{
   if(['inventory','displays','online_saved'].includes(cmd))return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='parallel_read'){
    if(!listener)throw Error('Missing listener')
    captured.push(listener)
    const {id,jobs,workers}=args.request
    const cap=Math.min(workers||12,jobs.reduce((n,j)=>n+(j.tool==='photos'?j.count:2),0))
    const allocation=jobs.map(()=>1)
    let left=cap-jobs.length
    for(let round=2;left>0;round++){
     for(const [i,j] of jobs.entries())if(left&&round<=(j.tool==='photos'?j.count:2)){
      left--;allocation[i]++
     }
    }
    const hex=index=>(captured.length*100+index+10).toString(16).padStart(32,'0')
    window.pushStep=(index,stage,extra={})=>listener({payload:{id,index,tool:jobs[index].tool,workers:allocation[index],stage,...extra}})
    window.step=(index,detail)=>pushStep(index,'update',{detail:{run:hex(index),...detail}})
    window.begin=(index,n)=>pushStep(index,'start',{workers:n})
    const topic='a'.repeat(64),signer=light?'04'+topic+topic:topic
    const proof=(i,count)=>({v:1,public_key:signer,nonce:hex(i).repeat(2),final_hash:topic,run:hex(i),count})
    const canvas=document.createElement('canvas')
    canvas.width=120;canvas.height=85
    const preview=canvas.toDataURL('image/jpeg')
    const results=jobs.map(({tool,query,count},index)=>{
     const run=hex(index),workers=allocation[index]
     if(tool==='research'){
      const sources=Array.from({length:count},(_,i)=>({
       id:i+1,title:'Research <button> \u202e '+i,authors:'A. Reader',year:2024,venue:'Example',
       doi:'10.1234/abc'+i,url:'https://doi.org/10.1234/abc'+i,provider:'Crossref',kind:'abstract',
       excerpt:'A short excerpt <img src=x>',locator:'/message/items/'+i,digest:topic
      }))
      const providers=['Crossref','OpenAlex'].map(name=>({name,status:'read',hash:topic,returned:count}))
      return {index,tool,workers,error:null,data:{anchor:proof(index,5),complete:true,run,query,requested:count,
       abstracts:count,metadata_only:0,retrieved_utc_ms:1770000000000,providers,sources}}
     }
     const photos=Array.from({length:count},(_,slot)=>({slot,agent:slot%workers,title:'Photo <img> '+slot,author:'Person',license:'CC BY',
      width:120,height:85,file:String(slot+1).padStart(2,'0')+'.jpg',preview,
      source:'https://commons.wikimedia.org/wiki/File:Image'+slot+'.jpg',hash:(slot+1).toString(16).repeat(64)}))
     return {index,tool,workers,error:null,data:{anchor:proof(index,2+3*count),photos,count,query,folder:'photos-'+run,timeline_version:1}}
    })
    window.reply={id,workers:cap,anchor:proof(5,2+jobs.length*2),results}
    window.finish=i=>pushStep(i,'finish',{result:structuredClone(results[i])})
    return new Promise((resolve,reject)=>{window.end=()=>{window.end=null;resolve(structuredClone(reply))};window.decline=()=>{window.end=null;reject(Error('Private failure body'))}})
   }
   if(['gallery_pick','halt','gallery_source','reveal'].includes(cmd))return
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await page.goto(base+'index.html')
  await page.waitForFunction(()=>!scanning)
  const q=selector=>page.locator(selector),btn=name=>page.getByRole('button',{name,exact:true})
  const idle=()=>page.waitForFunction(()=>!busy&&subscriptions===0)
  const viewState=()=>page.evaluate(()=>['members','howMany','hint','scope'].map(id=>$(id).textContent))
  const initialState=await viewState()
  const stage=jobs=>page.evaluate(jobs=>window.stage(jobs),jobs)
  const fit=()=>page.evaluate(()=>['body','#chat','#stream','.batchRead','.brLane','.brGrid','.brRow','.brPapers','.brBar','.brReceipt'].every(s=>
   [...document.querySelectorAll(s)].every(n=>n.scrollWidth<=n.clientWidth+1)))
  const start=async()=>{
   await q('.brPlan .primary').click()
   await page.waitForFunction(()=>window.end&&busy==='Reading public sources')
   assert.equal(await page.evaluate(()=>subscriptions),1)
  }
  const complete=async()=>{await page.evaluate(()=>end());await idle()}
  await page.evaluate(()=>{
   window.stage=jobs=>{
    const node=line('','turn'),work=line('','contributions'),status=line('','status')
    $('welcome').hidden=$('starters').hidden=true
    $('messages').replaceChildren(node)
    node.append(line('Find two pictures and research the topic','question'),work,status)
    window.prepareParallelRead({jobs,workers:0},{node,work,status})
    window.statusBox=status
   }
  })
  const photos={tool:'photos',query:'River otters',count:2},papers={tool:'research',query:'River otters',count:3}
  await stage([photos,papers])
  assert(await fit())
  await btn('+ Add search').click()
  await q('.brRow input[type=text]').nth(2).fill('river OTTERS')
  await q('.brPlan .primary').click()
  assert.match(await q('.brError').textContent(),/already/)
  await q('.brRow input[type=text]').nth(2).fill('Foxes')
  await q('.brRow input[type=number]').nth(2).fill('11')
  await q('.brPlan .primary').click()
  assert.match(await q('.brError').textContent(),/whole plan/)
  await q('.brRow input[type=number]').nth(2).fill('1')
  await q('.brRow input[type=text]').nth(2).fill('https://invalid.example')
  await q('.brPlan .primary').click()
  assert.match(await q('.brError').textContent(),/public topic/)
  await btn('Remove search 3').click()
  assert.deepEqual(await page.evaluate(()=>calls),[])
  await start()
  const req=await page.evaluate(()=>calls[0][1].request)
  assert.match(req.id,/^[0-9a-f]{32}$/)
  assert.deepEqual(req,{id:req.id,workers:0,jobs:[photos,papers]})
  assert(await q('#cancel').isVisible())
  await page.evaluate(()=>{
   pushStep(1,'start',{workers:2,id:'f'.repeat(32)})
   begin(0,2);begin(1,2)
   step(1,{stage:'fetch',provider:'Crossref',count:0})
   for(let n=0;n<2;n++)for(let i=0;i<2;i++)step(0,{slot:n,agent:n,stage:'target',ticket:String(n).repeat(32)})
  })
  await page.waitForFunction(()=>calls.length===3)
  assert.deepEqual(await page.evaluate(()=>calls.slice(1).map(([name,v])=>[name,v.slot,v.ticket]).sort()),[
   ['gallery_pick',0,'0'.repeat(32)],['gallery_pick',1,'1'.repeat(32)]])
  assert.match(await q('.status').last().textContent(),/4 workers assigned/)
  assert.equal(await q('#howMany').textContent(),'4 worker limit')
  assert.match(await q('#members').textContent(),/Crossref|Collecting/)
  assert.equal(await q('.brLane .brState').first().textContent(),'Selected')
  assert.equal(await q('.brGrid canvas').evaluate(c=>getComputedStyle(c).backgroundColor),'rgba(0, 0, 0, 0)')
  assert(await fit())
  await page.evaluate(()=>step(1,{stage:'read',provider:'Crossref',count:6}))
  assert.equal(await q('.brLane .brState').nth(1).textContent(),'1 of 2 returned')
  await page.evaluate(()=>{
   finish(1);finish(1)
   step(0,{slot:0,agent:0,stage:'ready',photo:reply.results[0].data.photos[0]})
  })
  assert.equal(await q('.brPapers li').count(),3)
  assert.equal(await q('.brPapers img,.brPapers h4 button').count(),0)
  assert.equal(await q('.brGrid img').count(),1)
  assert.equal(await q('.brReceipt').count(),1)
  assert.equal(await q('.brBody .rsExport').count(),0)
  await page.evaluate(()=>finish(0))
  assert.equal(await q('.brSaved button').count(),0)
  await complete()
  assert.deepEqual(await viewState(),initialState)
  assert.equal(await q('.brReceipt').count(),3)
  assert.equal(await q('#statusread0').count(),0)
  assert.equal(await q('.brSaved img').count(),2)
  assert.equal(await q('.brBody .rsExport').count(),1)
  assert(await fit())
  assert.match(await q('.status').last().textContent(),/All requested/)
  await q('.brSaved button').first().press('Enter')
  await q('dialog.photoViewer').waitFor()
  await page.keyboard.press('Escape')
  await q('dialog.photoViewer').waitFor({state:'detached'})
  assert(await q('.brSaved button').first().evaluate(n=>document.activeElement===n))
  await q('.brRun>.brReceipt summary').press('Enter')
  assert.match(await q('.brRun>.brReceipt').textContent(),light?/ES256-TPM-PCP/:/Ed25519-SW/)
  await btn('Open plan records ↗').press('Enter')
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['reveal',{kind:'reads-'+await page.evaluate(()=>reply.anchor.run)}])
  assert(await fit())
  assert.equal(await page.evaluate(()=>current),'chat')
  await btn('Edit searches').press('Enter')
  assert.equal(await q('.brRow input[type=text]').first().inputValue(),photos.query)
  assert.equal(await q('.brReceipt').count(),3)
  assert.equal(await page.evaluate(()=>calls.length),4)
  await stage([{...papers,count:1},{...papers,query:'Foxes',count:1},{...photos,count:1}])
  await q('.brLimit select').selectOption('1')
  await start()
  await page.evaluate(()=>{
   captured[0]({payload:{id:reply.id,stage:'start',tool:'research',index:0,workers:1}})
   for(const n of [0,1]){begin(n,1);finish(n)}
   begin(2,1)
   step(2,{slot:0,agent:0,stage:'target',ticket:'c'.repeat(32)})
  })
  assert.equal(await page.evaluate(()=>calls.at(-1)[0]),'gallery_pick')
  assert(await q('.brLane').nth(2).evaluate(n=>!n.open))
  await complete()
  assert.equal(await q('.brReceipt').count(),4)
  assert(await fit())
  await stage([{...photos,count:6},papers,{...photos,count:1,query:'Foxes'},{...papers,query:'Water voles'}])
  await q('.brLimit select').selectOption('7')
  await start()
  await page.evaluate(()=>{
   begin(0,4);begin(0,2);begin(1,2);begin(2,1);begin(3,2)
   step(2,{slot:0,agent:0,stage:'target',ticket:'a'.repeat(32)})
  })
  assert.equal(await page.evaluate(()=>calls.at(-1)[0]),'gallery_pick')
  assert.equal(await q('#howMany').textContent(),'7 worker limit')
  assert.deepEqual(await q('.brLane .brMeta').allTextContents(),[
   'Pictures · 2 workers','Papers · 2 workers','Pictures · 1 worker','Papers · 2 workers'])
  await complete()
  assert.equal(await q('.brReceipt').count(),5)
  assert.equal(await q('.brJump button').count(),4)
  assert.equal(await q('.brJump button').nth(3).getAttribute('title'),'Water voles')
  await q('.brJump button').nth(3).press('Enter')
  assert(await q('.brLane').nth(3).evaluate(el=>el.open&&el.firstElementChild===document.activeElement))
  assert(await fit())
  await stage([photos,papers])
  await start()
  await page.evaluate(()=>{begin(0,2);begin(1,2);finish(0)})
  await page.keyboard.press('Escape')
  await page.waitForFunction(()=>calls.at(-1)[0]==='halt')
  assert.equal(await q('#statusread0').count(),0)
  assert.match(await q('.status').last().textContent(),/Stop requested/)
  await page.evaluate(()=>finish(1))
  await complete()
  assert.deepEqual(await viewState(),initialState)
  assert.equal(await q('.brReceipt').count(),1)
  assert.match(await q('.status').last().textContent(),/Stopped.*Individual/)
  assert.equal(await q('.brSaved img').count(),2)
  assert.equal(await q('.brBody .grOpen,.brBody .rsExport,.brSaved button').count(),0)
  assert.equal(await q('.brRun>.brReceipt,.brJump').count(),0)
  await stage([papers])
  await start()
  await page.evaluate(()=>decline());await idle()
  assert.doesNotMatch(await q('.batchRead').textContent(),/Private failure/)
  assert.equal(await q('.brReceipt').count(),0)
  await stage([papers])
  await start()
  await page.evaluate(()=>{
   const d=reply.results[0].data
   d.complete=false;d.abstracts=2;d.metadata_only=1
   d.sources[0].kind='metadata';d.sources[0].excerpt=''
  })
  await complete()
  assert.match(await q('.status').last().textContent(),/incomplete/)
  assert.match(await q('.brLane').textContent(),/2 abstract excerpts · 1 metadata only/)
  assert.equal(await q('.brReceipt').count(),2)
  if(width===1330)for(const change of ['id','count','key','nonce','tool','index','point','authors','wrong-worker','wrong-hash','mismatch','cap','allocation']){
   await stage([photos,papers])
   await start()
   await page.evaluate(change=>{
    const r=reply.results[0]
    if(change==='id')reply.id='x'
    if(change==='count')reply.anchor.count++
    if(change==='key')r.data.anchor.public_key='b'.repeat(64)
    if(change==='nonce')reply.anchor.nonce=r.data.anchor.nonce
    if(change==='tool')r.tool='research'
    if(change==='index')r.index=1
    if(change==='point')r.data.anchor.public_key='02'+'a'.repeat(128)
    if(change==='authors')reply.results[1].data.sources[0].authors=''
    if(change==='wrong-worker')r.data.photos[0].agent=1
    if(change==='cap')reply.workers--
    if(change==='allocation')reply.results[1].workers--
    if(change==='wrong-hash')r.data.photos[0].hash='x'
    if(change==='mismatch'){begin(0,2);finish(0);r.data.photos[0].title='replaced'}
   },change)
   await complete()
   assert.equal(await q('.brReceipt').count(),change==='mismatch'?1:0,change)
   assert.equal(await q('.brSaved button').count(),0,change)
   assert.equal(await q('.status.complete').count(),0)
  }
  assert.deepEqual(await page.evaluate(()=>[...new Set(calls.map(([name])=>name))]),['parallel_read','gallery_pick','reveal','halt'])
  await page.evaluate(()=>{team();text('howMany','9 workers')})
  await stage([{...photos,query:'bunnies',count:7},{...papers,query:'rabbit welfare',count:6}])
  assert.equal(await q('#howMany').textContent(),'Recommended')
  await start()
  await page.evaluate(()=>{
   begin(0,7);begin(1,2)
   for(let slot=0;slot<7;slot++)step(0,{slot,agent:slot,stage:'search'})
   step(1,{provider:'Crossref',stage:'read',count:18});step(1,{provider:'OpenAlex',stage:'fetch',count:0})
  })
  assert.equal(await q('.brLane .brState').first().textContent(),'Shared search')
  assert.doesNotMatch(await q('#team').textContent(),/9 active/i)
  assert.match(await q('.status').last().textContent(),/9 workers assigned/)
  assert(await fit())
  await complete()
  assert.equal(await q('#howMany').textContent(),'Recommended')
  assert.equal(await q('.brJump button').count(),2)
  assert.equal(await q('.brSaved img').count(),7)
  for(const i of [1,0]){
   await q('.brLane').nth(i).evaluate(el=>{el.open=false})
   await q('.brJump button').nth(i).press('Enter')
   await page.waitForFunction(i=>{
    const row=document.querySelectorAll('.brLane')[i],viewport=$('stream').getBoundingClientRect()
    const bounds=row.firstElementChild.getBoundingClientRect(),bar=document.querySelector('.brJump').getBoundingClientRect()
    return row.open&&document.activeElement===row.firstElementChild&&bounds.y>=bar.bottom-1&&bar.y>=viewport.y-1&&bounds.bottom<=viewport.bottom
   },i)
   assert(await fit())
  }
  assert.deepEqual(errors,[])
  console.log('PASS parallel public plan, worker dispatch, receipts, partial and stale results',width,light?'light':'dark')
 }finally{await page.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
   (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const w of [390,840,1330])for(const light of [false,true])await scenario(b,w,light)}
 finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
