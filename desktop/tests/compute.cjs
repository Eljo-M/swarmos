// SPDX-License-Identifier: MIT
// node desktop/tests/compute.cjs. Synthetic hardware snapshots, no live model
// or endpoint, no Windows settings or runtime changes.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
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
   errors.push(url)
   return route.abort()
  }
  return route.fulfill({path:path.join(ui,name)})
 })
 await page.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.runtime={mode:'auto',cpu_percent:60,slots:2,threads:8,ram_mib:16384,free_mib:8192,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
  window.calls=[]
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [{id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}]
   if(cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='online_saved')return []
   calls.push([cmd,structuredClone(args)])
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}'){
    if(window.absent)throw Error('No command')
    return structuredClone(runtime)
   }
   if(cmd==='compute_set'&&['mode','mode,cpuPercent','mode,slots','mode,cpuPercent,slots'].includes(Object.keys(args).join())){
    if(window.rejectSet)throw Error('Insufficient headroom')
    runtime.mode=args.mode
    if(args.cpuPercent!==undefined)runtime.cpu_percent=args.cpuPercent
    if(args.slots!==undefined)runtime.slots=args.slots
    return structuredClone(runtime)
   }
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 const $=id=>page.locator('#'+id)
 const active=()=>page.locator('#computePanel [aria-pressed=true]').textContent()
 const sync=()=>page.waitForFunction(()=>$('computePanel').getAttribute('aria-busy')==='false')
 try{
  await page.goto(root+'index.html')
  await page.waitForFunction(()=>!scanning&&selected)
  assert(await page.evaluate(()=>calls.length<=1&&calls.every(([cmd])=>cmd==='compute_info')))
  await $('library').click();await sync()
  assert.equal(await active(),'Auto')
  assert(await $('computeGPU').isDisabled())
  assert.match(await $('computeStatus').textContent(),/Vulkan/)
  assert.equal(await $('computeSlots').inputValue(),'2')
  await $('computeQuiet').press('Enter');await sync()
  assert.equal(await active(),'CPU')
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'cpu',cpuPercent:25,slots:1}])
  assert.equal(await $('computeSlots').inputValue(),'1')
  assert.equal(await $('computePercent').textContent(),'25%')
  await $('computeSlots').selectOption('2');await sync()
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'cpu',slots:2}])
  assert.equal(await $('computePercent').textContent(),'25%')
  await $('computeBalanced').press('Space');await sync()
  assert.equal(await active(),'Auto')
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'auto',cpuPercent:60,slots:2}])
  await $('computeCPU').press('Enter');await sync()
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'cpu'}])
  assert.equal(await active(),'CPU')
  assert.equal(await $('computePercent').textContent(),'60%')
  await $('computeCap').press('ArrowLeft');await sync()
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'cpu',cpuPercent:55}])
  assert.equal(await $('computePercent').textContent(),'55%')
  assert.match(await $('computeBudgetHint').textContent(),/VRAM/)
  await page.evaluate(()=>{
   runtime.vulkan=true
   runtime.adapters=[{name:'<img src=x> \u202e GPU '+('a'.repeat(80)),dedicated_mib:4096,budget_mib:2048,available_mib:500}]
  })
  await $('computeRefresh').click();await sync()
  assert(await $('computeGPU').isDisabled())
  assert.match(await $('computeStatus').textContent(),/budget/)
  await page.locator('.computeDetails summary').press('Enter')
  assert.match(await $('computePanel').innerText(),/8\.0 GiB RAM free/)
  assert.match(await $('computePanel').innerText(),/500 MiB budget headroom/)
  assert.match(await $('computePanel').innerText(),/checks Vulkan memory separately/)
  assert.equal(await page.locator('.computePanel img').count(),0)
  assert(!/\u202e/.test(await $('computePanel').innerText()))
  assert(await page.evaluate(()=>['computePanel','picker','localModels'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)))
  await page.evaluate(()=>{runtime.adapters[0].available_mib=1550;runtime.can_gpu=true;window.rejectSet=true;return refreshCompute()})
  await $('computeQuiet').click();await sync()
  assert.equal(await $('computeSlots').inputValue(),'2')
  assert.equal(await $('computePercent').textContent(),'55%')
  await $('computeCap').press('End');await sync()
  assert.equal(await $('computePercent').textContent(),'55%')
  assert.match(await $('computeStatus').textContent(),/unconfirmed/)
  await $('computeGPU').click();await sync()
  assert.equal(await active(),'CPU')
  assert.match(await $('computeStatus').textContent(),/unconfirmed/)
  await page.evaluate(()=>window.rejectSet=false)
  await $('computeGPU').press('Space');await sync()
  assert.equal(await active(),'GPU')
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'gpu'}])
  await $('computeCap').press('Home');await sync()
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),['compute_set',{mode:'gpu',cpuPercent:10}])
  assert.equal(await $('computePercent').textContent(),'10%')
  await page.evaluate(()=>{runtime.can_gpu=false;runtime.adapters[0].available_mib=800;return refreshCompute()})
  assert(await $('computeGPU').isDisabled())
  assert.match(await $('computeStatus').textContent(),/required but unavailable/)
  await $('computeAuto').click();await sync()
  assert.equal(await active(),'Auto')
  await page.evaluate(()=>{runtime.slots=3;return refreshCompute()})
  assert.equal(await page.evaluate(()=>currentCompute()),null)
  assert(!await $('computeSlots').isVisible())
  await page.evaluate(()=>{delete runtime.slots;runtime.cpu_percent=105;return refreshCompute()})
  assert.equal(await page.evaluate(()=>currentCompute()),null)
  assert(!await $('computeCap').isVisible())
  await page.evaluate(()=>{delete runtime.cpu_percent;return refreshCompute()})
  assert(!await $('computeSlots').isVisible()&&!await $('computeQuiet').isVisible())
  assert.equal(await active(),'Auto')
  assert(!await $('computeCap').isVisible())
  await page.evaluate(()=>window.absent=true)
  await $('computeRefresh').click();await sync()
  assert.equal(await page.evaluate(()=>currentCompute()),null)
  assert(await $('computeCPU').isDisabled()&&await $('computeAuto').isDisabled()&&await $('computeGPU').isDisabled())
  assert(await $('computeRefresh').isEnabled())
  assert.match(await $('computeStatus').textContent(),/unavailable/)
  await $('showOnline').click()
  assert(!await $('computePanel').isVisible())
  await page.evaluate(()=>window.absent=false)
  await $('showLocal').click();await sync()
  assert.equal(await active(),'Auto')
  assert(await page.evaluate(()=>selected.id==='fixture'&&calls.every(([cmd,args])=>
   cmd==='compute_info'&&Object.keys(args).length===0||
   cmd==='compute_set'&&['mode','mode,cpuPercent','mode,slots','mode,cpuPercent,slots'].includes(Object.keys(args).join())&&
    (args.slots===undefined||[1,2].includes(args.slots))&&
    (args.cpuPercent===undefined||[10,25,55,60,90].includes(args.cpuPercent))&&['auto','cpu','gpu'].includes(args.mode))))
  assert.deepEqual(errors,[])
  console.log('PASS local runtime settings',width,light?'light':'dark')
 }finally{await page.close()}
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
