// SPDX-License-Identifier: MIT
// Isolated UI fixtures. No network access, endpoint, API credential, or inference.
'use strict'
const path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),root='http://swarm.test/'
async function check(browser,width,light){
 const page=await browser.newPage({viewport:{width,height:width===840?580:844},offline:true,reducedMotion:'reduce',serviceWorkers:'block'})
 const errors=[]
 page.on('pageerror',e=>errors.push(e.message))
 page.setDefaultTimeout(4000)
 await page.route('**/*',route=>{
  const url=route.request().url(),name=url.slice(root.length)
  if(!url.startsWith(root)||!/^[-.a-z]+\.(css|html|js)$/.test(name)){
   errors.push(url);return route.abort()
  }
  return route.fulfill({path:path.join(ui,name)})
 })
 await page.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[]
  const sessions=new Map()
  let seq=0
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,a)=>{
   if(cmd==='inventory'){
    if(a.mode==='scan')sessions.clear()
    return [{id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}]
   }
   if(cmd==='displays'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',cpu_percent:60,threads:8,ram_mib:16384,free_mib:8192,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(!['endpoint_probe','endpoint_disconnect'].includes(cmd)){calls.push([cmd]);throw Error('Unexpected IPC')}
   const {kind,port,key}=a
   calls.push([cmd,kind,port,key?.length])
   const address=kind+port,removed=sessions.get(address)||[]
   if(cmd==='endpoint_disconnect'){sessions.delete(address);return removed}
   if(window.defer)await new Promise(resolve=>window.resume=resolve)
   if(window.failure)throw Error('Transport error '+key)
   const models=Array.from({length:kind==='ollama'?6:2},(_,i)=>({
    label:i?'sample/'+('x'.repeat(120))+i:'Qwen 3.5 4B',id:(++seq).toString(16).padStart(64,'0'),
    provider:kind==='ollama'?'Ollama API':'Local API',bytes:123000000,parts:1
   }))
   const facts=models.map(({id},i)=>({id,loaded:!i,vision:true,tools:null,quant:i?'Q4_K_M':null,context:32768}))
   if(window.bad===1)models[0].label='<img src=x>'
   if(window.bad===2)removed.push('fixture')
   if(window.bad===3)facts[0].id='fixture'
   if(window.bad===4)models[0].id='fixture'
   if(!window.bad)sessions.set(address,models.map(m=>m.id))
   return {kind,port,models,facts,removed,credentialed:!!key}
  }}}
 },light)
 const $=id=>page.locator('#'+id),sync=()=>page.waitForFunction(()=>!scanning)
 const submit=async()=>{await $('serverCheck').click();await sync()}
 const count=()=>page.evaluate(()=>calls.length)
 const secret='sk-unsloth-fixtureONLY'
 try{
  await page.goto(root+'index.html')
  await page.waitForFunction(()=>!scanning&&selected)
  await $('library').click();await $('unslothServer').click()
  assert.equal(await $('serverKind').inputValue(),'unsloth')
  assert.equal(await $('chatPort').inputValue(),'8888')
  await submit()
  assert.match(await $('serverStatus').innerText(),/inference-only/)
  assert.equal(await count(),0)
  await $('serverKey').fill(secret);await $('chatPort').fill('80')
  assert.equal(await $('serverKey').inputValue(),'')
  await submit();assert.equal(await count(),0)
  await $('chatPort').fill('8888')
  await $('serverKey').fill(secret);await $('showOnline').click()
  assert.equal(await $('serverKey').inputValue(),'')
  await $('showServers').click()
  await $('serverKey').fill(secret);await page.evaluate(()=>window.failure=true);await submit()
  assert(!((await $('picker').innerText()).includes(secret)))
  assert.equal(await $('serverKey').inputValue(),'')
  assert.equal(await count(),1)
  await page.evaluate(()=>{window.failure=false;window.defer=true})
  await $('serverKey').fill(secret);await $('serverCheck').click()
  await page.waitForFunction(()=>!!window.resume)
  assert(await $('showLocal').isDisabled());assert(await $('serverCheck').isDisabled())
  assert.equal(await $('serverKey').inputValue(),'')
  await page.evaluate(()=>{window.defer=false;resume()});await sync()
  assert.equal(await page.evaluate(()=>selected.id),'fixture')
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['endpoint_probe','unsloth',8888,secret.length])
  const choices=page.locator('.epChoices button')
  assert.equal(await choices.count(),2);assert(await choices.nth(1).isDisabled())
  assert.match(await choices.first().innerText(),/32,768 context/)
  assert.equal(await $('choices').locator('button').count(),1)
  assert(await page.evaluate(()=>['picker','serverModels','serverSessions'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)))
  await choices.first().click()
  assert.equal(await $('picker').isVisible(),false)
  const old=await page.evaluate(()=>selected.id)
  assert.notEqual(old,'fixture')
  await $('library').click()
  assert.equal(await $('showServers').getAttribute('aria-pressed'),'true')
  await $('serverKey').fill(secret);await submit()
  assert(await page.evaluate(id=>!catalog.has(id)&&!selected,old))
  await $('showLocal').click();await $('ollamaServer').click()
  assert.equal(await $('chatPort').inputValue(),'11434')
  assert(await $('serverSecret').isHidden());await submit()
  assert.equal(await choices.count(),8)
  await $('serverFilter').fill('Qwen')
  assert.equal(await choices.count(),2)
  await $('serverFilter').fill('xxx')
  assert.equal(await choices.count(),6)
  await $('serverFilter').fill('')
  await page.locator('.epTitle button').first().click();await sync()
  assert.equal(await choices.count(),6)
  assert.equal(await page.evaluate(()=>catalog.size),7)
  await $('serverKind').selectOption('lmstudio')
  await $('serverKey').fill('sk-test-only-DO-NOT-SEND')
  await submit();assert.equal(await count(),5)
  await submit()
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['endpoint_probe','lmstudio',1234,0])
  await $('serverKind').selectOption('llamacpp')
  assert.equal(await $('chatPort').inputValue(),'8080')
  await $('serverKey').fill(secret);await $('close').click()
  await page.waitForFunction(()=>!$('serverKey').value)
  await $('library').click();await $('showServers').click()
  await $('serverKind').selectOption('openai')
  for(const n of [1,2,3,4]){
   await page.evaluate(n=>window.bad=n,n);await submit()
   assert.match(await $('serverStatus').innerText(),/not be verified/)
   assert(await page.evaluate(()=>catalog.has('fixture')&&catalog.size===9))
   assert.equal(await $('serverSessions').locator('img').count(),0)
  }
  assert(await page.evaluate(()=>!JSON.stringify([localStorage,sessionStorage]).includes('fixtureONLY')))
  await $('showLocal').click();await page.locator('[data-source=scan]').click();await sync()
  assert.equal(await page.evaluate(()=>catalog.size),1)
  await $('showServers').click();assert.equal(await choices.count(),0)
  assert(await page.evaluate(()=>calls.every(([c])=>c.startsWith('endpoint_'))))
  assert.deepEqual(errors,[])
  console.log('PASS session server picker',width,light?'light':'dark')
 }finally{await page.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const w of [390,840,1330])for(const l of [false,true])await check(browser,w,l)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
