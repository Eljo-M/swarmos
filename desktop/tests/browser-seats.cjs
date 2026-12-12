// SPDX-License-Identifier: MIT
// Run: node desktop/tests/browser-seats.cjs. The two product entry points
// and review dialog run unchanged. An offline bridge supplies synthetic
// local images and receipts. No host app, WSL, network or inference calls.
'use strict'
const path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='https://swarm.test/'

function bridge(light){
 localStorage.theme=light?'light':'dark'
 const fixture=window.fixture={calls:[],problems:[],listeners:0,previous:[],ready:true}
 const hex=i=>i.toString(16).padStart(32,'0'),hash='d'.repeat(64),key='a'.repeat(64)
 const pin=(i,count)=>({v:1,run:hex(i),count,nonce:hex(i).repeat(2),final_hash:hash,public_key:light?'04'+key+key:key})
 const files=['Organizer.3mf','Handoff.eml','code/app.js','code/index.html']
 const outputs=['Checklist.txt','Guide.html']
 const jobs=[{role:'Editor',task:'Check the page',tool:'checklist',after:null},
             {role:'Designer',task:'Build an offline page',tool:'page',after:null}]
 let listener,serial=100,frames
 const image=async(w,h,index)=>{
  const canvas=document.createElement('canvas')
  canvas.width=w;canvas.height=h
  const ctx=canvas.getContext('2d')
  ctx.fillStyle=['#36a','tan','#375'][index]
  ctx.fillRect(0,0,w,h)
  const png=canvas.toDataURL('image/png').split(',')[1]
  const bytes=Uint8Array.from(atob(png),v=>v.charCodeAt(0))
  const sha=await crypto.subtle.digest('SHA-256',bytes)
  return {png,hash:[...new Uint8Array(sha)].map(v=>v.toString(16).padStart(2,'0')).join('')}
 }
 const makeFrames=()=>Promise.all([[1100,720],[390,780]].map(([width,height])=>
  Promise.all([0,1,2].map(i=>image(width,height,i)))))
 const fail=cmd=>{fixture.problems.push(cmd);throw Error('Unexpected synthetic command')}
 const emit=(slot,j,extra={})=>{
  const {run,seats}=fixture.report,s=seats[slot]
  const event={run,slot,stage:['loaded','interaction','checked'][j],viewport:[s.width,s.height],
    png:frames[slot][j].png,elapsed_ms:s.elapsed_ms-[220,85,0][j],x:j===1?32+slot*155:null,y:j===1?120+slot*162:null}
  listener({payload:{...event,...extra}})
 }
 window.emit=emit
 window.__TAURI__={event:{listen:async(name,cb)=>{
  if(name!=='browser-step')return ()=>{}
  if(listener)fail('double listener')
  listener=cb;fixture.listeners++;fixture.previous.push(cb)
  return ()=>{listener=null;fixture.listeners--}
 }},core:{invoke:async(cmd,args)=>{
  if(cmd==='inventory')return [{provider:'Bundled',id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',parts:1,bytes:490000000}]
  if(['displays','online_saved'].includes(cmd))return []
  if(cmd==='office_status')return {word:'missing',excel:'missing'}
  if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
  fixture.calls.push([cmd,structuredClone(args)])
  if(cmd==='work_plan')return {jobs,anchor:pin(8,1),note:'Check the proposed assignments.'}
  if(cmd==='work_preview')return {jobs:args.jobs,files:outputs,folder:'work-fixture',plan_hash:hash,model_label:'Fixture'}
  if(cmd==='work_run'&&args.approval===hash)return {anchor:pin(2,10),complete:true,folder:'work-fixture',plan_hash:hash,issues:[],message:'Complete',
    results:jobs.map(({tool,role},slot)=>({file:outputs[slot],slot,role,tool,text:'Offline check',hash}))}
  if(cmd==='studio_preview')return {folder:'studio-fixture',files,plan_hash:hash,
   vertices:[[0,0,0],[12,0,0],[0,12,0],[0,0,8]],triangles:[[0,1,2],[1,3,2],[0,2,3],[0,3,1]],
   draft:{subject:'Synthetic',body:'No send'},code:{path:files[2],text:'/* fixture */'}}
  if(cmd==='studio_run'&&args.approval===hash)return {anchor:pin(3,9),folder:'studio-fixture',files,message:'Complete'}
  if(cmd==='browser_status'){
   const value={browser:'Chrome fixture',available:fixture.ready}
   if(fixture.waitForStatus)return new Promise(resolve=>{fixture.resume=()=>{fixture.resume=null;resolve(value)}})
   return value
  }
  if(cmd==='browser_test'){
   if(!listener||fixture.complete)fail('missing listener or overlapping attempt')
   frames??=await makeFrames()
   const anchor=pin(++serial,8)
   fixture.report={run:anchor.run,anchor,source_run:args.run,source_hash:hash,overlap_ms:147,folder:'ignored',
    seats:[[1100,720],[390,780]].map(([width,height],slot)=>({
     slot,width,height,title:'Fixture',document_hash:hash,...frames[slot][2],elapsed_ms:470-slot*40,
     checks:['Heading visible','Fits <img src=x>','Independent count'],issues:[]}))}
   return new Promise((resolve,reject)=>{
    fixture.complete=(refuse=false)=>{
     fixture.complete=null
     if(refuse)reject(Error('Private failure details'))
     else resolve(structuredClone(fixture.report))
    }
   })
  }
  if(cmd==='halt'||cmd==='reveal')return
  return fail(cmd)
 }}}
}
async function exercise(browser,width,height,light){
 const p=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 p.setDefaultTimeout(4300)
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
  const url=r.request().url(),file=url.slice(base.length)
  if(!url.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await p.addInitScript(bridge,light)
 const el=s=>p.locator(s),sheet=el('#browserReview'),state=el('.bsSummary')
 const button=name=>sheet.getByRole('button',{name,exact:true})
 const idle=()=>p.waitForFunction(()=>!busy)
 const count=name=>p.evaluate(name=>fixture.calls.filter(([cmd])=>cmd===name).length,name)
 const close=async()=>{
  await button('Close browser checks').click()
  await sheet.waitFor({state:'detached'})
 }
 const fit=()=>p.evaluate(()=>{
  const list=['#browserReview','.bsHeader','.bsBody','.bsActions','.bsPair','.bsHistory','.bsDevice','.bsTitle']
  return list.every(s=>[...document.querySelectorAll(s)].every(n=>n.scrollWidth<=n.clientWidth+1))&&
   [...document.querySelectorAll('.bsHeader button,.bsActions button')].every(b=>{
    if(b.hidden)return true
    const r=b.getBoundingClientRect()
    return r.top>=0&&r.bottom<=innerHeight&&b.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))
   })
 })
 const ready=async(studio=false)=>{
  const previous=await count('browser_test')
  await el(studio?'#testStudioPage':'#testWorkPage').click()
  await sheet.waitFor()
  await idle()
  assert(await fit(),'review overflow')
  assert.equal(await count('browser_test'),previous)
  assert.equal(await el('#bsHeading').textContent(),studio?'Batch planner':'Guide.html')
  assert.match(await el('.bsNote').first().textContent(),studio?/different dimensions/:/Scripts are not run/)
  assert(await button('Review test…').evaluate(n=>document.activeElement===n))
 }
 const start=async(studio=false)=>{
  await ready(studio)
  await p.keyboard.press('Enter')
  await p.waitForFunction(()=>fixture.complete&&busy==='Testing page')
  assert.deepEqual(await p.evaluate(()=>fixture.calls.at(-1)),['browser_test',{run:String(studio?3:2).padStart(32,'0'),slot:studio?null:1}])
  assert.equal(await p.evaluate(()=>fixture.listeners),1)
  assert(await button('Stop').isEnabled()&&await fit())
 }
 const end=async(decline=false)=>{
  await p.evaluate(no=>fixture.complete(no),decline)
  await idle()
  assert.equal(await p.evaluate(()=>fixture.listeners),0)
  assert(await fit(),'report overflow')
 }
 const failed=async()=>{
  assert.equal(await el('.bsPassed,.bsNeedsReview,.bsPlane img[src],.bsChecks li,.bsTarget:visible,.bsHistory button:enabled,.bsZoom:visible').count(),0)
  assert.equal(await button('Receipt').count(),0)
  assert.equal(await button('Open captures ↗').count(),0)
  assert.equal(await button('Close browser checks').evaluate(n=>document.activeElement===n),true)
  assert.doesNotMatch(await sheet.textContent(),/Private failure details/)
  await close()
 }
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning&&selected)
  await el('#prompt').fill('Prepare an offline guide')
  await el('#planWork').click()
  await idle()
  await el('#workPreview').click()
  await el('#workRun').click()
  await idle()
  assert(!await el('#testWorkPage').isVisible(),'a checklist must not start Chrome')
  await el('#workProgress button').nth(1).click()
  await start()
  await p.evaluate(()=>{
   emit(0,0);emit(1,0);emit(1,1);emit(0,1)
   emit(0,2,{run:'f'.repeat(32)})
  })
  assert.equal(await el('.bsTarget:visible').count(),2)
  assert.equal(await el('.bsZoom:visible').count(),0)
  assert.equal(await el('.bsHistory button:enabled').count(),0)
  await p.evaluate(()=>{emit(1,2);emit(0,2)})
  await end()
  assert.match(await state.textContent(),/Both layouts passed/)
  assert.equal(await el('.bsChecks img').count(),0)
  assert.equal(await el('.bsChecks li').count(),6)
  assert.equal(await el('.bsHistory button:enabled').count(),6)
  assert.equal(await el('.bsTarget:visible').count(),0)
  assert.match(await el('.bsDetails').textContent(),light?/ES256-TPM-PCP/:/Ed25519-SW/)
  for(const [i,name] of ['Desktop','Narrow'].entries()){
   await button(name+' · Click').press('Enter')
   const card=el('.bsDevice').nth(i)
   assert(await card.locator('.bsTarget').isVisible())
   assert(await card.evaluate((n,i)=>{
    const plane=n.querySelector('img').getBoundingClientRect(),target=n.querySelector('.bsTarget').getBoundingClientRect()
    return Math.abs(target.x+target.width/2-plane.x-(32+155*i)*plane.width/[1100,390][i])<1&&
     Math.abs(target.y+target.height/2-plane.y-(120+162*i)*plane.height/[720,780][i])<1
   },i))
   assert.equal(await card.locator('[aria-pressed=true]').textContent(),'Click')
   assert.match(await card.locator('img').getAttribute('alt'),/Click at/)
   const opener=button('Enlarge '+name+' capture'),viewer=el('#browserCapture')
   const oldCalls=await p.evaluate(()=>fixture.calls.length)
   if(i===0)await opener.press('Enter')
   else await card.locator('img').click({position:{x:10,y:10}})
   await viewer.waitFor()
   assert(await viewer.locator('img').evaluate((img,i)=>img.width===[1100,390][i]&&img.height===[720,780][i],i))
   assert.equal(await viewer.locator('img').getAttribute('src'),await card.locator('img').getAttribute('src'))
   assert(await viewer.evaluate(n=>{
    const view=n.querySelector('.bsViewport').getBoundingClientRect()
    const t=n.querySelector('.bsTarget').getBoundingClientRect()
    return n.scrollWidth===n.clientWidth&&n.scrollHeight===n.clientHeight&&t.x>=view.x&&t.y>=view.y&&t.right<=view.right&&t.bottom<=view.bottom
   }))
   await viewer.getByRole('button',{name:'Fit',exact:true}).press('Enter')
   assert(await viewer.locator('.bsViewport').evaluate(n=>n.scrollWidth<=n.clientWidth+1&&n.scrollHeight<=n.clientHeight+1))
   await viewer.getByRole('button',{name:'Loaded',exact:true}).press('Enter')
   assert(!await viewer.locator('.bsTarget').isVisible())
   await viewer.getByRole('button',{name:'Actual size',exact:true}).click()
   await viewer.locator('.bsViewport').focus()
   if(i===0)await p.keyboard.press('Escape')
   else await viewer.getByRole('button',{name:'Back',exact:true}).click()
   await viewer.waitFor({state:'detached'})
   assert(await opener.evaluate(n=>document.activeElement===n))
   assert.equal(await p.evaluate(()=>fixture.calls.length),oldCalls)
   assert.equal(await card.locator('[aria-pressed=true]').textContent(),'Click')
   await button(name+' · Loaded').click()
   assert(!await card.locator('.bsTarget').isVisible())
   await button(name+' · Readback').click()
  }
  await el('.bsDetails summary').press('Enter')
  assert(await fit())
  await button('Open captures ↗').click()
  await sheet.waitFor({state:'detached'})
  assert.deepEqual(await p.evaluate(()=>fixture.calls.at(-1)),['reveal',{kind:'browser-'+await p.evaluate(()=>fixture.report.run)}])
  await start()
  await p.evaluate(()=>{
   fixture.previous[0]({payload:{run:fixture.report.run,slot:1,stage:'interaction',png:'invalid'}})
   emit(0,0);emit(0,2)
   fixture.report.seats[1].issues.push('One overflow')
   fixture.report.overlap_ms=0
  })
  await end()
  assert.match(await state.textContent(),/Review 1 layout issue/)
  assert.match(await el('.bsActions').textContent(),/No measured overlap/)
  assert.equal(await el('.bsHistory button:enabled').count(),3)
  await button('Enlarge Narrow capture').click()
  assert.equal(await el('#browserCapture .bsHistory button:enabled').count(),1)
  await p.keyboard.press('Escape')
  await el('#browserCapture').waitFor({state:'detached'})
  assert(!await button('Desktop · Click').isEnabled())
  assert(!await button('Narrow · Loaded').isEnabled())
  await p.keyboard.press('Escape')
  await sheet.waitFor({state:'detached'})
  assert(await el('#testWorkPage').evaluate(n=>n===document.activeElement))
  await start()
  const before=await count('halt')
  await p.evaluate(()=>emit(0,0))
  if(light)await button('Stop').click()
  else await p.keyboard.press('Escape')
  await p.waitForFunction(()=>document.querySelector('.bsActions .stop').disabled)
  await p.keyboard.press('Escape')
  await p.evaluate(()=>emit(0,2))
  await end()
  assert.equal(await count('halt'),before+1,'one halt per cancellation')
  assert.match(await state.textContent(),/stopped/)
  await failed()
  if(width===840||width===1440){
   await p.evaluate(()=>fixture.waitForStatus=true)
   await el('#testWorkPage').click()
   await p.waitForFunction(()=>fixture.resume)
   await button('Stop').click()
   await p.evaluate(()=>{fixture.resume();fixture.waitForStatus=false})
   await idle()
   assert.match(await state.textContent(),/No page was opened/)
   assert(!await button('Review test…').isEnabled())
   await close()
   await p.evaluate(()=>fixture.ready=false)
   await el('#testWorkPage').click()
   await idle()
   assert.match(await state.textContent(),/unavailable/)
   assert(!await el('.bsPair').isVisible())
   await close()
   await p.evaluate(()=>fixture.ready=true)
   await start();await end(true);await failed()
  }
  if(width===1440){
   const number=await el('#chatProof details').count()
   for(const issue of ['old-run','stale','nonce','source','different-key','bad-key','hash','wrong-file','image','swapped',
      'title','truncated','clock','coordinate','duplicated','changed','late','count','layout','signer']){
    await start()
    await p.evaluate(which=>{
     const r=fixture.report,a=r.anchor,s=r.seats[0]
     switch(which){
      case 'old-run':r.run=a.run=r.source_run;break
      case 'stale':r.source_run='e'.repeat(32);break
      case 'nonce':a.nonce=r.source_run.repeat(2);break
      case 'source':s.document_hash='1'.repeat(64);break
      case 'different-key':a.public_key=a.public_key.replace(/a/g,'b');break
      case 'bad-key':a.public_key='ff'+a.public_key;break
      case 'hash':s.hash='0'.repeat(64);break
      case 'wrong-file':r.source_hash='e'.repeat(64);r.seats.forEach(v=>v.document_hash=r.source_hash);break
      case 'image':s.png=r.seats[1].png;break
      case 'swapped':r.seats.reverse();break
      case 'title':s.title='Another page';break
      case 'truncated':s.png=s.png.slice(0,-4);break
      case 'clock':emit(0,0);emit(0,1,{elapsed_ms:1});break
      case 'coordinate':emit(1,1,{x:390});break
      case 'duplicated':emit(1,0);emit(1,0);break
      case 'changed':emit(1,2,{elapsed_ms:1});break
      case 'late':emit(0,0,{run:'a'.repeat(32)});break
      case 'count':a.count=7;break
      case 'layout':emit(0,0,{viewport:[390,780]});break
      case 'signer':a.final_hash=a.final_hash.slice(1);break
     }
    },issue)
    await end()
    assert.match(await state.textContent(),/could not be confirmed/,issue)
    await failed()
   }
   assert.equal(await el('#chatProof details').count(),number)
  }
  await el('#workEdit').click()
  await el('#workExamples summary').click()
  await el('#openStudio').click()
  await idle()
  assert(!await el('#testStudioPage').isVisible())
  await el('#studioRun').click()
  await idle()
  await start(true)
  await end()
  assert.equal(await el('.bsHistory button:enabled').count(),2)
  assert.equal(await el('.bsTarget:visible').count(),0)
  await button('Receipt').click()
  await sheet.waitFor({state:'detached'})
  assert.equal(await p.evaluate(()=>current),'log')
  assert.match(await el('#chatProof details[open]').first().textContent(),/Browser checks · Batch planner/)
  assert.deepEqual(await p.evaluate(()=>fixture.problems),[])
  assert.deepEqual(errors,[])
  console.log('PASS offline browser checks',width,height,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[390,760],[840,580],[1330,850],[1440,900]])for(const light of [false,true])await exercise(browser,w,h,light)}
 finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
