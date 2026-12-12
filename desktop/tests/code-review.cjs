// SPDX-License-Identifier: MIT
// Offline browser fixture. Scoped Code review with stubbed IPC. No file or editor is opened.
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
  const source={name:'City.js',lines:1,words:4,bytes:20,excerpt:'const city = "Oslo";',plan_hash:'a'.repeat(64),digest:'b'.repeat(64)}
  let next=0
  const id=()=>String(++next).padStart(32,'0')
  const proof=(run,count)=>({v:1,run,count,nonce:'2'.repeat(64),final_hash:'3'.repeat(64),public_key:light?'04'+'1'.repeat(128):'1'.repeat(64)})
  let plan
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,a)=>{
   if(cmd==='inventory'||cmd==='mcp_catalog')return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays')return []
   calls.push([cmd,structuredClone(a)])
   if(cmd==='work_source')return source
   if(cmd==='work_clear_source')return
   if(cmd==='code_status')return {ready:!!window.available}
   if(cmd==='code_preview'){
    plan={name:source.name,run:id(),approval:'c'.repeat(64),expires_utc_ms:Date.now()+290000,open:a.open,
     original_hash:source.digest,proposed_hash:'d'.repeat(64),files:['Before.txt','Proposed.txt'],
     diff:'-const city = "Oslo";\n+const city = "<embed>Zürich";'}
    if(window.stale)plan.original_hash='f'.repeat(64)
    return plan
   }
   if(cmd==='code_approve')return {run:plan.run,open:plan.open,status:plan.open?'launch_requested':'copies_verified',anchor:proof(plan.run,plan.open?4:3)}
   if(cmd==='code_collect'){
    const run=id(),r={run,bytes:6,file:'Reviewed.txt',digest:'e'.repeat(64),changed:true,content:'<b>yes',anchor:proof(run,2)}
    if(window.substitute)r.anchor.public_key='4'.repeat(64)
    return r
   }
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  const $=s=>p.locator(s),click=s=>$(s).click(),idle=()=>p.waitForFunction(()=>!busy&&!scanning)
  await idle()
  await p.evaluate(()=>tab('work'))
  await click('#addJob')
  await p.locator('#workJobs select').first().selectOption('edit')
  assert(await $('#compareCode').isDisabled())
  await click('#workSource')
  await idle()
  await $('#workFind').fill('Oslo')
  await $('#workReplace').fill('<embed>Zürich')
  const names=()=>p.evaluate(()=>calls.map(c=>c[0]).filter(x=>x.startsWith('code_')))
  assert.deepEqual(await names(),[])
  await click('#compareCode');await idle()
  assert(await $('#compareDialog').isVisible())
  assert.deepEqual(await names(),['code_preview'])
  assert.deepEqual(await p.evaluate(()=>calls.find(c=>c[0]==='code_preview')[1]),
     {source:'a'.repeat(64),find:'Oslo',replace:'<embed>Zürich',open:false})
  assert.equal(await $('#compareDiff embed').count(),0)
  assert.equal(await $('#compareDiff .insert').count(),1)
  assert(await $('#compareDialog').evaluate(e=>e.scrollWidth<=e.clientWidth+1&&e.getBoundingClientRect().bottom<=innerHeight+1))
  await click('#compareEditor');await idle()
  assert.deepEqual(await names(),['code_preview','code_status'])
  assert(await $('#compareApprove').isDisabled())
  await click('#compareEditor');await idle()
  assert(!await $('#compareApprove').isDisabled())
  await click('#compareBack');assert(!await $('#compareDialog').isVisible())
  await p.evaluate(()=>window.stale=true)
  await click('#compareCode');await idle()
  assert(await $('#compareApprove').isDisabled())
  await click('#compareBack')
  await p.evaluate(()=>{window.stale=false;window.available=true})
  await click('#compareCode');await idle()
  if(light){await click('#compareEditor');await idle()}
  assert(!await $('#compareApprove').isDisabled())
  await click('#compareApprove');await idle()
  assert(await $('#compareReturn').isVisible())
  assert.match(await $('#compareNote').textContent(),light?/requested/:/No editor/)
  await p.evaluate(()=>window.substitute=true)
  await click('#compareRead');await idle()
  assert(!await $('#compareHistory').isVisible())
  await p.evaluate(()=>window.substitute=false)
  await click('#compareRead');await idle()
  assert(await $('#compareHistory').isVisible())
  assert.equal(await $('#compareHistory pre').textContent(),'<b>yes')
  assert.equal(await $('#compareHistory pre b').count(),0)
  assert.equal(await $('#chatProof pre').count(),2)
  await click('#workClearSource');await idle()
  assert(!await $('#compareReturn').isVisible())
  assert(await $('#compareCode').isDisabled())
  assert.equal(await $('#compareHistory pre').count(),0)
  assert.equal(await p.evaluate(()=>calls.filter(c=>c[0]==='code_approve').length),1)
  assert.deepEqual(errors,[])
  console.log('PASS code copy, missing editor, exact preview, substituted signer, reset',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
