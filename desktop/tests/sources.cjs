// SPDX-License-Identifier: MIT
// node desktop/tests/sources.cjs. Headless fixture only. No network or model.
'use strict'
const path=require('node:path')
const fs=require('node:fs')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui')
const root='http://swarm.test/'

async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:850},offline:true,serviceWorkers:'block',reducedMotion:'reduce'})
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 p.setDefaultTimeout(5000)
 await p.route('**/*',route=>{
  const url=route.request().url()
  const name=url.slice(root.length)
  if(!url.startsWith(root)||!/^[-.a-z]+\.(css|html|js)$/.test(name)){
   errors.push(url)
   return route.abort()
  }
  return route.fulfill({path:path.join(ui,name)})
 })
 await p.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[]
  const anchor={run:'search-proof',count:3}
  const query='Computer graphics'
  const hits=[1,2].map(id=>({id,revision:71+id,title:'<b>Graphics</b> '+id,
   url:'https://en.wikipedia.org/w/index.php?oldid='+(71+id),
   extract:id===1?'<img src=https://example.invalid> \u202e [Visit](javascript:alert(1)) '+('x'.repeat(100)):''}))
  const result={query,results:hits,anchor,retrieved_utc_ms:1743465600000,
   attribution:'English Wikipedia contributors · excerpts abridged · CC BY-SA 4.0 · https://creativecommons.org/licenses/by-sa/4.0/'}
  window.sample=structuredClone(result)
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return []
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='source_search'){
    if(window.decline)throw Error('Declined')
    return structuredClone(sample)
   }
   if(cmd==='source_open'){
    if(window.rejectOpen)throw Error('Unavailable')
    return {run:'open-proof',count:3}
   }
   if(cmd==='gallery_run'){
    const photo={title:'One picture',slot:1,width:20,height:16,source:'https://example.invalid/',
     file:'1.jpg',preview:document.createElement('canvas').toDataURL('image/jpeg'),hash:'a'.repeat(64)}
    return {anchor:{run:'photos',count:5},photos:[photo],count:2,query:'birds',message:'1 of 2 pictures'}
   }
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(root+'index.html')
  await p.waitForFunction(()=>!scanning)
  const el=s=>p.locator(s)
  await p.evaluate(()=>{
   tab('chat')
   $('welcome').hidden=$('starters').hidden=true
   window.panel=()=>{
    const node=line('','turn'),status=line('','status'),work=line('','contributions')
    node.append(work,status)
    $('messages').replaceChildren(node)
    return {node,work,status}
   }
  })
  await p.evaluate(()=>runSources({query:'Computer graphics'},panel()))
  assert.deepEqual(await p.evaluate(()=>calls),[['source_search',{query:'Computer graphics'}]])
  assert.equal(await el('.sourceItem').count(),2)
  assert.equal(await el('.sourceReader img,.sourceReader a,.sourceReader b,.sourceReader .body').count(),0)
  assert.match(await el('.sourceText blockquote').textContent(),/^<img src=/)
  assert.doesNotMatch(await el('.sourceText blockquote').textContent(),/\u202e/)
  assert.equal(await el('.sourceReader time').getAttribute('datetime'),'2025-04-01T00:00:00.000Z')
  assert.match(await el('.sourceCredit').textContent(),/CC BY-SA 4\.0/)
  assert.match(await el('.sourceReader').textContent(),/No excerpt available/)
  await el('.citationDetail summary').first().press('Enter')
  assert(await el('.citationDetail p').nth(1).isVisible())
  assert(await p.evaluate(()=>['.sourceReader','.sourceText','.citationActions','#chat'].every(s=>
   [...document.querySelectorAll(s)].every(e=>e.scrollWidth<=e.clientWidth+1))))
  const button=el('.openCitation').first()
  await button.press('Enter')
  assert.deepEqual(await p.evaluate(()=>calls.slice(1)),[['source_open',{revision:72}]])
  await el('.citationActions button:not(.openCitation)').click()
  assert.match(await el('#chatProof details[open]').textContent(),/open-proof/)
  await p.evaluate(()=>{tab('chat');window.rejectOpen=true})
  await el('.openCitation').last().click()
  assert.match(await el('.citationStatus').last().textContent(),/unconfirmed/)
  assert.equal(await el('#chatProof details').count(),2)
  await el('.sourceHead button').click()
  assert(await p.evaluate(()=>document.activeElement.closest('details').textContent.includes('search-proof')))
  await p.evaluate(async()=>{
   tab('chat')
   const original=sample,query=sample.query
   for(const change of [
    s=>s.results[0].url='https://example.invalid',
    s=>s.results[0].revision=Number.MAX_SAFE_INTEGER+1,
    s=>s.results.push(s.results[0]),
    s=>s.query='other',
    s=>s.anchor=null,
    ()=>window.decline=true
   ]){
    window.sample=structuredClone(original)
    change(sample)
    const failed=await runSources({query},panel()).then(()=>false,()=>true)
    if(!failed||document.querySelector('.sourceReader')||!document.querySelector('.status.sourcesIncomplete'))
     throw Error('Malformed or declined search accepted')
   }
   window.decline=false
   window.sample={...original,results:[]}
   await runSources({query},panel())
  })
  assert.match(await el('.sourceReader').textContent(),/No matching articles/)
  assert.equal(await el('.openCitation').count(),0)
  assert.equal(await el('#chatProof details').count(),3)
  await p.evaluate(()=>runGallery({count:2,workers:2,query:'birds'},panel()))
  assert.match(await el('.turn .status:not(.complete)').textContent(),/Incomplete search.*1 of 2/)
  assert.equal(await el('.photoCard[data-phase=failed]').count(),1)
  const photo=el('.photoImage')
  await p.evaluate(()=>{$('prompt').focus();document.querySelector('.photoImage').click()})
  await p.keyboard.press('Escape')
  await el('.photoViewer').waitFor({state:'detached'})
  assert(await photo.evaluate(n=>document.activeElement===n))
  assert.deepEqual(errors,[])
  console.log('PASS citations, handoff, bad responses and partial gallery',width,light?'light':'dark')
 }finally{await p.close()}
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
