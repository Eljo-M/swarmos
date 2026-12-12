// SPDX-License-Identifier: MIT
// Browser-only simulation of the native boundary, without servers or inference.
'use strict'
const path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,serviceWorkers:'block',reducedMotion:'reduce'})
 const errors=[]
 p.setDefaultTimeout(4700)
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
  const models=[{id:'A',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1},
    {id:'B',label:'Worker',provider:'Bundled',bytes:933000000,parts:1},
    {id:'C',label:'Reviewer',provider:'OpenAI',bytes:0,parts:1}]
  let job
  const anchor=(n=1)=>({v:1,run:String(n).padStart(32,'a'),count:8,public_key:'f'.repeat(64),final_hash:'d'.repeat(64),nonce:'1'.repeat(64)})
  const listeners={}
  window.__TAURI__={event:{listen:async(name,fn)=>{listeners[name]=fn;return ()=>{}}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return models
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='displays'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='converse'){
    const split=!!args.routes
    const caution=(text,role='Reviewer',request_id=args.requestId,stage='quality')=>
     listeners['agent-progress']({payload:{request_id,role,stage,text}})
    caution('Wrong request.','Reviewer','f'.repeat(32))
    caution('Wrong role.','Worker')
    caution('<img src=x>')
    caution('a'.repeat(241))
    caution('Bad\nmessage')
    if(split)caution('','Reviewer',args.requestId,'output_limit')
    caution('The reviewer used your request alone. The worker drafts were incomplete, too long or needed review.')
    caution('Extra warning.')
    const emit=(phase,backend,slots,cpu_percent,reused=false,request_id=args.requestId)=>{
     listeners['agent-progress']({payload:{request_id,role:'Runtime',stage:'ready',text:backend,
      runtime:{phase,backend,slots,cpu_percent,reused,elapsed_ms:2222,ready_utc_ms:4222}}})
    }
    if(split){
     emit('Planner','CPU',2,60,false,'a'.repeat(32))
     emit('Planner','<img src=x>',1,70)
     emit('Planner','CPU',9,65)
     emit('Planner','CPU',1,60)
     emit('Worker','Vulkan0',2,45,true)
     caution(JSON.stringify([{role:'Writer',task:'Create a schedule'}]),'Coordinator',args.requestId,'assigned')
     caution('','agent1',args.requestId,'working')
     window.workerLabel=document.querySelector('.turnLive').textContent
     caution('Brief','agent1',args.requestId,'done')
     emit('Planner','CPU',2,65)
     emit('Reviewer','Online',1,65)
     emit('Reviewer','Online',null,null)
    }else emit('Solo','Server',null,null)
    return {id:'turn',model:split?'Reviewer':'Local',prompt:args.prompt,answer:'**Final** <img src=x>',agents:split?[{role:'Writer',task:'Create a schedule',output:'Brief'}]:[],anchor:anchor(),
     role_usage:split?models.map((m,i)=>({role:['Planner','Worker','Reviewer'][i],model:m.label,provider:m.provider,calls:1})):undefined}
   }
   if(cmd==='work_plan')return {jobs:[{tool:'report',role:'Writer',task:'Write the schedule',after:null}],note:'Proposal',anchor:anchor(2)}
   if(cmd==='work_preview'){
    job={jobs:args.jobs,folder:'fixture',plan_hash:'e'.repeat(64),files:['result.md'],model_label:args.model,note:'Preview only'}
    return job
   }
   if(cmd==='work_run')return {anchor:anchor(3),folder:job.folder,plan_hash:job.plan_hash,complete:true,
    results:[{slot:0,role:'Writer',tool:'report',file:job.files[0],text:'Test <img src=x>'+('A'.repeat(2400)),hash:'a'.repeat(64)}],message:'Saved'}
   if(cmd==='work_critique'){
    if(window.pause)await new Promise(r=>window.resume=r)
    return {model:'Reviewer',slot:0,source_run:window.wrong?'other':anchor(3).run,excerpted:true,text:'**Review** <img src=x>',anchor:anchor(4)}
   }
   if(cmd==='halt')return
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 const el=s=>p.locator(s),id=n=>el('#'+n),click=n=>id(n).click()
 const idle=()=>p.waitForFunction(()=>!busy&&!scanning)
 const scope=()=>p.evaluate(()=>roleUI.current())
 const last=()=>p.evaluate(()=>calls.at(-1))
 const send=async mode=>{
  await id('prompt').fill('Suggest a schedule for a community seed swap.')
  await id('mode').selectOption(mode)
  await click('send');await idle()
 }
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning&&selected)
  await click('library');await click('showRoles')
  await id('roleWorker').selectOption('B')
  await id('roleReviewer').selectOption('C')
  assert.match(await id('roleBound').innerText(),/charges/i)
  assert(await p.evaluate(()=>['roleModels','picker','roleFields'].every(n=>$(n).scrollWidth<=$(n).clientWidth+1)))
  await click('close');assert.equal(await scope(),null)
  await click('library');await click('showRoles')
  assert.equal(await id('roleWorker').inputValue(),'A')
  await id('roleWorker').selectOption('B');await id('roleReviewer').selectOption('C')
  await click('roleApply')
  const split={planner:'A',worker:'B',reviewer:'C'}
  assert.deepEqual(await scope(),split)
  assert.equal(await p.evaluate(()=>calls.length),0)
  await send('swarm')
  const [name,data]=await last()
  assert.equal(name,'converse')
  assert.deepEqual(data.routes,split);assert.equal(data.model,'A')
  assert.match(data.requestId,/^[a-f0-9]{32}$/)
  assert.deepEqual(await el('#messages .answerCheck').allTextContents(),[
   'The model reached its output limit. This reply may be incomplete.',
   'The reviewer used your request alone. The worker drafts were incomplete, too long or needed review.'])
  assert.doesNotMatch(await el('#messages .body').last().textContent(),/reviewer used/)
  assert.equal(await el('.roleUsage .roleCredit').count(),3)
  assert.match(await el('.roleUsage summary').innerText(),/3 model requests/)
  assert.deepEqual(await el('.runtimeStage b').allTextContents(),['Planner · CPU','Worker · Vulkan0','Reviewer · Online route'])
  assert.match(await p.evaluate(()=>window.workerLabel),/Worker · Worker · 1 working/)
  assert.equal(await el('.turnLive').count(),0)
  assert.equal(await el('.assignments .workerModel').textContent(),'Worker · Worker')
  assert.equal(await el('#members .workerModel').textContent(),'Worker · Worker')
  assert.match(await el('.runtimeStage').nth(1).textContent(),/2 slots · 2.2 s setup · 45% CPU cap · Runner reused/)
  assert.doesNotMatch(await el('.runtimeStage').last().textContent(),/CPU|slot|Runner/)
  assert.doesNotMatch(await id('modelInfo').textContent(),/Vulkan|Online route/)
  await send('single')
  assert.equal(await el('#messages .answerCheck').count(),2)
  assert.equal(await id('sizing').isVisible(),false)
  assert.match(await el('.runtimeStage').last().textContent(),/Solo · Server route.*Route setup only/)
  assert(!Object.hasOwn((await last())[1],'routes'))
  assert.equal(await el('#messages img').count(),0)
  await id('prompt').fill('Prepare material for the community seed swap.')
  await click('planWork');await idle()
  assert.equal((await last())[0],'work_plan')
  assert.equal((await last())[1].split,true)
  assert.equal((await last())[1].model,'A')
  await click('workPreview')
  await p.waitForFunction(()=>$('workConfirm').open)
  assert.equal((await last())[1].model,'B')
  assert.equal((await last())[1].split,true)
  await click('workRun');await idle()
  await click('askReviewer')
  assert.equal((await last())[0],'work_run')
  assert.equal(await id('critiqueExcerpt').textContent().then(t=>t.length),2300)
  assert.match(await id('critiqueScope').innerText(),/Charges/)
  await p.evaluate(()=>window.wrong=true)
  await click('critiqueStart');await idle()
  assert.match(await id('critiqueStatus').innerText(),/unavailable/)
  assert(await id('critiqueText').isHidden())
  await p.evaluate(()=>{window.wrong=false;window.pause=true})
  await click('critiqueStart')
  await p.waitForFunction(()=>!!window.resume)
  await click('critiqueCancel')
  await p.evaluate(()=>{window.pause=false;resume()});await idle()
  assert.match(await id('critiqueStatus').innerText(),/Stopped/)
  assert(await id('critiqueText').isHidden())
  await click('critiqueStart');await idle()
  assert.deepEqual(await last(),['work_critique',{model:'C',slot:0,run:'3'.padStart(32,'a')}])
  assert.match(await id('critiqueText').textContent(),/Review/)
  assert.equal(await el('#critique img').count(),0)
  assert(await id('critiqueReceipt').isVisible())
  await click('critiqueClose')
  await click('askReviewer')
  assert(await id('critiqueStart').isHidden())
  await click('critiqueClose')
  await p.evaluate(()=>{catalog.delete('C');listModels()})
  assert.equal(await scope(),null)
  assert.equal(await p.evaluate(()=>selected),null)
  assert.deepEqual(errors,[])
  console.log('PASS role choices, handoffs, critique and Stop',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const w of [390,840,1330])for(const l of [false,true])await check(browser,w,l)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
