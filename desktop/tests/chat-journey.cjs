// SPDX-License-Identifier: MIT
// Exercise real Chat controls using a deferred local bridge. No model, WSL or file access.
const path=require('node:path'), assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'
const request='Make a schedule for a seed swap at Cedar Hall on Saturday. Include setup, exchange and cleanup.'
async function check(browser,width,height,light){
 const p=await browser.newPage({offline:true,viewport:{width,height},serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 p.setDefaultTimeout(5000)
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
  const u=r.request().url(),file=u.slice(base.length)
  if(!u.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){errors.push(u);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  const listeners={}
  window.calls=[]
  const anchor=n=>({v:1,run:String(n).padStart(32,'a'),nonce:'b'.repeat(64),count:7,final_hash:'f'.repeat(64),public_key:'d'.repeat(64)})
  window.__TAURI__={event:{listen:async(n,cb)=>{
   listeners[n]=cb
   if(n==='seat-frame')await new Promise(resolve=>window.releaseListener=resolve)
   return ()=>{delete listeners[n]}
  }},core:{invoke:async(n,arg)=>{
   if(n==='inventory')return [{provider:'Bundled',id:'offline',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',bytes:411000000,parts:1}]
   if(n==='office_status')return {word:'missing',excel:'missing'}
   if(n==='compute_info')return {mode:'auto',threads:4,ram_mib:4096,free_mib:2000,vulkan:false,can_gpu:false,adapters:[]}
   if(n==='online_saved'||n==='displays')return []
   calls.push([n,arg])
   if(n==='converse'){
    const team=[{role:'Designer',task:'Plan the planting table and display labels.'},{role:'Editor',task:'Prepare the event setup schedule.'},{role:'Designer',task:'Organize the seed packet exchange.'}]
    const evt=(role,stage,text)=>listeners['agent-progress']({payload:{request_id:arg.requestId,role,stage,text}})
    window.progress=evt
    listeners['agent-progress']({payload:{request_id:arg.requestId,role:'Runtime',stage:'ready',text:'CPU',
     runtime:{phase:'Team',backend:'CPU',slots:2,cpu_percent:65,reused:false,elapsed_ms:377,ready_utc_ms:1040}}})
    window.staleProgress=request_id=>listeners['agent-progress']({payload:{request_id,role:'agent3',stage:'done',text:'Wrong request'}})
    if(runMode==='proposal')evt('Coordinator','proposal','')
    else{
     evt('Coordinator','assigned',JSON.stringify(team))
     evt('agent2','working','')
     evt('agent2','done','Unlock at 9am and brief the volunteers.')
     evt('agent1','working','')
    }
    return new Promise((resolve,reject)=>window.end=()=>{
     window.end=null
     if(runMode==='error')return reject('Model timeout at SENSITIVE_PATH')
     if(runMode==='proposal')return resolve({proposal:{tool:'photos',count:2,subject:'seed swap',goal:arg.prompt,model:selected.label,anchor:anchor(3)}})
     evt('agent1','done','Use reusable labels.');evt('agent3','working','');evt('agent3','done','Sort packets by plant name.')
     evt('Coordinator','done','')
     const answer='Saturday seed swap · Cedar Hall\n\n1. At 9 am, unlock the hall and set aside one table for each type of seed.\n2. Label the packets with the plant name, growing season and collection date.\n3. Open at 10 am. Let visitors swap packets and take home a care sheet.\n4. At noon, close the exchange, count leftovers and return the room key.\n\nAsk a volunteer to confirm the room layout beforehand.'
     resolve({id:'mock',prompt:arg.prompt,model:'Local fixture',anchor:anchor(1),answer,agents:team.map((j,i)=>({...j,output:['Use reusable labels.','Unlock at 9am and brief the volunteers.','Sort packets by plant name.'][i]}))})
    })
   }
   if(n==='halt'||n==='reveal'||n==='new_thread')return
   if(n==='save_turn')return anchor(2)
   if(n==='write_desks')return new Promise((resolve,reject)=>window.releaseDesks=()=>light?reject('SENSITIVE_PATH'):resolve([]))
   throw Error('Unexpected '+n)
  }}}
 },light)
 const field=p.locator('#prompt'),last=p.locator('.turn').last()
 const roster=()=>p.locator('#members .member>small').allTextContents()
 const sent=()=>p.evaluate(()=>calls.map(x=>x[0]))
 async function start(kind,mode='auto'){
  await p.evaluate(k=>window.runMode=k,kind)
  await field.fill(request)
  await p.locator('#mode').selectOption(mode)
  await field.press('Enter')
  await p.waitForFunction(()=>window.end)
 }
 async function finish(){
  await p.evaluate(()=>end())
  await p.waitForFunction(()=>!busy)
 }
 try{
  await p.goto(base+'index.html');await p.waitForFunction(()=>!scanning&&selected)
  assert(await p.locator('#recommend').isChecked())
  assert.equal(await p.locator('#sizeValue').innerText(),'0–4')
  assert.equal(await p.locator('#size').evaluate(n=>getComputedStyle(n).appearance),'none')
  await start('late','desks')
  assert.deepEqual(await roster(),['Waiting','Working','Done','Queued'])
  assert.equal(await p.locator('.turnLive').count(),1)
  assert.match(await last.locator('.turnLive [role=status]').textContent(),/Worker · Qwen 2.5 · 0.5B · 1 working · 1 queued · 1 returned/)
  assert.match(await last.locator('.turnLive time[aria-live=off]').textContent(),/elapsed/)
  const people=last.locator('.assignments .assignmentPick')
  assert.deepEqual(await people.locator('small').allTextContents(),['Working','Done','Queued'])
  assert.deepEqual(await people.locator('b').allTextContents(),['1 · Designer','2 · Editor','3 · Designer'])
  await people.nth(1).press('Enter')
  assert.equal(await last.locator('[data-agent=agent2][open]').count(),1)
  assert.equal(await p.locator('#members .assignmentPick').nth(1).getAttribute('aria-pressed'),'true')
  assert.equal(await last.locator('.runtimeInfo summary').textContent(),'Team · CPU · 2 slots · 377 ms setup')
  await p.evaluate(()=>{
   progress('agent2','working','')
   progress('agent2','done','Duplicate draft')
   progress('agent5','done','Unknown worker')
   progress('Coordinator','assigned','[]')
  })
  assert.equal(await people.count(),3)
  assert.equal(await last.locator('[data-agent]').count(),1)
  assert.doesNotMatch(await last.innerText(),/Duplicate draft|Unknown worker/)
  await p.keyboard.press('Escape')
  assert.match(await last.locator('.status').innerText(),/Stopping/)
  assert.equal(await p.locator('.turnLive').count(),0)
  await finish()
  assert.deepEqual(await roster(),['Stopped','Stopped','Done','Not started'])
  assert.deepEqual(await people.locator('small').allTextContents(),['Stopped','Done','Not started'])
  assert.deepEqual(await sent(),['converse','halt'])
  assert.deepEqual(await p.evaluate(()=>[turns,current,!!hostTurn]),[0,'chat',false])
  assert.equal(await p.locator('#chatProof details,.turn>.body').count(),0)
  assert.equal(await last.locator('[data-agent]').count(),1)
  assert.match(await last.innerText(),/Partial agent drafts are unconfirmed/)
  assert.equal(await field.inputValue(),request)
  const edit=last.getByRole('button',{name:'Edit request'})
  await field.fill('Keep this instead')
  p.once('dialog',d=>d.dismiss())
  await edit.click()
  assert.equal(await field.inputValue(),'Keep this instead')
  p.once('dialog',d=>d.accept())
  await edit.click()
  assert.equal(await field.inputValue(),request)
  assert.deepEqual(await sent(),['converse','halt'])
  await start('proposal')
  await p.keyboard.press('Escape')
  await finish()
  assert.equal(await p.locator('.skillProposal').count(),0)
  await start('error')
  await finish()
  assert.match(await last.innerText(),/took too long/)
  assert.doesNotMatch(await p.locator('body').textContent(),/SENSITIVE_PATH/)
  assert.deepEqual(await roster(),['Interrupted','Interrupted','Done','Not started'])
  await start('ok')
  const ids=await p.evaluate(()=>calls.filter(x=>x[0]==='converse').map(x=>x[1].requestId))
  assert.equal(new Set(ids).size,4)
  for(const id of ids)assert.match(id,/^[a-f0-9]{32}$/)
  await p.evaluate(id=>{for(const candidate of [id,null,undefined,'invalid','f'.repeat(32)])staleProgress(candidate)},ids[0])
  assert.deepEqual(await roster(),['Waiting','Working','Done','Queued'])
  assert.equal(await last.locator('[data-agent=agent3]').count(),0)
  const picks=width>1010?p.locator('#members .assignmentPick'):people
  await picks.nth(2).click()
  assert.equal(await people.nth(2).getAttribute('aria-pressed'),'true')
  await p.locator('#cancel').focus()
  await finish()
  assert.equal(await last.locator('[data-agent=agent3][open]').count(),1)
  assert.equal(await last.locator('[data-agent=agent1][open]').count(),0)
  assert.deepEqual(await people.locator('small').allTextContents(),['Done','Done','Done'])
  assert.equal(await p.locator('#dock').getAttribute('data-shape'),'folded')
  assert.equal(await last.locator('.assignments[open]').count(),0)
  assert.deepEqual(await last.locator('[data-agent]>summary').allTextContents(),['1 · Designer','2 · Editor','3 · Designer'])
  assert.match(await last.locator('[data-agent=agent3] .body').textContent(),/Sort packets/)
  assert.equal(await p.evaluate(()=>document.activeElement.matches('.turn .status')),true)
  if(width>=840)assert.equal(await last.evaluate(n=>{
   const area=$('stream').getBoundingClientRect()
   return n.querySelector('.replyActions').getBoundingClientRect().bottom<=area.bottom+1&&n.querySelector('.body:not(details .body)').getBoundingClientRect().top>=area.top-1
  }),true)
  await last.getByRole('button',{name:'Save to Windows'}).click()
  await last.getByRole('button',{name:/Saved · Open folder/}).click()
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['reveal',{kind:'notes-'+'a'.repeat(31)+'2'}])
  await last.getByRole('button',{name:'7 signed records'}).click()
  assert.equal(await p.evaluate(()=>current),'log')
  assert.match(await p.locator('#chatProof details[open] summary').innerText(),/Chat · Local fixture/)
  await p.evaluate(()=>tab('chat'))
  const write=last.getByRole('button',{name:'Write in WSL'})
  await write.click()
  await p.waitForFunction(()=>busy==='Running editors')
  await p.keyboard.press('Escape')
  await p.evaluate(()=>releaseListener())
  await p.waitForFunction(()=>!busy)
  assert.ok(!(await sent()).includes('write_desks'))
  await p.evaluate(()=>tab('chat'))
  await write.click()
  await p.waitForFunction(()=>window.releaseDesks)
  await p.keyboard.press('Escape')
  await p.evaluate(()=>releaseDesks())
  await p.waitForFunction(()=>!busy)
  assert.equal((await sent()).filter(n=>n==='write_desks').length,1)
  assert.match(await p.locator('#seatIntro').textContent(),/files may have been written/)
  assert.doesNotMatch(await p.locator('body').textContent(),/SENSITIVE_PATH/)
  await p.evaluate(()=>tab('chat'))
  p.once('dialog',d=>d.accept())
  await p.keyboard.press('Control+n')
  await p.waitForFunction(()=>!busy&&!$('messages').childElementCount)
  assert.equal(await p.locator('#chatProof details').count(),2)
  assert.equal(await p.evaluate(()=>!!hostTurn),false)
  // A blank install can plan a public search locally. Asking for a model
  // answer opens the picker, and choosing a model does not send a draft.
  const before=await sent()
  await p.evaluate(()=>chooseModel(null))
  await field.fill(request)
  assert.match(await p.locator('#hint').textContent(),/choose a model/i)
  assert.equal(await p.locator('#parallelDraft').isVisible(),false)
  await field.press('Enter')
  assert.equal(await p.locator('#picker').isVisible(),true)
  await p.keyboard.press('Escape')
  assert.equal(await field.inputValue(),request)
  await p.locator('#send').click()
  await p.locator('#choices button').first().click()
  assert.equal(await field.inputValue(),request)
  assert.equal(await p.locator('#send').getAttribute('aria-label'),'Send message')
  assert.deepEqual(await sent(),before)
  await p.evaluate(()=>chooseModel(null))
  await field.fill('')
  await p.locator('#parallelDraft').click()
  assert.equal(await field.inputValue(),'Find seven pictures of bunnies and find six papers on rabbit welfare')
  assert.equal(await p.locator('#messages').textContent(),'')
  await field.press('Enter')
  assert.match(await last.textContent(),/7 pictures.*6 abstracts.*9 workers/)
  assert.equal(await last.getByRole('button',{name:/Review in Windows/}).count(),1)
  assert.deepEqual(await sent(),before)
  assert.deepEqual(errors,[])
  console.log('PASS late Chat events, recovery, save, proof, deferred WSL and reset',width,height,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
