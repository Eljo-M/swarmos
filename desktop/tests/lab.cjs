// SPDX-License-Identifier: MIT
// Real renderer, synthetic IPC and screenshots. No app code is executed.
'use strict'
const path=require('node:path'),assert=require('node:assert/strict')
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
  window.calls=[]
  let seq=0
  const listen={},model={id:'only-local',provider:'Bundled',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',bytes:409000000,parts:1}
  const token=()=>(++seq).toString(16).padStart(32,'0')
  const anchor=(count=5,run=token())=>({v:1,run,count,nonce:run.padStart(64,'a'),final_hash:run.padStart(64,'b'),public_key:light?'c'.repeat(64):'04'+'c'.repeat(128)})
  let preview,exportRun,recording
  window.copied=[]
  Object.defineProperty(navigator,'clipboard',{value:{writeText:async t=>{
   if(fault==='clipboard')throw Error('Clipboard unavailable')
   copied.push(t)
  },readText(){throw Error('Unexpected clipboard read')}}})
  const digest=async s=>Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(s))),x=>x.toString(16).padStart(2,'0')).join('')
  const draft=goal=>({goal,
   html:'<!doctype html>\n<html lang="en">\n<head>\n<link rel="stylesheet" href="style.css">\n<script src="app.js" defer></script>\n</head>\n<body><button id="add">Add</button><p id="out">0</p></body>\n</html>',
   css:'body { color: #18452a; }',js:'window.unwanted=true',
   steps:[{op:'click',id:'add',text:''},{op:'text',id:'out',text:'1'}]})
  const screen=(width,height)=>{
   const canvas=document.createElement('canvas');canvas.width=width;canvas.height=height
   const g=canvas.getContext('2d');g.fillStyle='#e9edfa';g.fillRect(0,0,width,height)
   g.fillStyle='#242331';g.font='32px sans-serif';g.fillText('Synthetic test capture',20,92)
   return canvas.toDataURL('image/png').split(',')[1]
  }
  window.__TAURI__={event:{listen:async(k,f)=>{listen[k]=f;return()=>{}}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [model]
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays'||cmd==='online_saved')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(['halt','new_thread','reveal'].includes(cmd))return
   if(cmd==='lab_export'){
    const pin=anchor(5,exportRun)
    if(fault==='reuse')pin.run=args.run
    if(fault==='wrongId')pin.run=token()
    if(fault==='signer')pin.public_key='d'.repeat(64)
    return {anchor:pin,folder:fault==='folder'?'unexpected':'lab-'+pin.run,files:['index.html','style.css','app.js']}
   }
   const evt=(role,stage,id=args.requestId)=>listen['lab-progress']({payload:{role,stage,request_id:id}})
   const parent=args.parent
   if(cmd==='lab_generate'){
    if(fault==='limit')throw Error('The local model ran out of space. Try a smaller app or edit the source manually.')
    if(fault==='large')throw Error('This project exceeds the local repair context. Edit the source and rerun its checks.')
    const d=draft(args.goal)
    if(parent){d.js='document.getElementById("add").onclick = () => document.getElementById("out").textContent="1"'
     if(fault==='checks')d.steps[1].text='0'}
    if(fault==='markup')d.html+='<div>untrusted</div>'
    evt(parent?'Repair':'Planner','working');evt('Mobile','failed');evt('Interface','working','f'.repeat(32))
    if(fault==='late')await new Promise(r=>window.finish=r)
    evt(parent?'Repair':'Planner','done')
    const targets=parent?[]:[{step:0,from:'step1',to:fault==='wrongTarget'?'other':'add'},{step:1,from:'out',to:null}]
    return {draft:d,parent,targets,draft_hash:fault==='draft'?'8'.repeat(64):await digest(JSON.stringify(d)),model:model.label,anchor:anchor(parent?3:7)}
   }
   if(cmd==='lab_preview'){
    if(fault==='offline')throw Error('Unknown preview SECRET_FAKE_PATH')
    const value={run:token(),draft_hash:await digest(JSON.stringify(args.draft)),plan_hash:'a'.repeat(64),policy:'c'.repeat(64)}
    if(fault==='wrongPreview')value.draft_hash='a'.repeat(64)
    if(fault==='shortPreview')value.plan_hash='b'.repeat(63)
    if(fault==='delayedPreview')await new Promise(resolve=>window.openPreview=resolve)
    preview={args:JSON.stringify(args),value}
    return value
   }
   if(cmd==='lab_replay'){
    if(window.revoked||args.run!==recording?.anchor.run)throw Error('Revoked PRIVATE')
    return structuredClone(recording)
   }
   if(cmd==='lab_test'){
    if(JSON.stringify(args)!==preview?.args)throw Error('Incorrect approval or request ID')
    const pin=preview.value
    preview=null
    evt('Mobile','working');evt('Desktop','working')
    if(fault==='late')await new Promise(r=>window.finish=r)
    if(fault==='guest')throw Error('Unknown WSL guest SECRET_FAKE_PATH')
    if(fault==='secret')throw Error('Remove possible credentials from the project.')
    const d=args.draft,seats=[]
    for(const [slot,width,height] of [[0,1100,720],[1,390,780]]){
     const results=[]
     for(const s of d.steps){
      const mismatch=slot===1&&s.op==='text'&&fault==='fail'
      const box=s.op==='click'?[5,14,98,20]:[width-81,height-36,81,36]
      results.push({op:s.op,id:s.id,ok:!mismatch,actual_hash:s.op==='click'?null:await digest(mismatch?'0':s.text),box})
     }
     const failed=results.findIndex(r=>!r.ok)
     seats.push({slot,width,height,elapsed_ms:310+slot*8,code:failed>=0?'mismatch':'pass',step:failed>=0?failed:null,results,image:screen(width,height)})
     evt(slot?'Mobile':'Desktop',failed>=0?'failed':'done')
    }
    if(fault==='hash')seats[0].results[1].actual_hash='e'.repeat(64)
    if(fault==='box')seats[1].results[0].box=[0,0,400,18]
    if(fault==='swap')seats.reverse()
    if(fault==='image')seats[0].image=seats[1].image
    if(fault==='extraFrame')Object.assign(seats[1],{code:'script',results:[]})
    if(fault==='incomplete')seats[0].results.pop()
    if(fault==='timeout')Object.assign(seats[1],{code:'timeout',step:null,results:[],image:null})
    if(fault==='missing')for(const s of seats)Object.assign(s,{code:'missing',step:0,results:[{...s.results[0],ok:false,box:null,actual_hash:null}]})
    const passed=seats.every(s=>s.code==='pass')
    exportRun=passed?token():null
    const response={seats,passed,export_run:fault==='badExport'?pin.run:exportRun,parent,
     anchor:anchor(4+seats.reduce((n,s)=>n+s.results.length,0),fault==='run'?token():pin.run),
     plan_hash:fault==='plan'?'b'.repeat(64):pin.plan_hash,
     policy:fault==='policy'?'a'.repeat(64):fault==='shortPolicy'?'b'.repeat(63):pin.policy,
     draft_hash:await digest(JSON.stringify(d))}
    if(fault==='fail'){
     response.replay_version=1
     const {anchor,plan_hash,draft_hash,policy}=response
     recording={anchor,plan_hash,draft_hash,policy,version:1,seats:seats.map(({slot,width,height,elapsed_ms,results,image})=>({
      slot,width,height,elapsed_ms,events:results.map(({op,id,ok,box},step)=>({step,op,id,ok,box,
       elapsed_ms:step*100+slot,image,point:op==='click'?[10,24]:null}))
     }))}
    }
    return response
   }
   throw Error('Unexpected '+cmd)
  }}}
  window.fault=''
 },light)
 const el=id=>p.locator('#'+id),click=id=>el(id).click(),idle=()=>p.waitForFunction(()=>!busy&&!scanning)
 const pick=value=>p.evaluate(v=>window.fault=v,value),last=()=>p.evaluate(()=>calls.at(-1))
 const goal='Build me an app that adds one to a counter'
 const accept=()=>p.once('dialog',d=>d.accept())
 const test=async fault=>{await pick(fault);await click('labReview');await click('labRun');await idle()}
 const fits=async()=>assert(await p.evaluate(()=>['lab','labSteps','labReport','labProgress'].every(k=>$(k).scrollWidth<=$(k).clientWidth+1)))
 try{
  await p.goto(url+'index.html')
  await p.waitForFunction(()=>!scanning&&!!selected)
  await p.locator('[data-tab="lab"]').click()
  assert.equal(await el('labGoal').inputValue(),'')
  assert.equal(await el('labhtml').inputValue(),'')
  await fits()
  await p.locator('[data-tab="chat"]').click()
  await el('prompt').fill(goal)
  await el('prompt').press('Enter')
  assert.equal(await el('labGoal').inputValue(),goal)
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await p.evaluate(()=>{window.userModel=selected;chooseModel({id:'remote',label:'API',provider:'OpenAI',bytes:4000,parts:1})})
  assert(await el('labGenerate').isDisabled())
  await p.evaluate(()=>chooseModel(userModel))
  await pick('draft');await click('labGenerate');await idle()
  assert.equal(await el('labhtml').inputValue(),'')
  await pick('wrongTarget');await click('labGenerate');await idle()
  assert.equal(await el('labhtml').inputValue(),'')
  await pick('');await click('labGenerate');await idle()
  assert.equal(await p.locator('#labSteps .labBinding').count(),2)
  assert.match(await p.locator('#labSteps .labBinding').first().innerText(),/#step1 to #add/)
  assert.match(await p.locator('#labSteps .labBinding.labIssue').innerText(),/No clear match/)
  assert.equal((await last())[0],'lab_generate')
  assert.match((await last())[1].requestId,/^[a-f0-9]{32}$/)
  assert.equal((await last())[1].parent,null)
  assert.equal(await el('labProgress').textContent(),'Planner · Finished')
  assert.equal(await el('labSteps').locator('.labStep').count(),2)
  assert.equal(await p.locator('#lab iframe,#lab script,#lab img').count(),0)
  await el('labDraftPins').locator('summary').click()
  assert.deepEqual(await p.evaluate(()=>copied),[])
  await el('labDraftPins').getByRole('button',{name:'Copy generation pin'}).click()
  const generated=await p.evaluate(()=>JSON.parse(copied.at(-1)))
  assert.deepEqual(Object.keys(generated),['anchor','draft_hash','model'])
  assert.equal(generated.model,'Qwen2.5-0.5B-Instruct-Q4_K_M')
  await el('labDraftPins').locator('summary').click()
  await fits()
  await p.locator('[data-tab="chat"]').click()
  await el('prompt').fill('Build me an app that tells the time')
  p.once('dialog',d=>d.dismiss());await el('prompt').press('Enter')
  assert.equal(await el('labGoal').inputValue(),goal)
  assert.match(await el('prompt').inputValue(),/tells the time/)
  await p.locator('[data-tab="lab"]').click()
  await click('labReview')
  await el('labPlanReview').locator('summary').click()
  await el('labPlanReview').getByRole('button',{name:'Copy plan hash'}).click()
  assert.equal(await p.evaluate(()=>copied.at(-1)),'a'.repeat(64))
  await p.keyboard.press('Escape')
  assert.equal((await last())[0],'lab_preview')
  if(width===840){
   for(const fault of ['wrongPreview','shortPreview','offline']){
    await pick(fault);await click('labReview');await p.waitForFunction(()=>!!$('labPlanStatus')?.textContent.includes('review')&&!$('labPlanStatus').textContent.startsWith('Preparing'))
    assert(await el('labRun').isDisabled())
    assert.doesNotMatch(await el('labConfirm').innerText(),/SECRET_FAKE_PATH/)
    await p.keyboard.press('Escape')
   }
   await pick('delayedPreview');await click('labReview')
   await p.waitForFunction(()=>!!window.openPreview)
   assert(await el('labRun').isDisabled())
   await p.keyboard.press('Escape')
   await p.evaluate(()=>openPreview())
   await p.waitForFunction(()=>!$('labConfirm'))
   assert.equal(await p.evaluate(()=>calls.filter(([k])=>k==='lab_test').length),0)
  }
  await test('guest')
  assert.match(await el('labStatus').innerText(),/WSL/)
  assert.doesNotMatch(await el('lab').textContent(),/SECRET_FAKE_PATH/)
  if(width===1330)for(const fault of ['box','hash','incomplete','swap','image','extraFrame','policy','plan','run','shortPolicy','badExport']){
   await test(fault)
   assert.equal(await el('labReport').textContent(),'')
   assert.match(await el('labStatus').innerText(),/did not match/)
  }
  await test('fail')
  assert(await el('labReview').isDisabled())
  assert(await p.evaluate(()=>document.activeElement.matches('#labReport h2')))
  assert.equal(await el('labExport').count(),0)
  assert.match(await el('labReport').textContent(),/Step 2 · Unexpected result/)
  assert.match(await el('labReport').locator('.labFixes').innerText(),/Mobile · Unexpected result · Step 2 · Check text #out/)
  assert.match(await el('labReport').locator('.labFixes').innerText(),/Expected "1"/)
  await el('labReport').getByRole('button',{name:'Inspect app.js'}).press('Enter')
  assert.equal(await p.evaluate(()=>document.activeElement.id),'labjs')
  assert.equal(await el('labReport').locator('img').count(),2)
  const pins=el('labReport').locator('.labPins')
  await pins.locator('summary').click()
  await pins.getByRole('button',{name:'Copy test pin'}).click()
  const failed=await p.evaluate(()=>JSON.parse(copied.at(-1)))
  assert.deepEqual(Object.keys(failed),['anchor','plan_hash','draft_hash','policy'])
  assert.equal(failed.draft_hash,generated.draft_hash)
  assert.equal(failed.policy,'c'.repeat(64))
  assert.equal(failed.plan_hash,'a'.repeat(64))
  await pins.locator('summary').click()
  assert(await el('labGoal').evaluate(el=>el.readOnly))
  assert(await el('labAdd').isDisabled())
  await fits()
  const inspect=el('labReport').getByRole('button',{name:'Inspect targets'})
  const seats=el('labReport').locator('.labSeat')
  const assertTarget=async (root,expected)=>{
   const geom=await root.evaluate(p=>{
    const target=p.querySelector('.labTarget'),image=p.querySelector('img')
    const t=target.getBoundingClientRect(),i=image.getBoundingClientRect()
    const x=image.naturalWidth/i.width,y=image.naturalHeight/i.height
    return {bounds:[(t.x-i.x)*x,(t.y-i.y)*y,t.width*x,t.height*y].map(Math.round),
     visible:!target.hidden&&i.width>20&&i.height>20,animations:target.getAnimations().length}
   })
   assert.deepEqual(geom,{bounds:expected,visible:true,animations:0})
  }
  const beforeInspect=await p.evaluate(()=>calls.length)
  assert.equal(await el('labReport').locator('.labTarget:visible').count(),0)
  await inspect.press('Enter')
  assert.match(await el('labReport').locator('.labInspect').textContent(),/Final screenshots.*earlier target bounds/)
  assert.match(await seats.last().locator('.labStepInfo').textContent(),/Check text #out.*Failed/)
  await assertTarget(seats.first(),[1019,684,81,36])
  await assertTarget(seats.last(),[309,744,81,36])
  await seats.first().getByRole('button',{name:'Desktop previous step'}).press('Enter')
  await assertTarget(seats.first(),[5,14,98,20])
  await assertTarget(seats.last(),[309,744,81,36])
  await fits()
  await el('labReport').locator('.labFrame').first().press('Enter')
  await assertTarget(p.locator('.labDialog'),[5,14,98,20])
  await p.locator('.labDialog').getByRole('button',{name:'Actual size'}).click()
  assert.equal(await p.locator('.labDialog img').evaluate(img=>img.getBoundingClientRect().width),1100)
  await p.locator('.labDialog .labTrace button').last().press('ArrowRight')
  await assertTarget(p.locator('.labDialog'),[1019,684,81,36])
  assert(await p.locator('.labZoom').evaluate(z=>{
   const b=z.getBoundingClientRect(),target=z.querySelector('.labTarget').getBoundingClientRect()
   return target.right<=b.left+z.clientWidth+1&&target.bottom<=b.top+z.clientHeight+1
  }))
  await p.locator('.labDialog .labTrace button').last().press('Home')
  assert(await p.locator('.labZoom').evaluate(z=>!z.scrollLeft&&!z.scrollTop))
  await p.keyboard.press('Escape')
  await p.waitForFunction(()=>!document.querySelector('.labDialog'))
  assert(await p.evaluate(()=>document.activeElement.matches('.labFrame')))
  await assertTarget(seats.first(),[5,14,98,20])
  assert.equal(await p.evaluate(()=>calls.length),beforeInspect)
  const replay=el('labReport').getByRole('button',{name:'Replay recorded steps'})
  await replay.press('Enter')
  await p.locator('.labReplay .lrPair').waitFor()
  assert.deepEqual(await last(),['lab_replay',{run:failed.anchor.run}])
  assert.equal(await p.locator('.labReplay .lrStill svg').count(),2)
  await p.keyboard.press('Escape')
  await p.waitForFunction(()=>!document.querySelector('.labReplay'))
  assert(await replay.evaluate(b=>document.activeElement===b))
  await pick('checks');await click('labGenerate');await idle()
  assert.match(await el('labjs').inputValue(),/unwanted/)
  await pick('markup');await click('labRepair');await idle()
  assert.doesNotMatch(await el('labhtml').inputValue(),/untrusted/)
  assert.match(await el('labStatus').textContent(),/did not match/)
  const parent=(await last())[1].parent
  assert.match(parent,/^[a-f0-9]{32}$/)
  await pick('');await click('labRepair');await idle()
  assert.match(await el('labjs').inputValue(),/onclick/)
  assert(await el('labjs').isVisible())
  assert(await el('labReview').isEnabled())
  const count=await p.evaluate(()=>calls.length)
  p.once('dialog',d=>d.dismiss());await click('labRepair');await idle()
  assert.equal(await p.evaluate(()=>calls.length),count)
  await test('')
  assert.equal((await last())[1].parent,parent)
  assert.match(await el('labReport').textContent(),/Both browsers passed/)
  assert.equal(await p.locator('.labHistory>details').count(),1)
  const first=p.locator('.labHistory>details').first()
  await first.locator('summary').first().click()
  assert.equal(await replay.count(),0)
  const savedReplay=first.getByRole('button',{name:'Replay recorded steps'})
  await savedReplay.click()
  await p.locator('.labReplay .lrPair').waitFor()
  await p.keyboard.press('Escape')
  await p.waitForFunction(()=>!document.querySelector('.labReplay'))
  await p.evaluate(()=>window.revoked=true)
  await savedReplay.click()
  await p.locator('.labReplay').getByText(/Unable to verify/).waitFor()
  assert.equal(await p.locator('.labReplay img').count(),0)
  assert.doesNotMatch(await p.locator('.labReplay').textContent(),/PRIVATE/)
  await p.keyboard.press('Escape')
  await p.waitForFunction(()=>!document.querySelector('.labReplay'))
  await assertTarget(first.locator('.labSeat').first(),[5,14,98,20])
  await first.getByRole('button',{name:'Mobile previous step'}).press('Enter')
  await assertTarget(first.locator('.labSeat').last(),[5,14,98,20])
  assert.equal(await el('labReport').locator('.labTarget:visible').count(),0)
  await first.locator('.labPins summary').click()
  await first.getByRole('button',{name:'Copy test pin'}).click()
  assert.deepEqual(await p.evaluate(()=>JSON.parse(copied.at(-1))),failed)
  await first.locator('summary').first().click()
  assert.equal(await p.evaluate(()=>!!window.unwanted),false)
  await fits()
  for(const problem of ['signer','folder','reuse','wrongId']){
   await pick(problem);await click('labExport');await idle()
   assert.equal(await el('labExport').innerText(),'Save project…')
  }
  await pick('');await click('labExport');await idle()
  assert.equal((await last())[0],'lab_export')
  await click('labExport')
  assert.equal((await last())[0],'reveal')
  assert.match((await last())[1].kind,/^lab-[a-f0-9]{32}$/)
  const folder=(await last())[1].kind
  await pins.locator('summary').click()
  await pins.getByRole('button',{name:'Copy export pin'}).click()
  const exported=await p.evaluate(()=>JSON.parse(copied.at(-1)))
  assert.deepEqual(Object.keys(exported),['anchor'])
  assert.equal(folder,'lab-'+exported.anchor.run)
  await pick('clipboard');await pins.getByRole('button',{name:'Copy export pin'}).click()
  assert(await p.evaluate(()=>document.activeElement.classList.contains('labPinText')&&document.activeElement.selectionEnd===document.activeElement.value.length))
  await pins.locator('summary').click()
  await click('labFork')
  assert(await el('labAdd').isEnabled())
  const past=p.locator('.labHistory details').first()
  await past.locator('summary').first().click()
  await past.getByRole('button',{name:'Open project ↗'}).click()
  assert.equal((await last())[0],'reveal')
  await test('timeout')
  assert.equal((await last())[1].parent,null)
  assert.match(await el('labReport').textContent(),/No screenshot returned.*Timed out/)
  await inspect.click()
  assert.equal(await seats.last().locator('.labTarget,.labTrace').count(),0)
  await pick('large');await click('labRepair');await idle()
  assert.match(await el('labStatus').innerText(),/too large/)
  assert(await el('labGenerate').isDisabled())
  assert(await el('labRepair').isDisabled())
  await click('labTabhtml');await el('labhtml').fill('<html>edited</html>')
  assert(await el('labReview').isEnabled())
  await click('labFork')
  await test('missing')
  const fix=el('labReport').locator('.labFixes')
  assert.equal(await fix.locator('.labFix').count(),1)
  assert.equal(await inspect.count(),0)
  assert.equal(await el('labReport').locator('.labTarget:visible').count(),0)
  assert.match(await fix.innerText(),/Both views · Element missing · Step 1 · Click #add/)
  assert.match(await fix.innerText(),/only revise app.js.*Edit as new/)
  const prior=await p.evaluate(()=>calls.length)
  await fix.getByRole('button',{name:'Inspect index.html'}).press('Enter')
  assert.equal(await p.evaluate(()=>document.activeElement.id),'labhtml')
  assert.equal(await p.evaluate(()=>calls.length),prior)
  assert(await el('labReview').isDisabled())
  await click('labFork')
  await pick('late');await click('labReview');await click('labRun')
  await p.waitForFunction(()=>!!window.finish)
  await p.keyboard.press('Escape')
  await p.evaluate(()=>finish())
  await idle()
  assert.equal(await el('labReport').textContent(),'')
  assert.match(await el('labStatus').innerText(),/Stop requested/)
  accept();await click('newchat');await idle()
  assert.equal(await el('labGoal').inputValue(),'')
  assert.equal(await el('labhtml').inputValue(),'')
  assert.equal(await p.locator('#lab img').count(),0)
  assert.equal(await p.locator('#lab .labStats').getByText('Draft receipt').count(),0)
  await p.locator('[data-tab="lab"]').click()
  await el('labGoal').fill('Build a counter with one button')
  await pick('limit');await click('labGenerate');await idle()
  assert.match(await el('labStatus').innerText(),/output limit/)
  await pick('late');await click('labGenerate')
  await p.waitForFunction(()=>busy==='Generating app')
  await p.keyboard.press('Escape')
  await p.evaluate(()=>finish())
  await idle()
  assert.equal(await el('labhtml').inputValue(),'')
  await p.evaluate(()=>chooseModel(null))
  await el('labhtml').fill('<!doctype html><html><head><link rel="stylesheet" href="style.css"><script src="app.js" defer></script></head><body><p id="out">1</p></body></html>')
  await click('labTabcss');await el('labcss').fill('body { color: navy; }')
  await click('labTabjs');await el('labjs').fill('window.unwanted=true')
  await click('labAdd')
  const row=el('labSteps').locator('.labStep')
  await row.locator('input').fill('out')
  await row.locator('textarea').fill('1')
  await click('labAdd')
  await row.last().locator('select').selectOption('click')
  await row.last().locator('input').fill('add')
  await row.last().locator('[title="Move up"]').press('Enter')
  assert.equal(await row.first().locator('input').inputValue(),'add')
  await row.first().locator('[title="Remove step"]').press('Enter')
  assert.equal(await row.count(),1)
  if(width===320||width===1330){
   const js=await el('labjs').inputValue()
   await el('labjs').fill('é'.repeat(24577))
   await click('labTabcss');await click('labReview')
   assert.equal(await p.evaluate(()=>document.activeElement.id),'labjs')
   assert.equal(await el('labjs').getAttribute('aria-invalid'),'true')
   assert.match(await el('labStatus').innerText(),/app\.js/)
   await el('labjs').fill('a'.repeat(49152))
   await click('labWrap')
   assert.equal(await el('labWrap').getAttribute('aria-pressed'),'true')
   assert(await el('labjs').evaluate(n=>n.scrollWidth<=n.clientWidth+1))
   await click('labReview')
   const script=el('labConfirm').locator('details').nth(2)
   await script.locator('summary').press('Enter')
   await p.keyboard.press('Tab')
   assert(await p.evaluate(()=>document.activeElement.matches('#labConfirm pre')))
   assert.equal(await script.locator('pre').textContent(),'a'.repeat(49152))
   assert(await el('labConfirm').evaluate(n=>n.scrollWidth<=n.clientWidth+1))
   await p.keyboard.press('Escape')
   await el('labjs').fill(js)
   await row.locator('input').fill('#wrong')
   await click('labReview')
   assert(await p.evaluate(()=>document.activeElement.matches('#labSteps input')))
   await row.locator('input').fill('out')
   await test('secret')
   assert.match(await el('labStatus').innerText(),/credentials/)
  }
  await click('labReview')
  await p.evaluate(()=>{$('labjs').value='window.unwanted=false'})
  await click('labRun')
  assert.match(await el('labStatus').textContent(),/changed/)
  await test('')
  assert.deepEqual((await last())[1].draft.steps,[{op:'text',id:'out',text:'1'}])
  assert.match(await el('labReport').textContent(),/Both browsers passed/)
  assert.equal(await pins.getByRole('button',{name:'Copy generation pin',includeHidden:true}).count(),0)
  assert.equal(await p.evaluate(()=>!!window.unwanted),false)
  await fits()
  assert.equal(await p.evaluate(()=>calls.some(([k])=>!['lab_generate','lab_preview','lab_test','lab_replay','lab_export','reveal','halt','new_thread'].includes(k))),false)
  assert.deepEqual(errors,[])
  console.log('PASS local build review, repair, two captures, boundaries, stop, save and reset',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||(process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
