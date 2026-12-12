// SPDX-License-Identifier: MIT
// Offline browser with synthetic app identities and signed-record shapes. No desktop input.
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
  const d={id:'left',x:-1280,y:-168,width:1280,height:800,dpi:96,primary:false}
  const windows=['Calculator','Paint','Writer','Code','Assistant'].map((app,i)=>({app,id:(i+1).toString().repeat(32),title:i?'<img src=x onerror=window.injected=true> Test '+i:''}))
  const anchor=(count,run='3'.repeat(32))=>({v:1,run,count,nonce:'a'.repeat(64),final_hash:'b'.repeat(64),public_key:'04'+'c'.repeat(128)})
  const token='9'.repeat(32)
  let layout,previous
  window.fault=''
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays')return [{...d,width:fault==='display'?1250:d.width},{...d,id:'main',x:0,y:0,primary:true}]
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='notepad_status')return {notepad:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='new_thread'||cmd==='halt')return
   if(cmd==='access_list')return {windows,anchor:anchor(2)}
   if(cmd==='layout_preview'){
    const restore=args.restore!==null,n=args.targets.length
    if(restore&&(args.restore!==token||n))throw Error('Wrong token')
    const tiles=restore?previous.map(t=>({window:t.window,before:t.after,after:t.before})):
     args.targets.map((id,i)=>({window:windows.find(w=>w.id===id),before:[-1200+100*i,-68+i*18,730,500],
      after:[-1280+(i%2)*640,-168+(i>1?400:0),640,n>2?400:800]}))
    layout={run:(++seq).toString(16).padStart(32,'0'),display:{...d},windows:structuredClone(tiles),restore,
     expires_utc_ms:Date.now()+89000,approval:seq.toString(16).padStart(64,'0')}
    if(fault==='overlap')layout.windows[0].after=[...layout.windows[1].after]
    if(fault==='offscreen')layout.windows[0].before[0]=-1281
    if(fault==='wrong-display')layout.display.id='main'
    if(fault==='expired')layout.expires_utc_ms=Date.now()-1
    if(fault==='order')layout.windows.reverse()
    if(fault==='stale')layout.windows[0].window.title+=' changed'
    if(fault==='wrong-restore')layout.windows[0].after[1]++
    if(fault==='approval')layout.approval+='0'
    if(fault==='delayed')await new Promise(resolve=>window.finish=resolve)
    return layout
   }
   if(cmd==='layout_run'){
    if(args.approval!==layout.approval)throw Error('Wrong approval')
    if(fault==='declined')throw Error('Declined')
    if(fault==='late')await new Promise(resolve=>window.finish=resolve)
    const ok=fault!=='unknown'
    const undo=ok&&!layout.restore
    if(undo)previous=structuredClone(layout.windows)
    const r={anchor:anchor(3,layout.run),approval:layout.approval,status:ok?'verified':'unknown',message:'<script>ignored</script>',
     restore:undo?token:null,restore_expires_utc_ms:undo?Date.now()+599990:null}
    if(fault==='signer')r.anchor.public_key='c'.repeat(64)
    if(fault==='mismatch')r.approval='a'.repeat(64)
    if(fault==='extra')r.anchor.count=4
    if(fault==='stale-id')r.anchor.run='a'.repeat(32)
    if(fault==='bad-pin')r.anchor.public_key='a'.repeat(128)
    if(fault==='token')r.restore='0'
    return r
   }
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const el=id=>p.locator('#'+id),click=id=>el(id).click(),idle=()=>p.waitForFunction(()=>!busy&&!scanning&&!readingDisplays)
 const fault=v=>p.evaluate(v=>window.fault=v,v),last=()=>p.evaluate(()=>calls.at(-1))
 const total=cmd=>p.evaluate(k=>calls.filter(([c])=>c===k).length,cmd)
 const rows=p.locator('#readerChoices input')
 const choose=async(n=2)=>{
  await p.evaluate(()=>openAccess({arrange:true}));await idle()
  if(!await el('display').inputValue())await el('display').selectOption('left')
  await click('findWindows');await idle()
  assert(await el('parallelPicker').evaluate(e=>e.open))
  assert(await el('layoutReview').isDisabled())
  for(const i of [1,0,2,3].slice(0,n))await rows.nth(i).check()
  assert(await el('layoutReview').isEnabled())
 }
 const preview=async(undo=false)=>{
  await click(undo?'layoutRestore':'layoutReview');await idle();await el('layoutDialog').waitFor()
  assert(await p.evaluate(()=>document.activeElement.id==='layoutCancel'))
  assert.match(await el('layoutScope').innerText(),/-1280, -168/)
  assert.equal(await p.locator('#layoutDialog img').count(),0)
  assert.equal(await p.evaluate(()=>!!window.injected),false)
  assert(await p.evaluate(()=>['layoutDialog','layoutRows','windowLayout'].every(k=>$(k).scrollWidth<=$(k).clientWidth+1)))
 }
 const accept=async()=>{await click('layoutContinue');await idle()}
 const success=async()=>{await choose();await preview();await accept();assert.match(await el('layoutState').innerText(),/arranged/)}
 try{
  await p.goto(url+'index.html');await idle()
  await el('prompt').fill('Tile my open windows side by side')
  await el('prompt').press('Enter');await idle()
  assert(await p.evaluate(()=>current==='pc'))
  assert.equal(await total('access_list'),0)
  assert(await el('findWindows').isDisabled())
  await el('display').selectOption('left')
  await click('findWindows');await idle()
  assert(await el('parallelPicker').evaluate(e=>e.open))
  await rows.nth(1).check();assert(await el('layoutReview').isDisabled())
  await rows.nth(0).check()
  await preview()
  assert.deepEqual(await last(),['layout_preview',{targets:['2'.repeat(32),'1'.repeat(32)],restore:null}])
  assert.equal(await p.locator('.waLayoutTile').count(),4)
  await p.keyboard.press('Tab')
  assert.equal(await p.locator('.waLayoutFocus').count(),2)
  await p.keyboard.press('Enter')
  assert.equal(await total('layout_run'),0)
  await p.keyboard.press('Escape');await el('layoutDialog').waitFor({state:'hidden'})
  await p.waitForFunction(()=>document.activeElement.id==='layoutReview')
  assert.equal(await total('layout_run'),0)
  await rows.nth(2).check();await rows.nth(3).check()
  assert(await rows.nth(4).isDisabled())
  await preview();assert.equal(await p.locator('.waLayoutTile').count(),8)
  await accept()
  assert.deepEqual(await last(),['layout_run',{approval:'2'.padStart(64,'0')}])
  assert.match(await el('layoutState').innerText(),/4 windows arranged/)
  assert.equal(await rows.count(),0)
  assert(await el('pcReceipt').isVisible())
  await click('findWindows');await idle()
  await preview(true)
  assert.deepEqual(await last(),['layout_preview',{targets:[],restore:'9'.repeat(32)}])
  await accept()
  assert.match(await el('layoutState').innerText(),/4 windows restored/)
  assert(await el('layoutRestore').isHidden())
  if(width===840&&!light){
   await choose()
   for(const test of ['approval','order','stale','wrong-display','expired','overlap','offscreen']){
    await fault(test);await click('layoutReview');await idle()
    assert(await el('layoutDialog').isHidden(),test)
    assert.match(await el('layoutHint').innerText(),/Preview unavailable/,test)
   }
   assert.equal(await total('layout_run'),2)
   for(const test of ['unknown','declined','mismatch','extra','stale-id','bad-pin','token']){
    await fault(test);await choose();await preview();await accept()
    assert.match(await el('layoutState').innerText(),/No confirmed/,test)
    assert(await el('layoutRestore').isHidden(),test)
   }
   await fault('');await success();await fault('wrong-restore')
   await click('layoutRestore');await idle()
   assert(await el('layoutDialog').isHidden());assert(await el('layoutRestore').isHidden())
   await fault('');await success();await fault('signer');await preview(true);await accept()
   assert.match(await el('layoutState').innerText(),/No confirmed/)
   await fault('');await choose();await preview()
   const before=await total('layout_run')
   await fault('display');await accept()
   assert.equal(await total('layout_run'),before)
   await fault('');await p.evaluate(()=>refreshDisplays());await idle()
   for(const code of ['delayed','late']){
    await fault(code);await choose()
    if(code==='late'){await preview();await click('layoutContinue')}
    else await click('layoutReview')
    await p.waitForFunction(()=>!!window.finish)
    await click('stop');await p.evaluate(()=>{window.finish();window.finish=null});await idle()
    assert(await el('layoutDialog').isHidden())
    assert(await el('layoutRestore').isHidden())
    if(code==='late')assert.match(await el('layoutState').innerText(),/No confirmed/)
   }
   await fault('');await success();await p.evaluate(()=>arrangeUI.reset())
   assert(await el('layoutResult').isHidden())
  }
  assert.deepEqual(await p.evaluate(()=>calls.map(([k])=>k).filter(k=>!['access_list','layout_preview','layout_run','halt'].includes(k))),[])
  assert.deepEqual(errors,[])
  console.log('PASS independent layout review, exact geometry, explicit restore and session boundaries',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||(process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
