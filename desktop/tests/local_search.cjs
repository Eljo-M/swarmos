// SPDX-License-Identifier: MIT
// node desktop/tests/local_search.cjs. In-memory IPC, no picker, network,
// models, Explorer, local search or real user data.
'use strict'
const assert=require('node:assert/strict')
const path=require('node:path')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),root='http://swarm.test/'

async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?620:830},offline:true,reducedMotion:'reduce',serviceWorkers:'block'})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 p.setDefaultTimeout(4000)
 await p.route('**/*',route=>{
  const url=route.request().url(),name=url.slice(root.length)
  if(!url.startsWith(root)||!/^[-.a-z]+\.(css|html|js)$/.test(name)){errors.push(url);return route.abort()}
  return route.fulfill({path:path.join(ui,name)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[]
  const listeners={}
  window.flavor='cancel'
  const anchor={v:1,run:'a'.repeat(32),public_key:light?'04'+'c'.repeat(128):'c'.repeat(64),final_hash:'b'.repeat(64),nonce:'d'.repeat(64),count:2}
  window.__TAURI__={event:{listen:async(name,fn)=>{listeners[name]=fn;return ()=>delete listeners[name]}},
   core:{invoke:async(cmd,args)=>{
    if(['inventory','online_saved','displays'].includes(cmd))return []
    if(cmd==='office_status')return {excel:'missing',word:'missing'}
    if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
    calls.push([cmd,structuredClone(args)])
    if(cmd==='local_reveal'){
     if(flavor==='expired')throw Error('Expired')
     return {...anchor,run:'e'.repeat(32)}
    }
    if(cmd==='local_find'){
     if(flavor==='cancel')return null
     if(flavor==='failed')throw Error('Not available')
     const {mode,recursive}=args.request,duplicate=mode==='duplicates'
     const hits=[1,2].map(n=>{
      const name='invoice-'+n+'-'+('X'.repeat(100))+'.txt'
      return {name,relative:recursive?'Folder\\'+name:name,id:String(n).repeat(32),size:310,worker:n,
       group:duplicate?1:0,count:mode==='text'?2:0,lines:mode==='text'?[4,19]:[],digest:mode==='names'?'':'f'.repeat(64)}
     })
     const result={anchor,run:anchor.run,mode,folder:'Fixture',scanned:9,skipped:3,workers:2,truncated:false,total:2,groups:duplicate?1:0,hits}
     listeners['local-find-step']({payload:{run:anchor.run,stage:mode,worker:1,relative:hits[0].relative}})
     window.seenProgress=document.querySelector('.findLane')?.textContent||''
     if(flavor==='duplicate-id')hits[0].id=hits[1].id
     if(flavor==='bad-digest')hits[0].digest='1'.repeat(64)
     if(flavor==='bad-anchor')result.anchor={...anchor,run:'5'.repeat(32)}
     if(flavor==='tampered-path')hits[0].relative='../other'
     if(flavor==='partial'){result.truncated=true;result.total=3}
     if(flavor==='empty'){result.hits=[];result.total=0;result.groups=0}
     return structuredClone(result)
    }
    throw Error('Unexpected IPC '+cmd)
   }}
  }
 },light)
 const get=s=>p.locator(s),active=s=>get('.turn:last-child '+s)
 const submit=async text=>{
  await get('#prompt').fill(text)
  await get('#send').click()
  await active('.findForm').waitFor()
 }
 const launch=async mode=>{
  await p.evaluate(value=>window.flavor=value,mode)
  await active('.findPanel button.primary').click()
  await p.waitForFunction(()=>!busy)
 }
 const fit=()=>p.evaluate(()=>Array.from(document.querySelectorAll('.turn:last-child :is(.findPanel,.findForm,.findView,.findRow,.findMeta)')).every(n=>n.scrollWidth<=n.clientWidth+1))
 try{
  await p.goto(root+'index.html')
  await p.waitForFunction(()=>!scanning)
  await p.evaluate(()=>{$('recommend').checked=false;$('size').value=6})
  await submit('Find local files named invoice')
  assert.equal(await active('.findTerm input').inputValue(),'invoice')
  assert.equal(await active('.findModes [aria-pressed=true]').textContent(),'Filenames')
  assert.equal(await active('.findSettings select').inputValue(),'4')
  assert.deepEqual(await p.evaluate(()=>calls),[])
  assert(await fit())
  await launch('cancel')
  assert.match(await active('.status').textContent(),/canceled/)
  assert.deepEqual(await p.evaluate(()=>calls),[['local_find',{request:{mode:'names',query:'invoice',recursive:false,workers:4}}]])
  await active('.findSettings input').check()
  await active('.findSettings select').selectOption('2')
  await launch('ok')
  assert.equal(await active('.findRow').count(),2)
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['local_find',{request:{mode:'names',query:'invoice',recursive:true,workers:2}}])
  assert.match(await p.evaluate(()=>seenProgress),/Worker 1/)
  assert.equal(await active('.findLane').count(),0)
  assert(await fit())
  await active('.findShow').first().press('Enter')
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['local_reveal',{run:'a'.repeat(32),id:'1'.repeat(32)}])
  assert.match(await active('.findHandoff').first().textContent(),/Explorer requested/)
  await p.evaluate(()=>window.flavor='expired')
  await active('.findShow').last().click()
  assert.match(await active('.findHandoff').last().textContent(),/unconfirmed/)
  await active('.findBar button').last().click()
  await active('.findModes button').nth(1).click()
  await launch('partial')
  assert.match(await active('.findLimit').textContent(),/2 of 3/)
  assert.match(await active('.findLines').first().textContent(),/4, 19/)
  await active('.findRow summary').first().click()
  assert(await fit())
  await submit('Find duplicates in my folder')
  assert.equal(await active('.findModes [aria-pressed=true]').textContent(),'Duplicates')
  assert.equal(await active('.findTerm input').inputValue(),'')
  for(const value of ['bad-digest','duplicate-id','bad-anchor','tampered-path','failed']){
   await launch(value)
   assert.equal(await active('.findShow').count(),0)
   assert.match(await active('.status').textContent(),/verify|interrupted/)
  }
  await launch('ok')
  assert.equal(await active('.findGroup').count(),1)
  assert(await fit())
  await submit('Search the contents of my files for quarterly results')
  assert.equal(await active('.findModes [aria-pressed=true]').textContent(),'In documents')
  await launch('empty')
  assert.match(await active('.findEmpty').textContent(),/No matches/)
  await submit('Search my files for quarterly results')
  assert.equal(await active('.findModes [aria-pressed=true]').textContent(),'Filenames')
  assert.equal(await active('.findTerm input').inputValue(),'quarterly results')
  assert(await p.evaluate(()=>calls.every(([cmd])=>cmd==='local_find'||cmd==='local_reveal')))
  assert.deepEqual(errors,[])
  console.log('PASS local search',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
