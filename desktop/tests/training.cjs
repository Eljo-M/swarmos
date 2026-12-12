// SPDX-License-Identifier: MIT
// Isolated WebView and synthetic Tauri bridge. No native training, clipboard,
// file, model, or network operations occur.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'
async function check(browser,width,height,light){
 const p=await browser.newPage({offline:true,viewport:{width,height},reducedMotion:'reduce',serviceWorkers:'block'})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 p.setDefaultTimeout(3800)
 await p.route('**/*',r=>{
  const u=r.request().url(),file=u.slice(base.length)
  if(!u.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){errors.push(u);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[];window.mode='empty';window.copies=[]
  Object.defineProperty(navigator,'clipboard',{value:{writeText:async v=>copies.push(v)}})
  const samples=[
   {run:'a'.repeat(32),schema:'editorial',flagged_outputs:1,prompt:'Prepare the summary and list.',jobs:[
    {role:'Writer',tool:'report',task:'Summary report',after:null},
    {role:'Organizer',tool:'checklist',task:'Action checklist',after:0}]},
   {run:'b'.repeat(32),schema:'constrained',prompt:'Inspect the file and edit a copy.',jobs:[
    {role:'Analyst',tool:'inspect',task:'Inspect the selected text file',after:null},
    {role:'Editor',tool:'edit',task:'Apply the approved replacement to a new copy',after:0}]},
   {run:'c'.repeat(32),schema:'editorial',prompt:'Prepare a checklist with a report.',jobs:[
    {role:'Organizer',tool:'checklist',task:'Checklist',after:null},
    {role:'Writer',tool:'report',task:'Report',after:null}]}
  ]
  const run='d'.repeat(32),approval='c'.repeat(64)
  const key=light?'04'+'a'.repeat(128):'4'.repeat(64)
  let summary
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,a)=>{
   if(['inventory','displays','online_saved'].includes(cmd))return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   calls.push([cmd,structuredClone(a)])
   if(['training_cancel','halt','reveal','new_thread'].includes(cmd))return
   if(cmd==='training_candidates'){
    if(mode==='empty')return []
    if(mode==='foreign')return [{...samples[0],jobs:[...samples[0].jobs,{tool:'mcp',task:'Mailbox',role:'Writer',after:null}]}]
    return structuredClone(samples)
   }
   if(cmd==='training_preview'){
    const rows=a.examples.map(s=>{
     const c=samples.find(x=>x.run===s.run)
     const edited=c.prompt!==s.prompt||s.tasks.some((t,i)=>c.jobs[i].task!==t)
     const jobs=c.jobs.map((j,i)=>c.schema==='editorial'?
      {headline:s.tasks[i],role:j.role,tool:j.tool,uses:j.after===null?0:j.after+1}:{...j,task:s.tasks[i]})
     return {run:c.run,split:s.split,schema:c.schema,edited,messages:[
      {role:'user',content:s.prompt},{role:'assistant',content:JSON.stringify({jobs})}]}
    })
    const train=rows.filter(r=>r.split==='train').length,holdout=rows.length-train
    const data={approval,folder:'training-'+run,expires_utc_ms:Date.now()+600000,rows,train,holdout,warnings:[
     'Check these edits before using them.','Keep evaluation separate.','<img src="https://swarm.test/example">']}
    async function expected(split){
     let file=''
     for(const r of rows)if(r.split===split)file+=JSON.stringify({messages:r.messages},['messages','content','role'])+'\n'
     if(!file)return null
     const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(file))
     return [...new Uint8Array(hash)].map(n=>n.toString(16).padStart(2,'0')).join('')
    }
    summary={run,folder:'training-'+run,train,holdout,hash:await expected('train'),holdout_hash:await expected('holdout'),
     anchor:{run,count:holdout?4:3,v:1,nonce:'3'.repeat(64),public_key:key,final_hash:'5'.repeat(64)}}
    if(mode==='swapped')rows[0].messages[1].content=rows[0].messages[1].content.replace('report','mail')
    if(mode==='wrongPrompt')rows[0].messages[0].content='Unapproved'
    if(mode==='expired')data.expires_utc_ms=Date.now()-1
    if(mode==='delayed')await new Promise(resolve=>window.finish=resolve)
    return data
   }
   if(cmd==='training_export'){
    if(a.approval!==approval)throw Error('Wrong approval')
    if(mode==='decline')throw Error('Private information redacted')
    if(mode==='wrongRows')return {...summary,holdout_hash:'1'.repeat(64)}
    if(mode==='badKey')return {...summary,anchor:{...summary.anchor,public_key:'1'.repeat(62)}}
    if(mode==='lateExport')await new Promise(resolve=>window.finish=resolve)
    return structuredClone(summary)
   }
   if(cmd==='training_verify')return mode==='tamper'?{...summary,hash:'e'.repeat(64)}:structuredClone(summary)
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const q=id=>p.locator('#'+id),dialog=q('trainingCenter'),state=q('trainingStatus')
 const idle=()=>p.waitForFunction(()=>!busy&&!scanning)
 const click=async id=>{await q(id).click();await idle()}
 const mode=x=>p.evaluate(s=>window.mode=s,x)
 const events=()=>p.evaluate(()=>calls.map(x=>x[0]))
 const fits=()=>dialog.evaluate(d=>d.scrollWidth<=d.clientWidth+1&&d.getBoundingClientRect().bottom<=innerHeight&&
  [...d.querySelectorAll('.trMain,.trFoot,.trButtons,.trItem,pre')].every(n=>n.scrollWidth<=n.clientWidth+1))
 try{
  await p.goto(base+'index.html');await idle()
  assert.deepEqual(await events(),[])
  await click('chooseModel')
  await q('trainingOpen').press('Enter');await idle()
  assert.deepEqual(await events(),['training_candidates'])
  assert.match(await dialog.innerText(),/first planner example/)
  assert.ok(await fits())
  await p.keyboard.press('Escape')
  assert.equal(await dialog.isVisible(),false)
  assert.equal(await p.evaluate(()=>document.activeElement.id),'trainingOpen')
  await mode('foreign')
  await click('trainingOpen')
  assert.equal(await dialog.locator('.trItem').count(),0)
  await mode('good');await click('trainingRefresh')
  const check=dialog.locator('input[type=checkbox]'),split=dialog.locator('select')
  assert.equal(await check.count(),3)
  assert.match(await dialog.innerText(),/1 source draft needs review/)
  assert.equal(await q('trainingPreview').isDisabled(),true)
  assert.ok(await fits())
  await check.first().check()
  await split.first().selectOption('holdout')
  assert.equal(await q('trainingPreview').isDisabled(),true)
  await split.first().selectOption('train')
  await check.last().check();await split.last().selectOption('holdout')
  assert.match(await state.textContent(),/Matching sets/)
  assert.equal(await q('trainingPreview').isDisabled(),true)
  await check.last().uncheck()
  await check.nth(1).check();await split.nth(1).selectOption('holdout')
  const card=dialog.locator('.trItem').first()
  await card.locator('summary').click()
  const edit=card.locator('textarea'),task=card.locator('.trEdit input').first()
  await edit.fill('no@example.test')
  assert.equal(await q('trainingPreview').isDisabled(),true)
  await edit.fill('Prepare a summary and useful list.')
  await task.fill('a'.repeat(75))
  assert.equal(await q('trainingPreview').isDisabled(),true)
  await task.fill('Concise summary')
  assert.ok(await fits())
  for(const problem of ['swapped','wrongPrompt','expired']){
   await mode(problem);await click('trainingPreview')
   assert.equal(await q('trainingExport').count(),0)
   assert.equal((await events()).at(-1),'training_cancel')
  }
  await mode('delayed')
  await q('trainingPreview').click()
  await p.waitForFunction(()=>window.finish)
  await p.keyboard.press('Escape')
  await p.evaluate(()=>{finish();window.finish=null});await idle()
  assert.equal((await events()).filter(x=>x==='halt').length,1)
  assert.equal(await q('trainingExport').count(),0)
  assert.match(await state.textContent(),/Stopped/)
  await mode('good');await click('trainingPreview')
  assert.ok(await fits())
  assert.equal(await dialog.locator('img,a').count(),0)
  assert.equal(await dialog.locator('pre').count(),4)
  assert.match(await dialog.innerText(),/Concise summary/)
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)[1]),{examples:[
   {run:'a'.repeat(32),prompt:'Prepare a summary and useful list.',tasks:['Concise summary','Action checklist'],split:'train'},
   {run:'b'.repeat(32),prompt:'Inspect the file and edit a copy.',tasks:['Inspect the selected text file','Apply the approved replacement to a new copy'],split:'holdout'}]})
  assert.equal((await events()).includes('training_export'),false)
  await click('trainingEdit')
  assert.equal((await events()).at(-1),'training_cancel')
  assert.equal(await edit.inputValue(),'Prepare a summary and useful list.')
  for(const fail of ['decline','badKey','wrongRows','lateExport']){
   await mode(fail);await click('trainingPreview')
   await q('trainingExport').click()
   if(fail==='lateExport'){
    await p.waitForFunction(()=>window.finish)
    await p.keyboard.press('Escape');await p.evaluate(()=>finish())
   }
   await idle()
   assert.equal(await q('trainingReveal').count(),0)
   assert.equal(await q('trainingExport').count(),0)
   assert.equal(await p.locator('#chatProof details').count(),0)
   assert.doesNotMatch(await state.textContent(),/Private information redacted/)
  }
  await mode('good');await click('trainingPreview');await click('trainingExport')
  assert.ok(await fits())
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['training_export',{approval:'c'.repeat(64)}])
  assert.equal(await p.locator('#chatProof details').count(),1)
  await click('trainingCopy')
  assert.match(await p.evaluate(()=>copies[0]),/holdout\.jsonl/)
  assert.doesNotMatch(await p.evaluate(()=>copies[0]),/Concise|training-[a-f0-9]{32}/)
  await click('trainingReveal')
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['reveal',{kind:'training-'+'d'.repeat(32)}])
  await mode('tamper');await click('trainingVerify')
  assert.equal(await q('trainingReveal').count(),0)
  assert.equal(await q('trainingCopy').count(),0)
  await mode('good');await click('trainingVerify')
  assert.match(await dialog.innerText(),/rechecked/)
  await click('trainingReceipt')
  assert.equal(await p.evaluate(()=>current),'log')
  assert.equal(await p.locator('#chatProof details[open]').count(),1)
  await click('library');await click('trainingOpen')
  assert.equal(await dialog.locator('.trRecent').count(),1)
  await check.first().check();await click('trainingPreview')
  await p.keyboard.press('Escape');await idle()
  assert.equal((await events()).at(-1),'training_cancel')
  await click('trainingOpen')
  await check.first().check();await mode('delayed')
  await p.evaluate(()=>window.finish=null)
  await q('trainingPreview').click()
  await p.waitForFunction(()=>window.finish)
  await p.evaluate(()=>{trainingUI.reset();finish()});await idle()
  assert.equal(await dialog.isVisible(),false)
  assert.equal(await q('trainingExport').count(),0)
  await mode('good');await click('trainingOpen')
  assert.equal(await dialog.locator('.trRecent').count(),0)
  assert.equal(await check.first().isChecked(),false)
  assert.deepEqual(errors,[])
  assert.ok((await events()).every(c=>['training_candidates','training_preview','training_cancel','training_export','training_verify','halt','reveal'].includes(c)))
  console.log('PASS planner export, exact review, local approval, cancellation, verification, reset',width,height,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
