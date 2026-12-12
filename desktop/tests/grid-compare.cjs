// SPDX-License-Identifier: MIT
// Real desktop code, synthetic windows and signed report shapes. No system
// input, user profiles, native windows, external requests or model.
'use strict'
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict')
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
  const d={id:'Display 2',x:-1280,y:-168,width:1280,height:800,dpi:96,primary:false}
  const windows=['Table viewer','Catalog','Other'].map((app,i)=>({id:String(i+1).repeat(32),app,title:['Stock','IDs','Other'][i]}))
  const anchor=(count,run)=>({v:1,run,count,nonce:'a'.repeat(64),final_hash:'b'.repeat(64),public_key:light?'c'.repeat(64):'04'+'c'.repeat(128)})
  const run='3'.repeat(32),approval='9'.repeat(64)
  let plan
  window.calls=[];window.issue=''
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory'||cmd==='online_saved')return []
   if(cmd==='compute_info')return {mode:'auto',can_gpu:false,vulkan:false,threads:4,ram_mib:8192,free_mib:4096,adapters:[],recommend_4b:false}
   if(cmd==='displays')return [d]
   if(cmd==='office_status')return {word:'missing',excel:'missing'}
   if(cmd==='notepad_status')return {notepad:'missing'}
   calls.push([cmd,structuredClone(args)])
   if(cmd==='halt')return
   if(cmd==='access_list')return {windows,anchor:anchor(2,'1'.repeat(32))}
   if(cmd==='grid_preview'){
    const {left,right,rows,overlay}=args
    plan={run,approval,rows,overlay,anchor:anchor(2,'2'.repeat(32)),expires_utc_ms:Date.now()+50000,
     regions:[{...left,box:[-1280,-168,400,260]},{...right,box:[-600,124,300,430]}]}
    switch(issue){
     case 'expired':plan.expires_utc_ms-=60000;break
     case 'title':plan.regions[0].label='Injected';break
     case 'order':plan.regions.reverse();break
     case 'bounds':plan.regions[0].box[0]--;break
     case 'overlap':plan.regions[1].box=plan.regions[0].box;break
     case 'consent':throw Error('PRIVATE')
     case 'pin':plan.anchor.count=4;break
     case 'flag':plan.overlay=!overlay;break
    }
    return structuredClone(plan)
   }
   if(cmd==='grid_compare'){
    if(args.approval!==approval||Object.keys(args).length!==1)throw Error('Bad approval')
    if(issue==='pause')await new Promise(resolve=>window.resumeGrid=resolve)
    const r={anchor:anchor(4,run),rows:plan.rows,equal:false,differences:[1,3],delta_minor:'-9',overlap_us:12000,
     lanes:[{slot:0,start_us:0,end_us:26000,marked:plan.overlay?[{offset:1,x:-1210,y:-92,elapsed_ms:39}]:[]},
      {slot:1,start_us:14000,end_us:38000,marked:plan.overlay?[{offset:3,x:-455,y:251,elapsed_ms:302}]:[]}]}
    switch(issue){
     case 'net':r.delta_minor='0';break
     case 'equal':r.equal=true;r.differences=[];r.delta_minor='0';break
     case 'wrong-diff':r.differences=[3,1];break
     case 'bad-net':r.delta_minor='3.50';break
     case 'sum':r.delta_minor='999999999999';break
     case 'one-zero':r.differences=[1];r.delta_minor='0';break
     case 'two-sum':r.delta_minor='400000000000';break
     case 'bad-slot':r.lanes[0].slot=1;break
     case 'wrong-marker':r.lanes[1].marked[0].x=-601;break
     case 'early':r.lanes[1].marked[0].elapsed_ms=1;break
     case 'extra':r.lanes[1].marked.push({offset:1,x:-455,y:251,elapsed_ms:399});break
     case 'unexpected':r.lanes[1].marked=[{offset:1,x:-455,y:251,elapsed_ms:399}];break
     case 'signer':r.anchor.public_key='d'.repeat(64);break
     case 'unbound':r.anchor.run='8'.repeat(32);break
     case 'bad-overlap':r.overlap_us++;break
     case 'wrong-equality':r.equal=true;break
     case 'decline':throw Error('PRIVATE')
    }
    return r
   }
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const id=x=>p.locator('#'+x),idle=()=>p.waitForFunction(()=>!busy&&!scanning&&!readingDisplays)
 const pick=mode=>p.evaluate(m=>window.issue=m,mode)
 const selection=id('readerChoices').locator('input'),section=id('gridCompare'),dialog=id('gridDialog'),result=id('gridOutput')
 const prepare=async(overlay=true)=>{
  await id('findWindows').click();await idle()
  const picker=id('parallelPicker')
  if(!await picker.evaluate(e=>e.open))await picker.locator('summary').first().click()
  await section.locator('summary').first().click()
  assert(!await id('gridReview').isVisible())
  await selection.nth(0).check();await selection.nth(1).check()
  for(const [k,v] of [['Left Grid label','Stock Table'],['Right Grid label','Price Grid'],['Left First row','2'],['Right First row','10'],['Right Column','2'],['Number of Pairs','3']])await section.getByLabel(k,{exact:true}).fill(v)
  if(overlay)await section.locator('input[type=checkbox]').check()
 }
 const review=async()=>{await id('gridReview').click();await idle()}
 const compare=async()=>{await id('gridContinue').click();await idle()}
 const total=cmd=>p.evaluate(c=>calls.filter(x=>x[0]===c).length,cmd)
 const shot=async name=>{
  if(!process.env.GRID_SHOTS||[320].includes(width)||light!==(width===390))return
  const dir=path.resolve(ui,'../../work/grid-ux');fs.mkdirSync(dir,{recursive:true})
  await p.screenshot({path:path.join(dir,width+'-'+name+'.png')})
 }
 try{
  await p.goto(url+'index.html');await idle()
  await p.evaluate(()=>openAccess({compare:true}));await idle()
  await prepare()
  await section.getByLabel('Left Grid label').fill('invalid/data')
  await review()
  assert.equal(await total('grid_preview'),0)
  assert.match(await id('gridHint').textContent(),/label/)
  await section.getByLabel('Left Grid label').fill('Stock Table')
  for(const issue of ['expired','title','order','bounds','overlap','consent','pin','flag']){
   await pick(issue);await review()
   assert(!await dialog.isVisible());assert.match(await id('gridHint').textContent(),/Could not/)
   assert.doesNotMatch(await p.locator('body').innerText(),/PRIVATE/)
  }
  await pick('');await review()
  assert(await dialog.isVisible())
  assert.equal(await total('grid_compare'),0)
  const shape=await p.evaluate(()=>calls.at(-1))
  assert.deepEqual(shape,['grid_preview',{left:{window:'1'.repeat(32),label:'Stock Table',row:2,column:1},right:{window:'2'.repeat(32),label:'Price Grid',row:10,column:2},rows:3,overlay:true}])
  assert.match(await dialog.innerText(),/Left · Table viewer/)
  assert.match(await dialog.innerText(),/Right · Catalog/)
  assert.equal(await dialog.locator('.gridRect').count(),2)
  assert(await dialog.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  await shot('review')
  await p.keyboard.press('Escape')
  await p.waitForFunction(()=>!document.querySelector('#gridDialog').open)
  assert.equal(await total('grid_compare'),0)
  await review();await compare()
  assert.equal(await total('grid_compare'),1)
  assert(await result.isVisible())
  assert.match(await result.textContent(),/2 of 3 pairs differ.*−0.09.*12 ms/)
  assert.match(await result.innerText(),/Pair 3 · Left row 4 · Right row 12/)
  assert.equal(await result.locator('.gridStage i').count(),2)
  await result.locator('summary').focus();await p.keyboard.press('Enter')
  assert.match(await result.innerText(),/Reader 1 · Pair 1 · \(-1210, -92\) px · \+39 ms/)
  assert.match(await result.innerText(),/Reader 2 · Pair 3 · \(-455, 251\) px · \+302 ms/)
  await p.keyboard.press('Enter');await result.evaluate(e=>e.scrollIntoView({block:'start'}))
  assert(await result.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  await shot('result')
  assert(!await id('parallelPicker').isVisible())
  if(width===840){
   for(const issue of ['wrong-diff','bad-net','sum','one-zero','two-sum','wrong-equality','bad-slot','wrong-marker','early','extra','unexpected','signer','unbound','bad-overlap','decline','net','equal','pause']){
    await pick(issue);await prepare(!['unexpected','equal'].includes(issue));await review()
    if(issue==='pause'){
     await id('gridContinue').click()
     await p.waitForFunction(()=>window.resumeGrid)
     await id('stop').click();await p.evaluate(()=>resumeGrid());await idle()
    }else await compare()
    const returned=['net','equal'].includes(issue)
    assert.equal(await result.isVisible(),returned,issue)
    if(issue==='net')assert.match(await result.textContent(),/2 of 3 pairs differ.*0.00/)
    if(issue==='equal')assert.equal(await result.locator('.gridStage i').count(),0)
    assert.doesNotMatch(await p.locator('body').innerText(),/PRIVATE/)
   }
  }
  assert(await p.evaluate(()=>calls.every(([k])=>['access_list','grid_preview','grid_compare','halt'].includes(k))))
  assert.deepEqual(errors,[])
  console.log('PASS two-column review, visible bounds, explicit consent, paired differences',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
