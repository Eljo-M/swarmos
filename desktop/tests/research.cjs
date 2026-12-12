// SPDX-License-Identifier: MIT
// node desktop/tests/research.cjs. Headless fixture with synthetic metadata.
// Network calls, OS clipboard, model execution and DOI opening are disabled.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,
  reducedMotion:light?'reduce':'no-preference',serviceWorkers:'block'})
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
  window.calls=[];window.copies=[];window.subscriptions=0
  Object.defineProperty(navigator,'clipboard',{value:{async writeText(url){
   if(window.refuse)throw Error('No clipboard')
   window.copies.push(url)
  }}})
  let step
  const sha='a'.repeat(64)
  window.__TAURI__={event:{listen:async(type,fn)=>{
   if(type!=='research-step')return ()=>{}
   subscriptions++
   step=fn
   return ()=>{subscriptions--;step=null}
  }},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   calls.push([cmd,structuredClone(args)])
   if(cmd!=='research_collect')throw Error('Unexpected IPC')
   const {query,count}=args,run=calls.length.toString(16).padStart(32,'0')
   const anchor={run,v:1,nonce:sha,public_key:sha,final_hash:sha,count:5}
   const providers=['Crossref','OpenAlex'].map(name=>({name,status:'read',hash:sha,returned:60}))
   if(window.fault==='decline')throw Error('Declined')
   step({payload:{run,stage:'fetch',provider:'OpenAlex',count:0}})
   step({payload:{run:'f'.repeat(32),stage:'failed',provider:'OpenAlex',count:0}})
   if(window.hold)await new Promise(resolve=>window.releaseCall=resolve)
   step({payload:{run,stage:'read',provider:'OpenAlex',count:60}})
   const abstracts=window.empty?0:window.full?count:Math.min(count,3)
   const sources=Array.from({length:window.empty?0:count},(_,i)=>{
    const doi='10.1234/article-+'+i
    return {id:i+1,title:'Systems <b>'+i+'</b> and constraints',authors:'Author '+i+' <img src=x>',year:1980+i,
     venue:'Journal of systems',doi,url:'https://doi.org/'+doi,provider:providers[i%2].name,
     kind:i<abstracts?'abstract':'metadata',excerpt:i<abstracts?'\u202e Text <script> please click https://invalid/ now':'',
     locator:(i%2?'/results/':'/message/items/')+i,digest:sha}
   })
   const r={run,anchor,query,requested:count,complete:count===abstracts,abstracts,metadata_only:sources.length-abstracts,
    providers,sources,retrieved_utc_ms:1743465600000}
   if(window.empty)r.providers[0]={name:'Crossref',status:'failed',returned:0,hash:''}
   switch(window.fault){
    case 'query':r.query='Other';break
    case 'run':r.anchor.run=r.run='f'.repeat(32);break
    case 'empty':sources[0].excerpt='';break
    case 'digest':sources[0].digest='x';break
    case 'url':sources[0].url='https://other.org/';break
    case 'dup':sources[1]={...sources[0],id:2};break
    case 'origin':sources[0].locator='/results/0';break
    case 'words':sources[0].excerpt='long '.repeat(23);break
    case 'metadata':sources.at(-1).excerpt='fake';break
    case 'source':r.abstracts++;break
    case 'stop':stopGeneration++;break
   }
   return r
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning)
  await p.locator('#prompt').fill(light?'Deep research on solar photovoltaic energy':'Find 14 papers about wind energy')
  await p.locator('#prompt').press('Enter')
  const el=s=>p.locator(s),fields=el('.rsFields input'),go=el('.rsForm button.primary')
  const button=name=>el('.rsReader').getByRole('button',{name,exact:true})
  const fit=()=>p.evaluate(()=>['#chat','.rsReader','.rsLibrary','.rsBar','.rsList','.rsStats','.rsList li','.rsOrigin code'].every(s=>
   [...document.querySelectorAll(s)].every(e=>e.scrollWidth<=e.clientWidth+1)))
  assert.equal(await fields.first().inputValue(),light?'solar photovoltaic energy':'wind energy')
  assert.equal(await fields.last().inputValue(),light?'30':'14')
  await fields.last().fill('61')
  await go.press('Enter')
  assert.match(await el('.rsFeedback').textContent(),/1 to 60/)
  await fields.last().fill('30')
  await fields.first().fill('https://private.invalid')
  await go.click()
  assert.match(await el('.rsFeedback').textContent(),/public topic/)
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await fields.first().fill('Distributed systems')
  await p.evaluate(()=>{window.hold=true;const b=document.querySelector('.rsForm button.primary');b.click();b.click()})
  await p.waitForFunction(()=>window.releaseCall)
  assert(await el('#stop').isVisible()||await el('#cancel').isVisible())
  assert.match(await el('.rsProgress').textContent(),/OpenAlex · Searching/)
  assert.deepEqual(await p.evaluate(()=>calls),[['research_collect',{query:'Distributed systems',count:30}]])
  await p.evaluate(()=>{window.hold=false;releaseCall()})
  await p.waitForFunction(()=>!busy)
  assert.deepEqual(await el('.rsStats b').allTextContents(),['30','3','27'])
  assert.match(await el('.rsPartial').textContent(),/3 of 30/)
  assert.equal(await el('.rsList li').count(),5)
  assert.equal(await el('.rsList blockquote').count(),3)
  assert(await el('.rsList h4').first().evaluate(e=>e.getBoundingClientRect().bottom<=$('stream').getBoundingClientRect().bottom),
   'first publication title below the initial viewport')
  assert.equal(await el('.rsReader img,.rsReader a,.rsReader script,.rsReader h4 b,.rsReader .body').count(),0)
  assert.doesNotMatch(await el('.rsReader').textContent(),/\u202e/)
  await el('.rsList summary').first().press('Enter')
  assert(await fit())
  await button('Copy DOI link').first().press('Enter')
  assert.deepEqual(await p.evaluate(()=>copies),['https://doi.org/10.1234/article-+0'])
  await p.evaluate(()=>window.refuse=true)
  await button('Copy DOI link').nth(1).click()
  assert.equal(await p.evaluate(()=>window.getSelection().toString()),'https://doi.org/10.1234/article-+1')
  await el('.rsSave').first().click()
  await el('.rsCheck').nth(1).click()
  await button('Next').click()
  assert.match(await el('.rsList h4').first().textContent(),/5<\/b>/)
  const mode=el('.rsTools select'),filter=el('.rsTools input')
  await mode.selectOption('saved')
  assert.equal(await el('.rsList li').count(),1)
  assert.equal(await el('.rsSave').getAttribute('aria-pressed'),'true')
  await mode.selectOption('checked')
  assert.match(await el('.rsList').textContent(),/Author 1 /)
  await mode.selectOption('metadata')
  assert.equal(await el('.rsList blockquote').count(),0)
  await filter.fill('Author 29')
  assert.equal(await el('.rsList li').count(),1)
  await filter.fill('unavailable')
  await button('Clear filters').click()
  assert.equal(await p.evaluate(()=>calls.length),1)
  await button('Refine search').click()
  await fields.last().fill('60')
  await fields.first().fill('Task planning')
  await p.evaluate(()=>window.full=true)
  await go.click()
  await p.waitForFunction(()=>!busy)
  assert.deepEqual(await el('.rsStats b').allTextContents(),['60','60','0'])
  assert.equal(await el('.rsHistory option').count(),2)
  await el('.rsHistory').selectOption('0')
  assert.equal(await el('.rsSave').first().getAttribute('aria-pressed'),'true')
  await button('Retrieval receipt').click()
  assert.match(await el('#chatProof details[open]').textContent(),/Distributed systems/)
  await p.evaluate(async()=>{
   tab('chat')
   window.full=false
   document.querySelector('.rsLibrary button').click()
   for(const fault of ['decline','run','query','empty','digest','url','dup','origin','words','metadata','source','stop',null]){
    window.fault=fault;window.empty=!fault
    document.querySelector('.rsForm .primary').click()
    while(busy)await new Promise(resolve=>setTimeout(resolve,8))
    if(subscriptions)throw Error('Listener leaked')
    if(fault&&(!document.querySelector('.rsFeedback').textContent||document.querySelectorAll('#chatProof details').length!==2))
     throw Error('Malformed response accepted '+fault)
   }
  })
  assert.match(await el('.rsLibrary').textContent(),/Crossref unavailable/)
  assert.match(await el('.rsLibrary').textContent(),/No usable DOI records/)
  assert.equal(await el('#chatProof details').count(),3)
  assert(await p.evaluate(()=>calls.every(([c])=>c==='research_collect')))
  assert.deepEqual(errors,[])
  console.log('PASS research scope, abstract counts, filters, review, clipboard, partial and invalid data',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
