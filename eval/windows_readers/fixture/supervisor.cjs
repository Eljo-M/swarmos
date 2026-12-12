// SPDX-License-Identifier: MIT
// Isolated test subject only. Never accepts user-supplied target, text or browser.
'use strict'
const assert=require('node:assert/strict')
const {hash,jsonHash,chain,checkScan,verbs,states}=require('./verify.cjs')
const path=require('node:path')
const fs=require('node:fs')
const cp=require('node:child_process')
const {chromium}=require('playwright')
const at=(...s)=>path.join(__dirname,...s)
const subject=at('subject','SwarmOS.exe')
const id=fs.readFileSync(at('appstage','id'),'ascii').trim()
const pins=JSON.parse(fs.readFileSync(at('pins.json')))
const write=(name,x)=>fs.writeFileSync(name,JSON.stringify(x,null,2)+'\n',{flag:'wx'})
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms))
const titles=['Atlas Reader Fixture','Maple Reader Fixture']
let stage='integrity'
async function poll(fn,ms=18000){
 const end=Date.now()+ms
 while(Date.now()<end){const v=await fn();if(v)return v;await wait(60)}
 throw Error('Time limit')
}
const env=(dir)=>({...process.env,TEMP:dir,TMP:dir})
function heldChild(proc){
 const h={proc,out:'',failed:false}
 proc.stdout.on('data',part=>{h.out+=String(part)})
 proc.stderr.resume()
 proc.on('error',()=>{h.failed=true})
 proc.on('exit',code=>{if(code!==0)h.failed=true})
 return h
}
const auto=process.argv[2]==='--approve-synthetic-only'
let screen
function native(child,dir){
 assert(child.pid>0&&child.exitCode===null)
 const helper=at('FixtureDialogs.exe')
 assert.equal(hash(fs.readFileSync(helper)),fs.readFileSync(at('appstage','dialogHash'),'ascii').trim())
 return heldChild(cp.spawn(helper,[String(child.pid),screen.id,auto?'--approve-synthetic-only':'--manual'],
    {cwd:dir,env:env(dir),windowsHide:true,stdio:['ignore','pipe','pipe']}))
}
function store(root,anchor,name,files){
 assert.match(anchor.run,/^[0-9a-f]{32}$/)
 const paths=[root,process.env.LOCALAPPDATA].map(base=>path.join(base,id,'Workspaces','access-'+anchor.run)).filter(x=>fs.existsSync(x))
 assert.equal(paths.length,1)
 const source=paths[0]
 assert(!fs.lstatSync(source).isSymbolicLink())
 assert.deepEqual(fs.readdirSync(source).sort(),files.slice().sort())
 const dest=path.join(root,'evidence',name)
 fs.mkdirSync(dest)
 const out={}
 for(const file of files){
  const src=path.join(source,file),st=fs.lstatSync(src)
  assert(st.isFile()&&!st.isSymbolicLink()&&st.size<131073)
  const bytes=fs.readFileSync(src)
  if(file!=='plan.json')fs.writeFileSync(path.join(dest,file),bytes,{flag:'wx'})
  out[file]=bytes
 }
 assert.deepEqual(JSON.parse(out['anchor.json']),anchor)
 return out
}
function verify(root,listing,preview,result,fixtures,on){
 // Target uses a different field order than C# Window.Json. Reproduce the
 // signed Rust struct encoding using the independently observed lease fields.
 fixtures=fixtures.map(({id,app,image,pid,hwnd,started,title})=>({id,app,image,pid,hwnd,started,title}))
 const label=on?'on':'off'
 const files=['anchor.json','receipts.jsonl','plan.json']
 const list=store(root,listing.anchor,label+'-listing',files)
 const listPlan=hash(list['plan.json'])
 assert.deepEqual(JSON.parse(list['plan.json']),['windows.uia.read.v1',listing.anchor.run,'access.list',screen,''])
 chain(listing.anchor,list['receipts.jsonl'],listPlan,jsonHash(['windows.uia.v1',pins.testOnly,'one-display','no-input-injection','no-retry']),
       ['access.list','access.list'],['prepared','observed'],[listPlan,jsonHash(fixtures)])
 const run=store(root,result.anchor,label,[...files,'timeline.json'])
 const plan=hash(run['plan.json'])
 assert.equal(plan,preview.approval)
 const manifest=JSON.parse(run['plan.json'])
 assert.deepEqual(manifest,{schema:'windows.uia.readers.v1',run:preview.run,expires_utc_ms:preview.expires_utc_ms,display:screen,
      inventory:jsonHash([screen]),listing_anchor_hash:hash(list['anchor.json']),targets:fixtures.map(jsonHash),overlay:on,companion:pins.testOnly})
 const data=JSON.parse(run['timeline.json'])
 assert.deepEqual(data,result.timeline)
 assert.equal(result.anchor.run,preview.run)
 assert.equal(result.approval,preview.approval)
 const policy=jsonHash(['windows.uia.readers.v1','visible-controls-only','distinct-processes','no-input',on,pins.testOnly])
 const outputs=[plan,plan,...data.lanes.map(jsonHash),hash(run['timeline.json'])]
 chain(result.anchor,run['receipts.jsonl'],plan,policy,verbs,states,outputs)
 // Counterfactual in memory only. A valid chain must reject a different observation.
 const damaged=outputs.slice();damaged[4]=hash('tampered timeline')
 assert.throws(()=>chain(result.anchor,run['receipts.jsonl'],plan,policy,verbs,states,damaged))
 const stats=checkScan(data,on)
 for(const [i,l] of data.lanes.entries()){
   for(const m of l.scan.markers){
     const x=m.x-screen.x, y=m.y-screen.y
     assert(x>0&&x<screen.width&&y>0&&y<screen.height)
     assert(i===0?x<600:x>screen.width-600)
   }
 }
 return {...stats,anchor:result.anchor,listing_anchor:listing.anchor,plan_hash:plan}
}
async function main(){
 assert.match(id,/^dev\.swarmos\.lab[a-f0-9]{12}$/)
 const binary=fs.readFileSync(subject)
 assert.equal(hash(binary),fs.readFileSync(at('appstage','sha256'),'ascii').trim())
 assert(binary.includes(id)&&binary.includes(pins.testOnly))
 assert.equal(hash(fs.readFileSync(at('subject/runtime/SwarmActions.exe'))),pins.testOnly)
 assert.equal(hash(fs.readFileSync(at('runtime/SwarmActions.exe'))),pins.release)
 assert.equal(hash(fs.readFileSync(at('Owned.exe'))),pins.fixture)
 const displays=JSON.parse(cp.execFileSync(at('runtime/SwarmActions.exe'),['displays'],{windowsHide:true,input:''}))
 assert.equal(displays.length,1)
 screen=displays[0]
 assert(screen.primary&&screen.width>=Math.max(1200,890*screen.dpi/96+40)&&screen.height>=640*screen.dpi/96+416&&screen.dpi<=144)
 const root=fs.mkdtempSync(at('live-'))
 const profile=fs.mkdtempSync(at('..','np'))
 fs.mkdirSync(path.join(root,'evidence'))
 console.log('Isolated run',path.basename(root))
 const child=cp.spawn(subject,[],{cwd:root,windowsHide:true,stdio:'ignore',env:{
   ...process.env,LOCALAPPDATA:root,OLLAMA_MODELS:path.join(root,'Empty'),
   HF_HOME:path.join(root,'Empty'),HF_HUB_CACHE:path.join(root,'Empty'),WEBVIEW2_USER_DATA_FOLDER:profile,
   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --disable-background-networking'
 }})
 let browser,page,helper,session,token
 const faults=[]
 const report=[]
 const alive=()=>{
   if(child.exitCode!==null||helper?.failed||session?.failed||faults.length)throw Error('Child failure')
 }
 try{
  stage='connect private WebView'
  const file=path.join(profile,'EBWebView','DevToolsActivePort')
  const parts=await poll(()=>{
   alive()
   if(fs.existsSync(file)){
    const lines=fs.readFileSync(file,'utf8').trim().split(/\r?\n/)
    if(lines.length===2)return lines
   }
  },30000)
  assert(/^\d+$/.test(parts[0])&&Number(parts[0])<=65535&&/^\/devtools\/browser\/[a-f0-9-]+$/i.test(parts[1]))
  stage='CDP handshake'
  browser=await chromium.connectOverCDP('ws://127.0.0.1:'+parts.join(''),{timeout:15000})
  stage='locate tauri.localhost'
  page=await poll(()=>{
   const pages=browser.contexts().flatMap(c=>c.pages()).filter(p=>/^https?:\/\/tauri\.localhost(\/|$)/.test(p.url()))
   assert(pages.length<=1)
   return pages[0]
  })
  page.on('pageerror',()=>faults.push('WebView failed'))
  page.on('dialog',async d=>{faults.push('Unexpected dialog');await d.dismiss().catch(()=>{})})
  page.setDefaultTimeout(15000)
  await page.waitForSelector('#prompt')
  stage='move owned test subject'
  helper=native(child,root)
  await poll(()=>{alive();return helper.out.includes('placed-lab')})
  stage='start controlled fixture windows'
  session=heldChild(cp.spawn(process.env.LAB_PYTHON,['-I','-B',at('session.py'),'hold'],{cwd:root,windowsHide:true,env:env(root),stdio:['ignore','pipe','pipe']}))
  const ready=await poll(()=>{alive();if(session.out.includes('\n'))return JSON.parse(session.out.split('\n')[0])})
  token=ready.close_token
  assert.match(token,/^[0-9a-f]{12}$/)
  assert.deepEqual(ready.fixtures.map(w=>w.title),titles)
  assert(ready.fixtures.every(w=>w.image==='Owned.exe'))
  assert.notEqual(ready.fixtures[0].pid,ready.fixtures[1].pid)
  stage='passive replies'
  await page.evaluate(async()=>{
   const callbacks=window.__TAURI_INTERNALS__.callbacks
   if(!(callbacks instanceof Map)||Object.hasOwn(callbacks,'set'))throw Error()
   const native=callbacks.set,seen={list:[],preview:[],result:[],events:[]}
   Object.defineProperty(window,'__readerTest',{value:seen})
   Object.defineProperty(callbacks,'set',{value:function(key,fn){
      return native.call(this,key,function(value){
       if(Array.isArray(value?.windows)&&value?.anchor)seen.list.push(structuredClone(value))
       if(Array.isArray(value?.windows)&&value?.approval)seen.preview.push(structuredClone(value))
       if(value?.timeline&&value?.anchor)seen.result.push(structuredClone(value))
       return fn.apply(this,arguments)
      })
   }})
   await window.__TAURI__.event.listen('parallel-step',e=>seen.events.push(structuredClone(e.payload)))
  })
  await page.click('[data-tab=pc]')
  for(const [n,on] of [false,true].entries()){
   stage='list '+n
   await page.click('#findWindows')
   await page.waitForSelector('#parallelPicker')
   await page.click('#parallelPicker summary')
   assert.deepEqual(await page.locator('#readerChoices label').allTextContents(),titles.map(s=>'Owned · '+s))
   assert.equal(await page.locator('#readerMarkers').isChecked(),false)
   stage='review '+n
   const choices=page.locator('#readerChoices input')
   await choices.nth(0).check()
   assert(await page.locator('#readerReview').isDisabled())
   await choices.nth(1).check()
   if(on)await page.check('#readerMarkers')
   await page.click('#readerReview')
   await page.waitForSelector('#readerContinue:enabled')
   const listing=await page.evaluate(i=>window.__readerTest.list[i],n)
   const preview=await page.evaluate(i=>window.__readerTest.preview[i],n)
   assert.deepEqual(preview.windows,listing.windows)
   assert.deepEqual(preview.windows.map(w=>w.title),titles)
   assert.equal(preview.overlay,on)
   assert.match(preview.approval,/^[0-9a-f]{64}$/)
   assert(preview.expires_utc_ms>Date.now())
   assert.equal(preview.windows.length,2)
   stage='wait for exact owned approval '+n
   await page.click('#readerContinue')
   await poll(async()=>{alive();return page.evaluate(i=>window.__readerTest.result.length===i+1,n)},auto?26000:55000)
   stage='read report '+n
   await page.waitForSelector('#readerResult')
   const result=await page.evaluate(i=>window.__readerTest.result[i],n)
   const events=await page.evaluate(run=>window.__readerTest.events.filter(e=>e.run===run),preview.run)
   assert.deepEqual(events.map(e=>e.slot+'-'+e.stage).sort(),['0-observed','0-starting','1-observed','1-starting'])
   assert.equal(await page.textContent('#readerResult h3'),'2 of 2 windows read')
   assert(await page.locator('#parallelPicker').isHidden())
   assert.equal(await page.locator('#readerResult .readerField').count(),12)
   stage='verify receipts '+n
   const entry=verify(root,listing,preview,result,ready.fixtures,on)
   stage='negative duplicate authorization '+n
   const stale=await page.evaluate(async approval=>{
    try{await window.__TAURI__.core.invoke('parallel_run',{approval});return false}
    catch(e){return String(e)==='Selection changed or expired. Refresh the windows and inspect again.'}
   },preview.approval)
   assert.equal(stale,true)
   assert.equal(await page.evaluate(()=>window.__readerTest.events.length),4*(n+1))
   report.push({...entry,events,stale_refused:stale})
   console.log('Verified',n,entry.counts,entry.overlap_us,entry.arrivals_ms)
  }
  stage='verify native helper'
  await poll(()=>{alive();return helper.proc.exitCode===0})
  assert.deepEqual(helper.out.trim().split(/\r?\n/),auto?['placed-lab','accepted-fixture-1','accepted-fixture-2']:['placed-lab'])
 }catch(e){
  if(browser)console.error('Child page origins',browser.contexts().flatMap(c=>c.pages()).map(p=>/^https?:\/\/tauri\.localhost/.test(p.url())?'tauri':p.url().split(':')[0].slice(0,18)))
  if(page&&!page.isClosed()){
   const summary=await page.evaluate(()=>({
    list:window.__readerTest?.list.length,preview:window.__readerTest?.preview.length,result:window.__readerTest?.result.length,
    events:window.__readerTest?.events.length,display:document.getElementById('display')?.options?.length,
    disabled:document.getElementById('findWindows')?.disabled,warning:!!document.getElementById('notice')?.textContent
   })).catch(()=>null)
   console.error('Diagnostics',summary,'Dialog progress',helper?.out?.trim().split(/\n/).length,'WebView failures',faults.length)
  }
  throw e
 }finally{
  try{
   if(helper?.proc.exitCode===null)helper.proc.kill()
   if(token&&session.proc.exitCode===null){
    cp.execFileSync(process.env.LAB_PYTHON,['-I','-B',at('session.py'),'close',token],{windowsHide:true,env:env(root)})
    await poll(()=>session.proc.exitCode!==null,8000)
   }
  }finally{
   if(browser)await browser.close().catch(()=>{})
   if(child.exitCode===null&&child.pid)child.kill()
  }
 }
 stage='verify fixture closure'
 assert.equal(session.proc.exitCode,0)
 assert(session.out.includes("[(0, b'effects=0'), (0, b'effects=0')]"))
 assert.equal(faults.length,0)
 write(path.join(root,'evidence','result.json'),{test_only:true,sha256:{...pins,subject:hash(binary)},approvals:auto?'two exact synthetic read-only prompts':'manual synthetic prompts',fixture_edits_and_activations:0,report})
 console.log('PASS 14 signed receipts, independent Merkle verification, both duplicate authorizations refused, zero fixture edits/activation.')
}
main().catch(e=>{
 const line=String(e.stack||'').match(/supervisor\.cjs:\d+:\d+/)
 console.error('FAILED',stage,e.name,line?.[0]||'UI timeout')
 process.exitCode=1
})
