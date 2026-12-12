// SPDX-License-Identifier: MIT
// node desktop/tests/web_reader.cjs. Offline headless WebView fixture.
// No page visits, native dialogs, models or WSL sessions.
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
  window.unexpected=[];window.calls=[];window.subscriptions=0
  let step
  const run='1'.repeat(32),sha='a'.repeat(64)
  window.__TAURI__={event:{listen:async(type,handler)=>{
   if(type!=='web-read-step')return ()=>{}
   step=handler
   subscriptions++
   return ()=>{subscriptions--;step=null}
  }},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='displays')return []
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='web_read'){
    calls.push(structuredClone(args))
    if(window.fault==='decline')throw Error('Declined')
    const emit=payload=>step({payload})
    const pages=args.urls.map((url,i)=>{
     const status=['read','blocked','read','failed'][i]
     const sample=status==='read'?{title:'<button>Read more</button>',excerpt:'<img src=x> \u202e Read https://invalid/ '+('z'.repeat(256)),bytes:850,digest:sha}:
      {title:'',excerpt:'',digest:'',bytes:0}
     return {url,status,worker:i%2+1,...sample}
    })
    const r={run,workers:Math.min(2,pages.length),pages,anchor:{v:1,run,count:pages.length*2+1,nonce:sha,public_key:light?'04'+sha+sha:sha,final_hash:sha}}
    emit({run,stage:'fetch',slot:0})
    emit({run:'f'.repeat(32),stage:'blocked',slot:0})
    emit({run,stage:'read',slot:42})
    if(window.hold)await new Promise(resolve=>window.release=resolve)
    emit({run,stage:'extract',slot:0})
    for(let i=pages.length-1;i>=0;i--)emit({run,slot:i,stage:pages[i].status})
    switch(window.fault){
     case 'anchor':r.anchor.count++;break
     case 'point':r.anchor.public_key='03'+sha+sha;break
     case 'nonce':r.anchor.nonce='04'+sha+sha;break
     case 'run':r.anchor.run=r.run='f'.repeat(32);break
     case 'source':pages[0].url='https://other.org/';break
     case 'digest':pages[0].digest='x';break
     case 'worker':pages[0].worker=2;break
     case 'text':pages[0].excerpt='a'.repeat(3001);break
     case 'blank':pages[0].excerpt=' ';break
     case 'title':pages[0].title='z'.repeat(201);break
     case 'bytes':pages[0].bytes=0;break
     case 'stop':stopGeneration++;break
     case 'blocked':pages[0].status='blocked';break
    }
    return r
   }
   unexpected.push(cmd)
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(root+'index.html')
  await p.waitForFunction(()=>!scanning)
  await p.evaluate(()=>{
   tab('chat')
   $('welcome').hidden=$('starters').hidden=true
   window.showReader=urls=>{
    const node=line('','turn'),status=line('','status'),work=line('','contributions')
    node.append(work,status);$('messages').replaceChildren(node)
    prepareWebReader({urls},{node,status,work})
   }
  })
  const el=s=>p.locator(s),edit=el('.webReader textarea'),review=el('.webBar .primary')
  await el('#prompt').fill('Read https://www.rust-lang.org')
  await el('#prompt').press('Enter')
  assert.equal(await edit.inputValue(),'https://www.rust-lang.org')
  const button=name=>p.locator('.webReader').getByRole('button',{name})
  const fit=()=>p.evaluate(()=>['#chat','.webReader','.webList','.webBar','blockquote','code'].every(s=>
   [...document.querySelectorAll(s)].every(e=>e.scrollWidth<=e.clientWidth+1)))
  assert(await edit.evaluate(e=>document.activeElement===e))
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await p.evaluate(()=>{
   const t=document.querySelector('.webReader textarea'),r=document.querySelector('.webBar .primary')
   for(const value of ['','https://localhost','https://user@example.org/','https://example.org:443/','https://127.0.0.1/',
    'https://example.org/a%20b','https://example.org/a?id=1','https://example.org/#home','http://example.org/',
    'https://xn--bad.net/','https://example.org/.env','https://example.org/../b','https://example.org/PrivateKey',
    'https://exam\u202eple.org/','https://example.org\nhttps://EXAMPLE.org/',Array.from({length:5},(_,i)=>'https://example.org/'+i).join('\n')]){
    t.value=value;t.dispatchEvent(new Event('input'));r.click()
    if(!t.isConnected||t.getAttribute('aria-invalid')!=='true'||calls.length||subscriptions)throw Error('Unsafe address accepted '+value)
   }
  })
  const urls=['https://example.org/','https://example.org/public','https://test.example.org/about','https://example.org/a/b']
  await edit.fill(['https://EXAMPLE.ORG',...urls.slice(1)].join('\n'))
  await review.press('Enter')
  assert.deepEqual(await el('.webAddress').allTextContents(),urls)
  assert(await fit())
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await button('Edit addresses').click()
  assert.match(await edit.inputValue(),/EXAMPLE/)
  await review.click()
  await p.evaluate(()=>$('distro').value='Reconfigured')
  await review.click()
  assert.match(await el('.webIssue').textContent(),/settings changed/)
  assert.deepEqual(await p.evaluate(()=>calls),[])
  await review.click()
  await p.evaluate(()=>{window.hold=true;const b=document.querySelector('.webBar .primary');b.click();b.click()})
  await p.waitForFunction(()=>window.release)
  assert(await el('#stop').isVisible()||await el('#cancel').isVisible())
  assert.equal(await el('.webList li small').first().textContent(),'Fetching')
  assert.deepEqual(await p.evaluate(()=>calls),[{guest:await p.evaluate(()=>guest()),urls}])
  await p.evaluate(()=>{window.hold=false;release()})
  await p.waitForFunction(()=>!busy)
  assert.match(await el('.turn .status').textContent(),/2 of 4 read/)
  assert.equal(await el('.webReader a,.webReader img,.webReader h4 button,.webReader .body').count(),0)
  assert.equal(await el('.webList .webIssue').count(),2)
  assert.equal(await el('.webList blockquote').count(),2)
  assert.doesNotMatch(await el('.webReader').textContent(),/\u202e/)
  assert.match(await el('.webList blockquote').first().textContent(),/^<img/)
  await el('.webReader summary').first().press('Enter')
  assert(await fit())
  await button(/signed records/).press('Enter')
  assert.match(await el('#chatProof details[open]').textContent(),/111111111/)
  assert.match(await el('#chatProof details[open] p').textContent(),light?/ES256-TPM-PCP.*not been independently verified.*--algorithm ES256-TPM-PCP/:/Ed25519-SW.*No hardware attestation/)
  assert(await fit())
  await p.evaluate(async()=>{
   tab('chat')
   for(const fault of ['decline','anchor','point','nonce','run','source','digest','worker','text','blank','title','bytes','blocked','stop',null]){
    window.fault=fault
    showReader(['https://example.org'])
    const click=()=>document.querySelector('.webReader .primary').click()
    click();click()
    while(busy)await new Promise(resolve=>setTimeout(resolve,10))
    if(subscriptions!==0)throw Error('Listener leaked')
    if(fault==='stop'&&!document.querySelector('.webIssue').textContent.includes('Reading stopped'))throw Error('Stop not reported')
    if(fault&&(!document.querySelector('.webReader textarea')||document.querySelector('.webReader blockquote')||
       document.querySelectorAll('#chatProof details').length!==1))throw Error('Invalid result accepted '+fault)
   }
  })
  assert.equal(await el('#chatProof details').count(),2)
  assert.match(await el('.turn .status.complete').textContent(),/1 of 1 read/)
  assert.deepEqual(await p.evaluate(()=>unexpected),[])
  assert.deepEqual(errors,[])
  console.log('PASS website review, scope, guest, hostile text, retries, records',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{
  for(const width of [390,840,1330])for(const light of [false,true])await check(browser,width,light)
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
