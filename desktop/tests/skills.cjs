// SPDX-License-Identifier: MIT
// node desktop/tests/skills.cjs. Local WebView UI fixture. Every request,
// proposal, review and receipt is synthetic. No tool or model is run.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),root='http://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:844},offline:true,reducedMotion:'reduce',serviceWorkers:'block'})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 p.setDefaultTimeout(4000)
 await p.route('**/*',route=>{
  const url=route.request().url(),name=url.slice(root.length)
  if(!url.startsWith(root)||!/^[-.a-z]+\.(css|html|js)$/.test(name)){
   errors.push(url)
   return route.abort()
  }
  return route.fulfill({path:path.join(ui,name)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.unexpected=[]
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [{id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}]
   if(cmd==='displays')return []
   if(cmd==='mcp_catalog')return []
   if(cmd==='notepad_status')return {notepad:'missing'}
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   unexpected.push(cmd)
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 const el=s=>p.locator(s)
 const edit=el('.skillFields :is(input,textarea)').first()
 const quantity=el('.skillFields [type=number]')
 const review=el('.skillActions button.primary')
 const discuss=el('.skillActions button:not(.primary)')
 const show=(tool,subject='',count=0)=>p.evaluate(values=>window.proposeFixture(...values),[tool,subject,count])
 try{
  await p.goto(root+'index.html')
  await p.waitForFunction(()=>!scanning&&selected)
  await el('#prompt').fill('solar panels')
  await el('[data-prompt="Deep research on "]').press('Enter')
  assert.equal(await el('#prompt').inputValue(),'Deep research on solar panels')
  await el('#homeConnections').press('Enter')
  assert(await p.evaluate(()=>current==='work'&&!$('workConnections').hidden&&document.activeElement.id==='mcpName'&&
   $('workGoal').value===$('prompt').value&&!unexpected.length))
  await p.keyboard.press('Control+k')
  for(const q of ['MCP','connections','Excel','research','website','agents','Paint','Calculator','Notepad']){
   await el('#actionSearch').fill(q)
   assert(await el('#actionList [role=option]').count()>0,'Missing action for '+q)
   if(q==='Calculator'||q==='Notepad'){
    const options=await el('#actionList [role=option] span').allTextContents()
    assert.equal(options[0],q==='Calculator'?'Set up Calculator':'Prepare a Notepad draft')
    assert(options.some(s=>s.includes('Open Calculator and Notepad')))
   }
  }
  await p.keyboard.press('Enter')
  assert(await p.evaluate(()=>current==='pc'&&$('notepad').open&&!unexpected.length))
  await p.evaluate(()=>{tab('chat');$('prompt').value='';syncChat()})
  await p.evaluate(()=>{
   window.proposeFixture=(tool,subject,count)=>{
    tab('chat')
    $('welcome').hidden=$('starters').hidden=true
    const node=line('','turn'),status=line('','status'),work=line('','contributions')
    const goal='This goal appears once'
    node.append(line(goal,'question'),work,status)
    $('messages').replaceChildren(node)
    window.choicesMade=[];window.rejectReview=false;window.holdReview=false
    presentProposal({goal,subject,count,tool,model:'Model <img src=x onerror=alert(1)> '+('z'.repeat(70)),
     anchor:{run:'proposal-'+tool,count:3}}, {node,work,status},{
     review:async value=>{
      choicesMade.push(['review',value])
      if(rejectReview)throw Error('Refused')
      if(holdReview)await new Promise(resolve=>window.continueReview=resolve)
     },
     chat:async(...args)=>choicesMade.push(['chat',...args])
    })
   }
  })
  await show('photos','rabbits',7)
  assert(await p.evaluate(()=>choicesMade.length===0&&!unexpected.length&&
   !$('messages').querySelector('img,a,.body')&&$('messages').innerText.split('This goal appears once').length===2))
  assert.match(await el('.skillScope').textContent(),/Wikimedia Commons/)
  assert.equal(await quantity.inputValue(),'7')
  await el('.skillHead button').press('Enter')
  assert.match(await el('#chatProof details[open]').textContent(),/proposal-photos/)
  await p.evaluate(()=>tab('chat'))
  await edit.fill('https://invalid.test')
  await review.click()
  assert(await edit.evaluate(e=>e===document.activeElement))
  await edit.fill('Mountain hares')
  for(const n of ['0','13','1.5','']){
   await quantity.fill(n);await review.click()
   assert(await quantity.evaluate(e=>e===document.activeElement))
  }
  assert.deepEqual(await p.evaluate(()=>choicesMade),[])
  await quantity.fill('4')
  await p.evaluate(()=>window.rejectReview=true)
  await review.press('Enter')
  assert(await review.isEnabled()&&await el('.skillFeedback').isVisible())
  await p.evaluate(()=>{window.rejectReview=false;window.holdReview=true})
  await review.click()
  assert(await review.isDisabled()&&await discuss.isDisabled())
  await p.evaluate(()=>window.continueReview())
  await el('.skillDecided').waitFor()
  assert.equal(await el('.skillActions').count(),0)
  assert.deepEqual(await p.evaluate(()=>choicesMade),Array(2).fill(['review',{tool:'photos',subject:'Mountain hares',count:4}]))
  for(const [tool,subject] of Object.entries({
   research:'Signal processing',launch:'Paint',control:'Visual Studio Code',local:'annual report.md',
   calculator:'123 × 456',notepad:'Line one\n<img src=x>\nLine three',office:'',audit:'',files:'',approval:''
  })){
   await show(tool,subject)
   assert.deepEqual(await p.evaluate(()=>choicesMade),[])
   assert.equal(await quantity.count(),0)
   assert.equal(await edit.count(),subject?1:0)
   if(tool==='research')assert.match(await el('.skillScope').textContent(),/English Wikipedia/)
   if(tool==='calculator'){
    await edit.fill('123 + 456 + 789');await review.click()
    assert.deepEqual(await p.evaluate(()=>choicesMade),[])
    await edit.fill(subject)
   }
   if(subject)assert.equal(await edit.inputValue(),subject)
   assert(await p.evaluate(()=>!$('messages').querySelector('img,a')&&['.skillProposal','#chat','#stream'].every(s=>{
    const node=document.querySelector(s)
    return node.scrollWidth<=node.clientWidth+1
   })))
   await review.press('Space')
   assert.deepEqual(await p.evaluate(()=>choicesMade),[['review',{tool,subject,count:0}]])
  }
  await show('photos','rabbit',7)
  await edit.fill('private draft not forwarded')
  await discuss.click()
  assert.deepEqual(await p.evaluate(()=>choicesMade),[['chat']])
  for(const [tool,value] of [['research','sensitive\nsubject'],['launch','C:/app.exe'],['local','x'.repeat(161)],['notepad','x'.repeat(501)]]){
   await show(tool,value)
   await review.click()
   assert.deepEqual(await p.evaluate(()=>choicesMade),[])
   assert.equal(await edit.getAttribute('aria-invalid'),'true')
  }
  await assert.rejects(show('__proto__','',0))
  assert.deepEqual(await p.evaluate(()=>unexpected),[])
  assert.deepEqual(errors,[])
  console.log('PASS 11 proposal routes, explicit decisions, edits and receipt',width,light?'light':'dark')
 }finally{await p.close()}
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
