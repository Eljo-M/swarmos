// SPDX-License-Identifier: MIT
// Offline browser fixture. All data, model calls and native IPC are synthetic.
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
  window.calls=[]
  const model={id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}
  const display={id:'DISPLAY1',x:0,y:0,width:1280,height:720,dpi:96,primary:true}
  let next=0
  const proof=()=>({v:1,count:3,run:String(++next).padStart(32,'0'),nonce:'a'.repeat(64),public_key:'b'.repeat(64),final_hash:'c'.repeat(64)})
  const jobs=[['notepad','hello','type hello',null],['calculator','19+4','calculate 19+4',0],['launch','Paint','open Paint',null],
   ['approval','','check my inbox',null],['office','Word','open Word',null],['control','Paint','Inspect Paint <b>untrusted</b>',2]]
   .map(([tool,subject,task,after])=>({tool,subject,task,after,count:1}))
  let previous=null,accepted=[],prior,ticket
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [model]
   if(cmd==='halt')return
   if(cmd==='office_status')return {excel:'ready',word:'ready'}
   if(cmd==='displays')return [display]
   if(cmd==='notepad_status')return {notepad:'ready'}
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='queue_plan'){
    if(window.paperPlan){
     const rows=[{tool:'research',task:'Find sixteen studies on reefs',subject:'reefs',count:16,after:null},
      {tool:'launch',task:'open Paint',subject:'Paint',count:1,after:0}]
     if(window.paperPlan==='export')rows[1]={tool:'research_export',subject:'compile a cited presentation',task:'compile a cited presentation',count:1,after:0}
     return window.paperPlan==='unsigned'?{goal:args.goal,notice:'Review manually.',outline:rows}:
      {goal:args.goal,model:model.label,workers:1,anchor:proof(),jobs:rows}
    }
    if(window.linkPlan)return {goal:args.goal,model:model.label,workers:1,anchor:proof(),jobs:[
     {tool:'calculator',task:'calculate 19+4',subject:'19+4',count:1,after:null},
     // Any hint in a model proposal must be ignored until manually opted in.
     {tool:'notepad',task:'type hello',subject:'',count:1,after:0,input:'calculator_result'}
    ]}
    if(window.noMemory)return {goal:args.goal,notice:'The model needs more free memory. Try a smaller model.',outline:jobs.slice(0,2)}
    if(window.nested)return {goal:args.goal,model:model.label,workers:1,anchor:proof(),jobs:[
     {tool:'photos',task:'Find seven pictures of bunnies',subject:'bunnies',count:7,after:null},
     {tool:'launch',task:'open Paint',subject:'Paint',count:1,after:0}
    ]}
    if(window.failed)throw Error('Planner declined')
    const plan={goal:args.goal,model:model.label,workers:args.count||3,jobs:structuredClone(jobs),anchor:proof()}
    if(window.invalid)plan.jobs[2].after=5
    return plan
   }
   if(cmd==='research_collect'){
    const anchor={...proof(),count:5}
    const requested=window.paperPlan==='wrong'?args.count+1:args.count
    const abstracts=window.paperPlan==='partial'?requested-1:requested
    const sources=Array.from({length:abstracts},(_,i)=>({
     id:i+1,provider:'Crossref',kind:'abstract',title:'Synthetic study '+i,authors:'Test author',year:2024,
     venue:'Synthetic',doi:'10.1234/test'+i,url:'https://doi.org/10.1234/test'+i,
     locator:'/message/items/'+i,digest:'a'.repeat(64),excerpt:'Fixture only.'
    }))
    return {run:anchor.run,anchor,query:args.query,requested,abstracts,metadata_only:0,sources,
     complete:abstracts===requested,retrieved_utc_ms:1700000000000,providers:[
      {name:'Crossref',status:'read',returned:abstracts,hash:'c'.repeat(64)},
      {name:'OpenAlex',status:'failed',returned:0,hash:''}]}
   }
   if(cmd==='research_preview'){
    if(args.binding?.revision!==previous||args.binding.slot!==1||args.run!==prior.evidence||!accepted.includes(0))throw Error()
    return {run:args.run,ids:args.ids,hash:'d'.repeat(64),topic:'reefs',date:'2023-11-14',findings:[],cautions:[]}
   }
   if(cmd==='research_export'){
    const anchor={...proof(),count:11}
    return {anchor,source_run:window.wrongParent?'0'.repeat(32):args.run,plan_hash:args.approval,folder:'research-'+anchor.run,
     files:['Study.pdf','Briefing.pptx','Evidence.xlsx'].map((name,i)=>({name,hash:String(i).repeat(64),bytes:100}))}
   }
   if(cmd==='queue_revision'){
    if(args.previous!==previous)throw Error('Stale request')
    const anchor={...proof(),count:1}
    previous=anchor.run
    return {source:args.source,anchor,accepted:[...accepted]}
   }
   if(cmd==='queue_accept'){
    if(previous!==args.revision||accepted.includes(args.slot))throw Error('Not current')
    const reply={...args,anchor:{...proof(),count:1}}
    if(window.swap)reply.evidence='f'.repeat(32)
    else{accepted.push(args.slot);prior=reply}
    return reply
   }
   if(cmd==='queue_result'){
    if(args.revision!==previous||args.source!==0||args.slot!==1||!prior)throw Error('Stale request')
    const reply={...args,anchor:{...proof(),count:1},acceptance:prior.anchor.run,evidence:prior.evidence,
     expires_utc_ms:Date.now()+100000,text:'23'}
    switch(window.badLink){
     case 'key':reply.anchor.public_key='a'.repeat(64);break
     case 'revision':reply.revision='1'.repeat(32);break
     case 'evidence':reply.evidence=reply.acceptance;break
     case 'acceptance':reply.acceptance=reply.evidence;break
     case 'slot':reply.slot=0;break
     case 'time':reply.expires_utc_ms=Date.now()-1;break
     case 'expiry':reply.expires_utc_ms+=60000;break
     case 'text':reply.text='23\nopen mail';break
     case 'size':reply.text='-1000000';break
     case 'denied':throw Error('PRIVATE')
     case 'interrupted':await new Promise(resolve=>window.releaseLink=resolve);break
    }
    ticket=reply
    return reply
   }
   if(cmd==='launch_list')return ['Paint','Word'].map((name,i)=>({name,id:String(i).repeat(64),kind:'desktop'}))
   if(cmd==='launch_app')return {status:'accepted',name:args.id.startsWith('0')?'Paint':'Word',anchor:proof()}
   if(cmd==='notepad_preview'){
    const result=args.request.result
    if(result&&(result!==ticket.anchor.run||args.request.text!==''))throw Error('Incorrect link')
    return {display,approval:'a'.repeat(64),folder:'fixture',filename:'Swarm-test.txt',snapshot:'Verified.txt',
     result,text:result?ticket.text:args.request.text,expires_utc_ms:result?ticket.expires_utc_ms:Date.now()+10000}
   }
   if(cmd==='notepad_run')return {anchor:proof(),folder:'windows-123',saved:false,snapshot:'Verified.txt'}
   if(cmd==='host_action')return {anchor:proof(),folder:'windows-456',message:'Checked 23'}
   if(cmd==='office_preview')return {approval:'d'.repeat(64),display,folder:'fixture/office',files:['Brief.docx'],
    table:null,brief:args.request.brief,live:true,expires_utc_ms:Date.now()+10000}
   if(cmd==='office_run')return {anchor:proof(),folder:'windows-789',message:'Office file checked'}
   if(cmd==='new_thread'){previous=null;accepted=[];return}
   if(cmd==='mcp_catalog')return []
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning&&selected)
  const el=s=>p.locator(s),click=s=>el(s).click(),idle=()=>p.waitForFunction(()=>!busy&&!readingDisplays)
  const row=i=>el('.queueLine').nth(i),state=i=>row(i).locator('.queueState').textContent()
  const press=(i,n=0)=>row(i).locator('.queueSettings>.queueActions button').nth(n).click()
  const accept=i=>row(i).getByRole('button',{name:'Accept result for task '+(i+1)})
  const expand=async i=>{if(!await row(i).evaluate(e=>e.open))await row(i).locator('summary').press('Enter')}
  const goal='Open Notepad and type hello, then open Calculator and calculate 19+4, open Paint and check my inbox and open Word, Inspect Paint <b>untrusted</b>'
  const send=async()=>{
   await el('#prompt').fill(goal);await el('#prompt').press('Enter')
   await p.waitForFunction(()=>!busy&&document.querySelector('.taskQueue'))
  }
  await send()
  assert.equal(await el('.queueLine').count(),6)
  const rail=el('.queueRail')
  assert.match(await rail.textContent(),/0 of 6 accepted · 2 waiting/)
  await rail.locator('select').selectOption('1')
  assert(await row(1).evaluate(e=>e.open&&document.activeElement===e.querySelector('summary')))
  await rail.locator('button').press('Enter')
  assert(await row(0).evaluate(e=>e.open&&document.activeElement===e.querySelector('summary')))
  assert.deepEqual(await p.evaluate(()=>calls),[['queue_plan',{model:'fixture',goal,count:0}]])
  assert.equal(await el('.queueTitle small b').count(),0)
  assert.match(await state(0),/Review/)
  await expand(1)
  assert(await row(1).locator('.queueActions button').first().isDisabled())
  await expand(0)
  assert(await p.evaluate(()=>[...document.querySelectorAll('.taskQueue,.queueLine,.queueSettings')].every(e=>e.scrollWidth<=e.clientWidth+1)))
  await press(0);await idle()
  await p.evaluate(()=>{tab('chat');tab('pc')})
  await idle()
  assert.equal(await el('.queueStrip').count(),0)
  assert.equal(await p.evaluate(()=>taskQueue.capture('notepad','hello')===undefined),true)
  await p.evaluate(()=>tab('chat'));await press(0);await idle()
  assert.equal(await el('#notepadText').inputValue(),'hello')
  assert.match(await state(0),/Awaiting approval/)
  await click('#notepadRefresh');await idle()
  await el('#notepadText').fill('unrelated')
  await click('#notepadPreview');await click('#approveAccess');await idle()
  assert.match(await state(0),/Awaiting approval/)
  assert.match(await state(1),/After 1/)
  await el('#notepadText').fill('hello')
  await click('#notepadPreview');await click('#approveAccess');await idle()
  assert.match(await state(0),/Check match/)
  await click('.queueStrip button');await idle()
  assert(await row(0).locator('.queueObserved').evaluate(e=>document.activeElement===e))
  assert.equal(await rail.locator('button').textContent(),'Check result 1')
  assert.match(await rail.locator('span').innerText(),/0 of 6 accepted · 1 to check/)
  assert(await rail.evaluate(e=>{
   const a=e.getBoundingClientRect(),b=document.getElementById('stream').getBoundingClientRect()
   const target=document.querySelector('.queueObserved').getBoundingClientRect()
   return a.top>=b.top-1&&a.bottom<=target.top+1&&a.right<=b.right+1
  }))
  assert(!await row(0).locator('.queueGrid').isVisible())
  assert.equal(await state(1),'After 1')
  await p.evaluate(()=>window.swap=true)
  await accept(0).click();await idle()
  assert.equal(await state(1),'After 1')
  assert.match(await row(0).textContent(),/not confirmed/)
  await p.evaluate(()=>window.swap=false)
  const old=await accept(0).elementHandle()
  await accept(0).click();await idle()
  await old.evaluate(el=>el.click())
  assert.equal(await rail.locator('button').textContent(),'Review task 2')
  assert.doesNotMatch(await row(0).locator('.queueObserved').textContent(),/Windows will ask/)
  assert.match(await rail.locator('span').textContent(),/1 of 6 accepted/)
  assert.equal(await p.evaluate(()=>calls.filter(([c])=>c==='queue_accept').length),2)
  assert.equal(await state(1),'Review')
  await press(1);await idle()
  assert.deepEqual(await p.evaluate(()=>calls.filter(([c])=>c==='host_action')),[])
  assert.equal(await el('#expr').inputValue(),'19+4')
  await click('#calc button');await idle()
  assert.match(await state(1),/Check match/)
  await click('.queueStrip button')
  await accept(1).click();await idle()
  await expand(2);await press(2);await idle()
  assert.match(await state(2),/Awaiting approval/)
  await click('.launchOptions button');await idle()
  assert.equal(await state(2),'Check match')
  assert.equal(await state(5),'After 3')
  assert.match(await row(2).locator('.queueObserved').textContent(),/Paint.*desktop/)
  await row(2).getByRole('button',{name:'Accept result for task 3'}).click()
  assert.equal(await state(2),'Accepted by you')
  assert.equal(await state(5),'Review')
  await expand(3);await press(3);await idle()
  assert.equal(await el('#workGoal').inputValue(),'check my inbox')
  assert.equal(await el('#workJobs .laneHead select').first().inputValue(),'mcp')
  assert.deepEqual(await p.evaluate(()=>calls.filter(([c])=>c==='work_run'||c==='work_plan')),[])
  await click('.queueStrip button')
  await expand(4);await press(4);await idle()
  assert.equal(await el('#officeSource').inputValue(),'manual')
  await el('#officeWord').check()
  await el('#officeBrief').fill('Manually supplied brief')
  await click('#previewOffice');await click('#approveOffice');await idle()
  await click('.queueStrip button')
  assert.equal(await state(4),'Check match')
  assert.match(await row(4).locator('.queueObserved').textContent(),/Brief\.docx/)
  await row(4).getByRole('button',{name:'Doesn’t match'}).click()
  assert.equal(await state(4),'Review')
  await expand(5);await press(5);await idle()
  assert.equal(await el('#accessQuery').inputValue(),'Paint')
  assert.equal(await el('#accessIntent').inputValue(),'')
  assert.equal(await p.evaluate(()=>calls.filter(([c])=>c.startsWith('access_')).length),0)
  await click('.queueStrip button')
  const reset=async()=>{
   let message=''
   p.once('dialog',d=>{message=d.message();return d.accept()})
   await p.keyboard.press('Control+n')
   await p.waitForFunction(()=>!busy&&!document.querySelector('.taskQueue'))
   assert.match(message,/task queue/)
   assert.equal(await p.evaluate(()=>taskQueue.hasPlans()),false)
  }
  await reset()
  await p.evaluate(()=>{window.linkPlan=true;calls.length=0})
  await send()
  await expand(1)
  const checkbox=row(1).locator('.queueTransfer input')
  assert(await checkbox.isDisabled())
  assert(!await checkbox.isChecked())
  await expand(0);await press(0);await idle()
  await click('#calc button');await idle()
  await click('.queueStrip button');await idle()
  assert(await checkbox.isDisabled())
  await accept(0).click();await idle()
  assert(await checkbox.isEnabled())
  assert(!await checkbox.isChecked())
  assert(!await p.evaluate(()=>calls.some(([cmd,args])=>cmd==='queue_result'||cmd==='queue_revision'&&args.jobs.some(j=>j.input))))
  await checkbox.check()
  assert.equal(await row(1).locator('.queueActions button').first().textContent(),'Review linked number')
  assert.equal(await row(1).locator('input').first().isVisible(),false)
  await row(1).locator('select').nth(1).selectOption('')
  await row(1).locator('select').nth(1).selectOption('0')
  assert(!await checkbox.isChecked())
  await checkbox.check()
  for(const issue of ['key','revision','evidence','acceptance','slot','time','expiry','text','size','denied']){
   await p.evaluate(i=>window.badLink=i,issue)
   await press(1);await idle()
   assert.match(await row(1).locator('.queueWarning').textContent(),/Cannot verify/)
   assert.equal(await el('.queueStrip').count(),0)
   assert(!await p.evaluate(()=>calls.some(([cmd])=>cmd.startsWith('notepad_')&&cmd!=='notepad_status')))
  }
  const revision=await p.evaluate(()=>calls.filter(([cmd])=>cmd==='queue_revision').at(-1)[1])
  assert.deepEqual(revision.jobs[1],{tool:'notepad',after:0,subject:'',count:1,input:'calculator_result'})
  await p.evaluate(()=>window.badLink='interrupted')
  await press(1)
  await p.waitForFunction(()=>!!window.releaseLink)
  await p.evaluate(()=>{document.getElementById('stop').click();releaseLink()})
  await idle()
  assert.equal(await el('.queueStrip').count(),0)
  assert.equal(await state(1),'Review')
  await p.evaluate(()=>{window.badLink='';document.getElementById('notepadText').value=''})
  await press(1);await idle()
  assert.equal(await el('#notepadText').inputValue(),'23')
  assert(await el('#notepadText').evaluate(e=>e.readOnly))
  assert(await p.evaluate(()=>taskQueue.capture('notepad','23')===undefined))
  await click('.queueStrip button');await idle()
  assert.notEqual(await el('#notepadText').inputValue(),'23')
  assert.equal(await state(1),'Review')
  await press(1);await idle()
  await p.evaluate(()=>document.getElementById('stop').click());await idle()
  assert.equal(await el('.queueStrip').count(),0)
  assert.notEqual(await el('#notepadText').inputValue(),'23')
  assert.equal(await state(1),'Review')
  await p.evaluate(()=>tab('chat'))
  await press(1);await idle()
  await click('#notepadRefresh');await idle()
  await click('#notepadPreview');await idle()
  const request=await p.evaluate(()=>calls.filter(([cmd])=>cmd==='notepad_preview').at(-1)[1].request)
  assert.equal(request.text,'');assert.match(request.result,/^[a-f0-9]{32}$/)
  await click('#approveAccess');await idle()
  await click('.queueStrip button');await idle()
  assert.equal(await state(1),'Check match')
  await accept(1).click();await idle()
  assert.match(await rail.locator('span').textContent(),/2 of 2 accepted/)
  assert(!await rail.locator('button').isVisible())
  await reset()
  await p.evaluate(()=>window.linkPlan=false)
  await p.evaluate(()=>{window.noMemory=true;calls.length=0})
  await send()
  assert.match(await el('.queueHeader small').first().textContent(),/Manual setup/)
  assert.equal(await el('.queueLine').count(),2)
  assert.equal(await row(0).locator('input').first().inputValue(),'hello')
  assert.equal(await row(1).locator('input').first().inputValue(),'19+4')
  assert.match(await el('#messages .status').first().textContent(),/more free memory/)
  assert.equal(await el('.taskQueue').getByText('Plan receipt').count(),0)
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_plan'])
  await reset()
  await p.evaluate(()=>{
   window.noMemory=false
   window.nested=true
   window.requests=[]
   window.runGallery=async request=>{requests.push(request)}
  })
  for(const [cap,expected] of [[0,7],[2,2],[1,1]]){
   await p.evaluate(cap=>{
    document.getElementById('recommend').checked=!cap
    document.getElementById('size').value=String(cap||1)
    calls.length=0
   },cap)
   await el('#prompt').fill('Find seven pictures of bunnies then open Paint')
   await el('#prompt').press('Enter')
   await p.waitForFunction(()=>!busy&&document.querySelector('.taskQueue'))
   await expand(0)
   assert.match(await row(0).textContent(),new RegExp(expected+' image worker'))
   await press(0);await idle()
   assert.deepEqual(await p.evaluate(()=>requests.at(-1)),{query:'bunnies',count:7,workers:expected})
   assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_plan','queue_revision'])
   await reset()
  }
  await p.evaluate(()=>{window.nested=false;document.getElementById('recommend').checked=true})
  for(const variant of ['complete','partial','wrong','unsigned','export']){
   await p.evaluate(v=>{window.paperPlan=v;calls.length=0},variant)
   await el('#prompt').fill('Find sixteen studies on reefs then '+(variant==='export'?'compile a cited presentation':'open Paint'))
   await el('#prompt').press('Enter')
   await p.waitForFunction(()=>!busy&&document.querySelector('.taskQueue'))
   await expand(0)
   const count=row(0).getByLabel('Abstract target')
   assert.equal(await count.inputValue(),'16')
   assert.equal(await count.getAttribute('max'),'60')
   assert.match(await row(0).locator('.queueTitle b').textContent(),/16 abstracts/)
   await count.fill('61')
   await press(0);await idle()
   assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_plan'])
   await count.fill('3')
   await press(0);await idle()
   assert.equal(await p.evaluate(()=>calls.at(-1)[1].jobs[0].count),3)
   const reader=el('.rsReader'),target=reader.getByLabel('Abstract target')
   assert.equal(await target.inputValue(),'3')
   assert(await target.evaluate(e=>e.readOnly))
   if(variant==='complete'){
    await expand(1)
    await row(1).locator('input').first().fill('Clock')
    assert.equal(await reader.count(),0)
    assert.equal(await state(0),'Review')
    await press(0);await idle()
    assert.equal(await target.inputValue(),'3')
    assert.equal(await p.evaluate(()=>calls.filter(c=>c[0]==='queue_revision').length),2)
   }
   const collect=reader.getByRole('button',{name:'Review in Windows…'})
   await target.evaluate(e=>e.value='30')
   await collect.click();await idle()
   assert.equal(await p.evaluate(()=>calls.some(c=>c[0]==='research_collect')),false)
   await target.evaluate(e=>e.value='3')
   await collect.click();await idle()
   assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['research_collect',{query:'reefs',count:3}])
   assert.equal(await accept(0).count(),variant==='partial'||variant==='wrong'?0:1)
   assert.match(await state(1),/After 1/)
   if(variant==='complete'){
    await accept(0).click();await idle()
    assert.equal(await state(1),'Review')
   }
   if(variant==='export'){
    await expand(1)
    await accept(0).click();await idle()
    await press(1);await idle()
    await el('.queueModule').nth(1).locator('.rsExport').click()
    const dialog=el('.researchExport')
    assert(await dialog.locator('select').isDisabled())
    const preview=async()=>{
     await dialog.getByText('Review export',{exact:true}).click()
     await dialog.getByText('locators.json',{exact:false}).waitFor()
     const args=await p.evaluate(()=>calls.at(-1)[1])
     assert.deepEqual(args.ids,[1,2,3])
     assert.equal(args.binding.slot,1)
     await dialog.getByText('Save three files',{exact:true}).click();await idle()
    }
    await p.evaluate(()=>window.wrongParent=true)
    await preview()
    assert.equal(await accept(1).count(),0)
    await p.evaluate(()=>window.wrongParent=false)
    await preview()
    await dialog.getByText('Files saved',{exact:true}).waitFor()
    assert.equal(await dialog.getByText('Render slides with PowerPoint').count(),0)
    await dialog.getByText('Close',{exact:true}).click()
    await accept(1).click();await idle()
    assert.equal(await state(1),'Accepted by you')
    assert.equal(await p.evaluate(()=>calls.filter(c=>c[0]==='research_collect').length),1)
   }
   await reset()
  }
  await p.evaluate(()=>window.paperPlan=null)
  await p.evaluate(()=>{window.invalid=true;calls.length=0})
  await send()
  assert.equal(await el('.queueLine').count(),2)
  assert.equal(await el('.queueLine select').first().inputValue(),'unsupported')
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_plan'])
  await reset()
  await p.evaluate(()=>{window.failed=true;calls.length=0})
  await send()
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_plan'])
  assert.match(await el('.queueHeader small').first().textContent(),/Manual setup/)
  await reset()
  await p.evaluate(()=>{chooseModel(null);calls.length=0})
  await send()
  assert.deepEqual(await p.evaluate(()=>calls),[])
  for(const [tool,value] of [['research','ocean waves'],['local','notes']]){
   await row(0).locator('select').first().selectOption(tool)
   await row(0).locator('input').first().fill(value);await press(0)
   assert(await el(tool==='local'?'.findPanel':'.rsReader').isVisible())
  }
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['queue_revision','queue_revision'])
  assert.equal(await p.evaluate(()=>calls[0][1].source),null)
  assert.equal(await p.evaluate(()=>calls[1][1].previous.length),32)
  assert.deepEqual(errors,[])
  console.log('PASS queue, staged approval, exact observation, reset, manual fallback',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
