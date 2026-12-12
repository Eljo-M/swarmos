// SPDX-License-Identifier: MIT
// Strictly synthetic records, files and Windows IPC. No guest or local file access.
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
  const listeners={},screen={id:'left',x:-1280,y:0,width:1280,height:720,dpi:96,primary:true}
  const hash='c'.repeat(64),files=['Reconciliation.xlsx','Brief.docx','Follow-up.eml']
  const key=light?'04'+'d'.repeat(128):'f'.repeat(64)
  let run='',r
  const emit=(slot,stage)=>listeners['reconcile-step']?.({payload:{run,slot,stage}})
  window.fault=''
  window.__TAURI__={event:{listen:async(k,f)=>{listeners[k]=f;return()=>{if(listeners[k]===f)delete listeners[k]}}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
   if(cmd==='displays')return [screen]
   if(cmd==='office_status')return {excel:'ready',word:'ready'}
   if(cmd==='notepad_status')return {notepad:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(['halt','new_thread','reveal'].includes(cmd))return
   if(cmd==='office_preview'){
    const q=args.request
    const table='reference\tstatement\tledger\tdelta\tstatus\nA\t90.00\t90.00\t0.00\tmatched\nB\t0.10\t0.11\t-0.01\tvariance\nC\t\t\t\tduplicate\nD\t5.00\t\t\tstatement_only\nE\t\t-1.00\t\tledger_only\n'
    return {approval:hash,display:screen,live:q.live,folder:'windows-abc',files:['Table.xlsx','Brief.docx'],
     expires_utc_ms:Date.now()+80000,table:fault==='office'?'Wrong table':table,brief:r.brief}
   }
   if(cmd==='reconcile_preview'){
    if(fault==='declined')return null
    if(fault==='unavailable')throw Error('WSL unavailable SECRET_TEST_PATH')
    run=(++seq).toString(16).padStart(32,'a')
    emit(0,'read');emit(1,'read');emit(1,'parsed')
    if(fault==='delay')await new Promise(resolve=>window.finish=resolve)
    if(fault!=='missing')emit(0,'parsed')
    const row=(reference,a,b,delta,status)=>({reference,statement:a.map(([at,amount])=>({at,amount})),
     ledger:b.map(([at,amount])=>({at,amount})),delta,status})
    const rows=[
     row('A',[['P1:L2','90.00']],[['A2:B2','90.00']],'0.00','matched'),
     row('B',[['P1:L3','0.10']],[['A3:B3','0.11']],'-0.01','variance'),
     row('C',[['P1:L4','4.00'],['P1:L5','-4.00']],[['A4:B4','0.00']],null,'duplicate'),
     row('D',[['P1:L6','5.00']],[],null,'statement_only'),
     row('E',[],[['A5:B5','-1.00']],null,'ledger_only')]
    r={run,approval:'b'.repeat(64),expires_utc_ms:Date.now()+290000,decimal:args.decimal,currency:args.currency,
     files,brief:'Amounts differ. <img src=x onerror=alert(1)>',email:'Subject: Please check references\n\nDraft only',
     sources:[{kind:'pdf',name:'statement.pdf',hash,bytes:123,rows:5},{kind:'xlsx',name:'ledger.xlsx',hash,bytes:99,rows:4}],
     totals:{statement:'95.10',ledger:'89.11',delta:'5.99',matched:1,exceptions:4},rows}
    if(fault==='paging'){
     for(let i=0;i<100;i++){
      rows.push(row('F'+String(i).padStart(3,'0'),[['P1:L'+(i+7),'0.00']],[],null,'statement_only'))
     }
     r.sources[0].rows+=100;r.totals.exceptions+=100
    }
    if(fault==='wrong')r.totals.delta='5.98'
    if(fault==='forged')r.rows[1].status='matched'
    if(fault==='source')r.sources[0].name='C:/wrong.pdf'
    if(fault==='duplicate')r.rows[2].delta='0.00'
    if(fault==='reused')r.rows[2].statement[0].at='P1:L2'
    if(fault==='old')r.expires_utc_ms=Date.now()-5
    if(fault==='other')r.run='4'.repeat(32)
    if(fault==='negative')r.rows[0].delta='-0.00'
    return r
   }
   if(cmd==='reconcile_export'){
    if(args.approval!==r.approval)throw Error('Unexpected approval')
    for(const i of [0,1,2]){emit(i,'render');emit(i,'verified')}
    if(fault==='late')await new Promise(resolve=>window.finish=resolve)
    return {folder:'reconcile-'+run,mail:fault==='mail'?'sent':'unsent',
     files:files.map((name,i)=>({name,bytes:8192,hash:fault==='hash'&&i===1?hash.slice(2):hash})),
     anchor:{v:1,run,count:fault==='count'?15:14,public_key:key,nonce:hash,final_hash:hash}}
   }
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const el=id=>p.locator('#'+id),idle=()=>p.waitForFunction(()=>!busy&&!scanning&&!readingDisplays)
 const card=p.locator('.rc').last()
 const action=name=>card.getByRole('button',{name,exact:true}).click()
 const fault=v=>p.evaluate(v=>window.fault=v,v)
 const count=name=>p.evaluate(name=>calls.filter(([cmd])=>cmd===name).length,name)
 async function open(){
  await el('prompt').fill('Reconcile a PDF statement against an Excel ledger')
  await el('prompt').press('Enter')
  await card.waitFor();await idle()
 }
 async function files(test=''){
  await fault(test);await action('Choose two files…');await idle()
 }
 async function save(test=''){
  await fault(test);await action('Review export…');await idle()
 }
 const fits=async()=>assert(await card.evaluate(node=>[node,...node.querySelectorAll('.rcActions,.rcGrid,.rcTotals,.rcReview')].every(n=>n.scrollWidth<=n.clientWidth+1)))
 try{
  await p.goto(url+'index.html');await idle()
  await open()
  assert.equal(await count('reconcile_preview'),0)
  await card.getByLabel('Currency').selectOption('EUR')
  await card.getByLabel('Decimal mark').selectOption('comma')
  await files('declined')
  assert.match(await card.innerText(),/cancelled/)
  await files('unavailable')
  assert.match(await card.innerText(),/WSL/)
  assert.doesNotMatch(await card.innerText(),/SECRET_TEST_PATH/)
  await files()
  assert.deepEqual(await p.evaluate(()=>calls.at(-1)),['reconcile_preview',{guest:{distro:'SwarmOS-L2',user:'swarm'},currency:'EUR',decimal:'comma'}])
  assert.equal(await count('reconcile_export'),0)
  assert.equal(await card.locator('.rcGrid details').count(),4)
  assert.match(await card.innerText(),/1 matched · 4 exceptions/)
  await card.locator('.rcGrid details summary').first().press('Enter')
  assert.match(await card.innerText(),/P1:L3.*0.10/)
  await card.getByRole('searchbox').fill('C')
  assert.equal(await card.locator('.rcGrid details').count(),1)
  assert.match(await card.innerText(),/Duplicate/)
  await card.locator('.rcReview summary').first().press('Enter')
  assert.equal(await card.locator('img,iframe,script').count(),0)
  await fits()
  await save()
  assert.equal(await count('reconcile_export'),1)
  assert.equal(await count('office_preview'),0)
  assert.match(await card.innerText(),/No email was sent/)
  await fits();await action('Open folder ↗')
  assert.match(await p.evaluate(()=>calls.at(-1)[1].kind),/^reconcile-[a-f0-9]{32}$/)
  await action('Use installed Office')
  await p.waitForFunction(()=>current==='pc'&&!$('officeWord').disabled)
  assert.equal(await el('officeSource').inputValue(),'reconcile')
  assert.equal(await el('officeBackground').getAttribute('aria-pressed'),'true')
  assert.equal(await count('office_preview'),0)
  await el('officeExcel').check();await el('officeWord').check()
  await fault('office');await el('previewOffice').click();await idle()
  assert(await el('officeConfirm').isHidden())
  await fault('');await el('previewOffice').click();await idle()
  assert(await el('officeConfirm').isVisible())
  assert.match(await el('officePlan').textContent(),/B\t0.10\t0.11\t-0.01\tvariance/)
  const request=await p.evaluate(()=>calls.at(-1)[1].request)
  assert.deepEqual([request.run,request.slot,request.chat,request.brief,request.live],[null,null,null,'',false])
  assert.match(request.reconcile,/^[a-f0-9]{32}$/)
  await p.keyboard.press('Escape');await p.evaluate(()=>tab('chat'))
  if(width===840&&!light){
   await open()
   for(const test of ['wrong','forged','source','duplicate','reused','old','other','negative']){
    await files(test);assert.match(await card.innerText(),/Could not confirm/,test)
   }
   for(const test of ['count','mail','hash']){
    await files();await save(test)
    assert.match(await card.innerText(),/unconfirmed/,test)
   }
   for(const test of ['delay','late']){
    if(test==='late')await files()
    await fault(test)
    await action(test==='delay'?'Choose two files…':'Review export…')
    await p.waitForFunction(()=>!!window.finish)
    await p.keyboard.press('Escape');await p.evaluate(()=>{finish();window.finish=null});await idle()
    assert.match(await card.innerText(),/stopped/)
    assert(await card.locator('.rcActions').first().isHidden())
   }
   await files('paging')
   await p.evaluate(()=>syncChat())
   assert(await card.getByRole('button',{name:'Previous'}).isDisabled())
   await action('Next');assert.match(await card.innerText(),/9–16 of 104/)
   await save()
   assert.match(await card.innerText(),/more than 100 references/)
   assert(await p.locator('.rc').first().getByRole('button',{name:'Use installed Office'}).isDisabled())
   assert.equal(await el('officeSource').locator('option[value=reconcile]').count(),0)
  }
  p.once('dialog',d=>d.accept());await el('newchat').click();await idle()
  assert.equal(await p.locator('.rc').count(),0)
  assert.equal(await el('officeSource').locator('option[value=reconcile]').count(),0)
  assert.deepEqual(await p.evaluate(()=>calls.filter(([k])=>!['reconcile_preview','reconcile_export','reveal','office_preview','halt','new_thread'].includes(k))),[])
  assert.deepEqual(errors,[])
  console.log('PASS local reconciliation, exception review, exact amounts, approval, unsent export and optional Office',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||(process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
