// SPDX-License-Identifier: MIT
// node desktop/tests/launch.cjs. Strictly offline. Real app UI, synthetic IPC.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui')
const root='http://swarm.test/'

async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:800},offline:true,reducedMotion:'reduce',serviceWorkers:'block'})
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
  window.calls=[]
  window.entries=['Paint','Paint','Visual Studio Code','<b>Never render markup</b>','Word','Outlook','Notepad','Chrome'].map((name,index)=>({
   id:String(index).repeat(64),name,kind:index<2?'packaged':'desktop'
  }))
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return []
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays')return [0,1].map(i=>({id:'screen'+i,x:i*1280,y:0,width:1280,height:800,dpi:96,primary:!i}))
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='launch_list')return structuredClone(entries)
   const digest='a'.repeat(64),run='b'.repeat(32)
   if(cmd==='launch_batch_preview'){
    window.previewed=args.ids.map(id=>entries.find(a=>a.id===id))
    return {approval:digest,run,expires_utc_ms:Date.now()+88000,entries:structuredClone(previewed)}
   }
   if(cmd==='launch_batch_run'&&args.approval===digest&&window.previewed){
    return {approval:digest,anchor:{v:1,run,count:previewed.length+1,public_key:digest,nonce:digest,final_hash:digest},
     results:previewed.map(a=>({...a,status:'accepted'}))}
   }
   if(cmd==='launch_app'){
    if(window.decline)throw Error('Declined')
    const app=entries.find(e=>e.id===args.id)
    return new Promise(resolve=>{
     window.finish=()=>resolve({name:window.wrongName?'Other app':app.name,
      status:'accepted',anchor:{run:'launch-proof',count:2},message:'Windows accepted the request.'})
    })
   }
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(root+'index.html')
  await p.waitForFunction(()=>!scanning)
  const el=s=>p.locator(s)
  await el('#windowsActions').click()
  await p.getByRole('option',{name:/Compare open windows/}).click()
  assert.equal(await p.evaluate(()=>current),'pc')
  assert.match(await el('#accessStatus').innerText(),/Choose a display to compare two to four windows/)
  await el('#display').selectOption('screen1')
  assert.match(await el('#accessStatus').innerText(),/two to four windows for a read-only comparison/)
  await p.evaluate(()=>tab('chat'))
  await el('#windowsActions').click()
  await p.getByRole('option',{name:/Open Calculator and Notepad/}).click()
  assert.equal(await el('#prompt').inputValue(),'Open Calculator and Notepad')
  assert.deepEqual(await p.evaluate(()=>taskIntent.parse($('prompt').value).apps),['Calculator','Notepad'])
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await el('#prompt').fill('')
  await el('#windowsActions').press('Enter')
  await el('#actionSearch').fill('Visual Studio Code')
  assert.equal(await el('#actionList [role=option]').count(),1)
  await p.keyboard.press('Enter')
  assert.equal(await el('#prompt').inputValue(),'Open Visual Studio Code')
  await el('#windowsActions').click()
  await el('#actionSearch').fill('Paint')
  await p.keyboard.press('Enter')
  assert.equal(await el('#prompt').inputValue(),'Open Visual Studio Code')
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await el('#prompt').fill('')
  await el('#windowsActions').click()
  await el('#actionSearch').fill('Paint')
  await p.keyboard.press('Enter')
  assert.equal(await el('#prompt').inputValue(),'Open Paint')
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await el('#windowsActions').click()
  await p.getByRole('option',{name:/manual task queue/}).click()
  assert.equal(await el('.taskQueue').count(),1)
  assert.equal(await el('#prompt').inputValue(),'Open Paint')
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await p.evaluate(()=>{
   window.runPicker=query=>{
    tab('chat')
    $('welcome').hidden=$('starters').hidden=true
    const node=line('','turn'),status=line('','status'),work=line('','contributions')
    node.append(work,status)
    $('messages').replaceChildren(node)
    return action('Looking up apps',()=>runLauncher({query},{node,status,work}))
   }
  })
  await el('#prompt').press('Enter')
  await p.waitForFunction(()=>!busy&&document.querySelector('.launchPicker'))
  assert.deepEqual(await p.evaluate(()=>calls),[['launch_list',undefined]])
  const options=el('.launchOptions button'),search=el('.launchTools input')
  assert.equal(await options.count(),2)
  assert.notEqual(await options.first().getAttribute('aria-label'),await options.last().getAttribute('aria-label'))
  const stale=await options.first().elementHandle()
  await search.fill('VS Code')
  await search.press('Enter')
  await stale.evaluate(button=>button.click())
  assert.equal(await p.evaluate(()=>calls.length),1)
  assert.equal(await options.count(),1)
  assert.equal(await el('.launchName b').textContent(),'Visual Studio Code')
  await search.fill('')
  assert.equal(await options.count(),8)
  assert.equal(await el('.launchName b b').count(),0)
  assert(await p.evaluate(()=>['.launchOptions','.launchPicker','#chat'].every(s=>{
   const e=document.querySelector(s);return e.scrollWidth<=e.clientWidth+1
  })))
  await search.fill('missing app')
  assert.equal(await options.count(),0)
  assert.match(await el('.launchSummary').textContent(),/No eligible match/)
  await el('.launchActions').getByRole('button',{name:'Connections in Work'}).click()
  assert(await p.evaluate(()=>current==='work'&&document.activeElement===$('manageMcp')&&calls.length===1))
  await p.evaluate(()=>tab('chat'))
  await search.fill('Paint')
  await options.last().press('Enter')
  await p.waitForFunction(()=>window.finish)
  assert(await options.first().isDisabled())
  assert(await p.evaluate(()=>busy==='Opening Windows app'&&!$('stop').hidden))
  assert.deepEqual(await p.evaluate(()=>calls.slice(1)),[['launch_app',{id:'1'.repeat(64)}]])
  await p.evaluate(()=>finish())
  await p.waitForFunction(()=>!busy)
  assert.equal(await options.count(),0)
  assert.match(await el('.launchSummary').textContent(),/accepted.*Paint/)
  assert.match(await el('.launchScope').textContent(),/unconfirmed/)
  await el('.launchActions').getByRole('button',{name:'Launch receipt'}).click()
  assert.match(await el('#chatProof details[open]').textContent(),/launch-proof/)
  await p.evaluate(()=>tab('chat'))
  await el('.launchActions').getByRole('button',{name:'Inspect this window'}).click()
  assert(await p.evaluate(()=>current==='pc'&&$('accessQuery').value==='Paint'&&calls.length===2))
  await p.evaluate(async()=>{
   window.finish=null;window.wrongName=true
   await runPicker('Word')
  })
  await options.first().click()
  await p.waitForFunction(()=>window.finish)
  await p.evaluate(()=>finish())
  await p.waitForFunction(()=>!busy)
  assert.match(await el('.turn .status').textContent(),/unconfirmed/)
  await p.evaluate(()=>window.decline=true)
  await options.first().click()
  await p.waitForFunction(()=>!busy)
  assert.equal(await el('#chatProof details').count(),1)
  assert.equal(await el('.turn .status.complete').count(),0)
  await p.evaluate(()=>entries.push(entries[0]))
  await el('.launchTools button').click()
  await p.waitForFunction(()=>!busy)
  assert.equal(await options.count(),0)
  assert(await el('.launchTools button').evaluate(b=>b===document.activeElement))
  assert.match(await el('.turn .status').textContent(),/unavailable/)
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['launch_list','launch_app','launch_list','launch_app','launch_app','launch_list'])
  await p.evaluate(()=>{entries.pop();calls.length=0})
  await el('#prompt').fill('Open Word, Notepad and VS Code'+(light?', then arrange them side by side':''))
  assert.equal(await el('#planWork').innerText(),'Plan files')
  if(light)assert.match(await el('#hint').innerText(),/choose windows to arrange/)
  await el('#prompt').press('Enter')
  await p.waitForFunction(()=>!busy&&document.querySelectorAll('.launchPicks button').length===3)
  const picked=el('.launchPicker').last()
  const fits=()=>picked.evaluate(r=>[r,...r.querySelectorAll('.launchTray,.launchOptions,.launchReview,.launchActions')].every(e=>e.scrollWidth<=e.clientWidth+1))
  assert(await fits())
  await picked.getByRole('button',{name:'Review launches'}).click()
  await p.waitForFunction(()=>!busy)
  assert.deepEqual(await p.evaluate(()=>calls),[['launch_list',undefined],['launch_batch_preview',{ids:['4','6','2'].map(i=>i.repeat(64))}]])
  assert(await fits())
  await picked.getByRole('button',{name:/Continue to Windows/}).click()
  await p.waitForFunction(()=>!busy)
  assert.match(await picked.locator('.launchSummary').textContent(),/3 of 3 requests accepted/)
  assert(await fits())
  await picked.getByRole('button',{name:light?'Choose windows to arrange':'Choose windows to compare'}).click()
  assert(await p.evaluate(()=>current==='pc'))
  if(light)assert.match(await el('#accessStatus').innerText(),/arrange|layout/)
  assert.deepEqual(await p.evaluate(()=>calls.map(c=>c[0])),['launch_list','launch_batch_preview','launch_batch_run'])
  assert.deepEqual(errors,[])
  console.log('PASS app picker, exact ID, approval, handoff and stale targets',width,light?'light':'dark')
 }finally{await p.close()}
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
