// SPDX-License-Identifier: MIT
// Offline UI study with synthetic event input. No network, model, real WSL
// processes, personal windows, credentials or operating system input.
// Add --memory for a Chromium retention check on the disposable test page.
'use strict'
const path=require('node:path')
const assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function check(browser,width,light){
 const p=await browser.newPage({viewport:{width,height:width===840?580:850},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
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
  window.calls=[];window.handlers={}
  const model={id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}
  const anchor={run:'fixture',count:9}
  window.__TAURI__={event:{listen:async(k,cb)=>{handlers[k]=cb;return ()=>delete handlers[k]}},core:{invoke:async(cmd,args)=>{
   if(cmd==='inventory')return [model]
   if(cmd==='office_status')return {excel:'missing',word:'missing'}
   if(cmd==='displays')return []
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
   calls.push(cmd)
   if(cmd==='gallery_run')return new Promise(resolve=>{window.galleryResolve=resolve})
   if(cmd==='work_plan')return {jobs:['report','mail'].map((tool,i)=>({tool,role:'Editor',task:'Task '+i,after:i?0:null})),note:'Fixture',anchor}
   if(cmd==='work_preview'){
    window.planFixture={jobs:args.jobs,folder:'fixture',files:['Task1.md','Task2.eml'],plan_hash:'a'.repeat(64),model_label:'fixture',note:'Check first'}
    return planFixture
   }
   if(cmd==='work_run')return new Promise(resolve=>{window.workResolve=resolve})
   if(cmd==='halt'||cmd==='new_thread')return
   throw Error('Unexpected IPC '+cmd)
  }}}
 },light)
 try{
  await p.goto(base+'index.html')
  await p.waitForFunction(()=>!scanning&&selected)
  const el=s=>p.locator(s),click=s=>el(s).click(),text=s=>el(s).textContent()
  const wait=condition=>p.waitForFunction(condition)
  const visible=()=>wait(()=>!$('activityToggle').hidden)
  const noOverflow=()=>p.evaluate(()=>['body','footer','#activityView','#activityInspector','#activityList'].every(sel=>{
   const node=document.querySelector(sel)
   return sel==='#activityList'&&innerWidth<=660||node.scrollWidth<=node.clientWidth+1
  }))
  const retired=()=>p.evaluate(()=>['activityToggle','activityView','activityResult','activityZoom','activityDisplay','activityDismiss'].every(id=>$(id).hidden)&&
   ['activityList','activityLog','activityDisplay','activityPips'].every(id=>!$(id).childElementCount)&&
   ['activityBrief','activitySelected','activityDetail','activityScope','activityMessage'].every(id=>!$(id).textContent)&&
   !$('activityToggle').title&&$('activityToggle').getAttribute('aria-expanded')==='false'&&
   $('activityZoom').getAttribute('aria-pressed')==='false'&&!$('activityView').classList.contains('clean'))
  const contrast=async()=>assert.deepEqual(await p.evaluate(()=>{
   // Measure computed sRGB colors including the selected row's color-mix.
   const canvas=make('canvas');canvas.width=canvas.height=1
   const g=canvas.getContext('2d',{willReadFrequently:true})
   const luminance=paints=>{
    g.clearRect(0,0,1,1)
    for(const color of paints){g.fillStyle=color;g.fillRect(0,0,1,1)}
    const [r,gc,b]=[...g.getImageData(0,0,1,1).data].map(n=>n/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4)
    return .2126*r+.7152*gc+.0722*b
   }
   const issues=[]
   for(const el of document.querySelectorAll('#activityView *,#activityToggle *,#activityToggle')){
    if(!el.getClientRects().length)continue
    const mark=el.tagName==='I'
    if(!mark&&![...el.childNodes].some(n=>n.nodeType===3&&n.nodeValue.trim()))continue
    const style=getComputedStyle(el),paints=[]
    for(let n=mark?el.parentElement:el;n;n=n.parentElement)paints.unshift(getComputedStyle(n).backgroundColor)
    const fg=mark?(el.dataset.stage==='waiting'?style.borderTopColor:style.backgroundColor):style.color
    const a=luminance(paints),b=luminance([...paints,fg]),ratio=(Math.max(a,b)+.05)/(Math.min(a,b)+.05)
    if(ratio<(mark?3:4.5))issues.push([el.id||el.dataset.stage||el.tagName,fg,ratio])
   }
   return issues
  }),[])
  assert(await el('#activityToggle').isHidden())
  await p.evaluate(()=>{
   const canvas=make('canvas')
   canvas.width=648;canvas.height=360
   const g=canvas.getContext('2d');g.fillStyle='rgb(98,55,102)';g.fillRect(0,0,648,360)
   window.png=canvas.toDataURL().split(',')[1]
   window.photo={slot:1,title:'<script>Never markup</script>',preview:canvas.toDataURL('image/jpeg'),width:648,height:360,file:'2.jpg',hash:'a'.repeat(64),source:'https://fixture.invalid/'}
   window.g=(slot,stage,extra={})=>handlers['gallery-step']({payload:{slot,agent:slot,run:'fixture',stage,...extra}})
   window.runPictures=()=>{
    const node=line('','turn'),panel={node,work:line(''),status:line('')}
    tab('chat')
    $('welcome').hidden=$('starters').hidden=true
    $('messages').append(node);node.append(panel.work,panel.status)
    action('Finding pictures',()=>runGallery({count:7,workers:7,query:'flowers'},panel))
   }
   runPictures()
  })
  await wait(()=>window.galleryResolve)
  assert(await el('#activityToggle').isHidden())
  await p.evaluate(()=>{for(let i=0;i<7;i++)g(i,'search')
   g(1,'fetch');g(1,'ready',{photo});g(0,'failed',{run:'stale'})})
  await visible()
  await click('#activityToggle')
  assert(await noOverflow())
  assert(await p.evaluate(()=>$('cancel').getBoundingClientRect().top>=$('activityView').getBoundingClientRect().bottom))
  assert(await p.evaluate(()=>$('activityView').getBoundingClientRect().top>=0&&
   $('activityClose').getBoundingClientRect().top>=0&&$('activityClose').getBoundingClientRect().bottom<innerHeight))
  assert.equal(await el('#activityList button').count(),7)
  assert.equal(await el('#activityDisplay img').count(),0)
  await contrast()
  assert.equal(await el('#activityList button[tabindex="0"]').count(),1)
  await p.keyboard.press('ArrowDown')
  assert.match(await text('#activitySelected'),/Agent 2/)
  assert(await p.evaluate(()=>document.activeElement===$('activityList').children[1]&&
   document.activeElement.matches(':focus-visible')&&getComputedStyle(document.activeElement).outlineStyle!=='none'))
  assert.equal(await el('#activityDisplay img').count(),1)
  assert.equal(await el('#activityView script').count(),0)
  assert.match(await text('#activityScope'),/Waiting/)
  await p.keyboard.press('Tab')
  assert(await p.evaluate(()=>document.activeElement===$('activityZoom')))
  await p.keyboard.press('Shift+Tab')
  assert(await p.evaluate(()=>document.activeElement===$('activityList').children[1]))
  await click('#activityZoom')
  assert.equal(await el('#activityDisplay img').evaluate(e=>e.width),648)
  await click('#activityClean')
  assert(await el('#activityZoom').isHidden())
  await click('#activityClean')
  await p.evaluate(()=>galleryResolve({count:7,query:'flowers',photos:[photo],anchor:{run:'fixture',count:2},complete:false,message:'Partial result'}))
  await wait(()=>!busy&&$('activityBrief').textContent.includes('1 of 7 saved'))
  assert.match(await text('#activityMessage'),/review/)
  await contrast()
  await el('#activityList button').nth(1).focus()
  await p.keyboard.press('Home')
  assert(await el('#activityResult').isHidden())
  assert.equal(await el('#activityDisplay img').count(),0)
  assert.equal(await text('#activityDetail'),'No confirmed image')
  await p.keyboard.press('ArrowRight')
  assert(await el('#activityResult').isVisible())
  await p.keyboard.press('Escape')
  assert(await el('#activityView').isHidden())
  assert(await p.evaluate(()=>document.activeElement===$('activityToggle')&&!calls.includes('halt')))
  assert.equal(await el('#activityDisplay img').count(),0)
  assert.equal(await text('#activityDetail'),'')
  await p.evaluate(()=>{tab('chat');$('prompt').value='Draft the notes';syncChat()})
  await click('#planWork');await wait(()=>!busy)
  await click('#workPreview');await click('#workRun');await wait(()=>window.workResolve)
  await p.evaluate(()=>handlers['work-step']({payload:{plan_hash:planFixture.plan_hash,slot:0,stage:'working',message:'do not leak'}}))
  await visible();await click('#activityToggle')
  assert(await noOverflow())
  assert.match(await text('#activitySelected'),/1 · Editor/)
  await p.keyboard.press('End')
  assert.match(await text('#activityDetail'),/task 1/)
  assert.doesNotMatch(await text('#activityView'),/do not leak/)
  await p.evaluate(()=>workResolve({anchor:{v:1,run:'a'.repeat(32),nonce:'1'.repeat(64),public_key:'a'.repeat(64),final_hash:'2'.repeat(64),count:8},folder:'fixture',plan_hash:planFixture.plan_hash,complete:true,
   results:planFixture.jobs.map((j,slot)=>({...j,slot,file:planFixture.files[slot],hash:'b'.repeat(64),text:'private draft'})),message:'Saved'}))
  await wait(()=>!busy&&$('activityBrief').textContent.includes('2 of 2'))
  assert.doesNotMatch(await text('#activityView'),/private draft/)
  await click('#activityResult')
  assert.equal(await text('#artifactName'),'Task2.eml')
  assert(await p.evaluate(()=>document.activeElement===$('workProgress').children[1]))
  await p.evaluate(()=>$('reviseDraft').click())
  await wait(()=>$('revisionEditor').hidden===false)
  assert(await retired())
  await click('#cancelRevision')
  await p.evaluate(()=>{
   const example=[{job:{role:'Operator',tool:'mcp',binding:{arguments:'hidden payload'}},path:'result.json',stage:'waiting'}]
   window.sample=swarmActivity.work(example,{mcp:['Connected tool']},()=>{})
   sample.step(0,'working')
   sample.finish([{slot:0,file:'result.json',text:'hidden result'}])
  })
  await visible();await click('#activityToggle')
  assert.match(await text('#activityScope'),/cannot confirm/)
  assert.doesNotMatch(await text('#activityView'),/hidden payload|hidden result/)
  await p.evaluate(()=>{
   tab('seats')
   action('Running editors',async()=>{
    resetSeats()
    for(const role of ['writer','reviewer'])handlers['seat-frame']({payload:{role,seq:1,frame:{x:102,y:40,op:'write',png}}})
    await new Promise(resolve=>window.finishEditor=resolve)
   })
  })
  await wait(()=>$('activityPips').childElementCount===2&&!$('activityToggle').hidden)
  await click('#activityToggle')
  assert(await noOverflow())
  assert(await p.evaluate(()=>{
   const c=$('activityDisplay').querySelector('canvas')
   window.retiredBitmap=c
   window.oldSeat=cards.get('writer')
   return c.width===648&&c.height===360&&c.getContext('2d').getImageData(430,200,1,1).data[0]===98
  }))
  await p.evaluate(()=>handlers['seat-frame']({payload:{role:'writer',seq:0,frame:{x:15,y:12,op:'stale',png}}}))
  await p.waitForTimeout(40)
  assert.doesNotMatch(await text('#activityView'),/stale/)
  await p.keyboard.press('Escape')
  await wait(()=>calls.includes('halt'))
  await p.evaluate(()=>{sample.step(0,'working');finishEditor()})
  await wait(()=>!busy)
  assert(await el('#activityToggle').isHidden())
  assert(await el('#activityView').isHidden())
  assert.equal(await el('#activityDisplay canvas').count(),0)
  assert(await retired())
  assert(await p.evaluate(()=>!retiredBitmap.width&&!retiredBitmap.height&&oldSeat.canvas.width===648))
  await p.evaluate(()=>{
   swarmActivity.startSeats()
   cards.clear()
   oldSeat.last++;oldSeat.frame.op='late old capture'
   swarmActivity.frame(oldSeat)
   swarmActivity.settle()
  })
  assert(await retired())
  await p.evaluate(()=>{
   tab('work')
   window.jobsFixture=role=>{
    const lanes=[{job:{role,tool:'report',task:'hidden submission'},stage:'working',path:'Report.md'},
                 {job:{role:'Other',tool:'mcp',binding:{arguments:'hidden arguments'}},stage:'blocked',path:'Result.json'}]
    return swarmActivity.work(lanes,{report:['Report'],mcp:['Connected app']},()=>{})
   }
   window.older=jobsFixture('OldTeam')
   older.step(0,'working')
  })
  await visible()
  await el('#activityToggle').press('Enter')
  assert.match(await text('#activityView'),/OldTeam/)
  await p.evaluate(()=>{
   // Programmatic navigation may occur before the observer's next callback.
   tab('log');tab('work')
  })
  assert(await el('#activityView').isHidden())
  assert.doesNotMatch(await text('#activityView'),/OldTeam|Report.md/)
  assert(await el('#activityToggle').isVisible())
  await p.evaluate(()=>{
   window.fresh=jobsFixture('NewTeam')
   older.step(0,'working')
   older.finish([{slot:0,file:'Old.txt'}])
   fresh.step(0,'working')
   fresh.step(1,'blocked')
   fresh.finish([{slot:0,file:'New.md',text:'private result'}])
  })
  await visible();await el('#activityToggle').press('Enter')
  assert.match(await text('#activityView'),/NewTeam/)
  assert.doesNotMatch(await text('#activityView'),/OldTeam|Old.txt|hidden submission|hidden arguments|private result/)
  await p.keyboard.press('End')
  assert.match(await text('#activityDetail'),/Prerequisite/)
  assert(await el('#activityResult').isHidden())
  await p.evaluate(()=>tab('log'))
  assert(await retired())
  await p.evaluate(()=>{
   tab('chat')
   window.retry=swarmActivity.gallery()
   window.testRow=(slot,alt)=>{
    const body=make('div'),img=make('img')
    img.src=photo.preview;img.alt=alt;body.append(img)
    return {slot,worker:0,body}
   }
   window.first=testRow(0,'First preview')
   window.nextRow=testRow(1,'New preview')
   retry.step(first,'ready')
  })
  await visible();await el('#activityToggle').press('Enter')
  assert.equal(await el('#activityDisplay img').getAttribute('alt'),'First preview')
  await p.evaluate(()=>{
   window.oldImage=$('activityDisplay').firstElementChild
   retry.step(nextRow,'retry')
   retry.step(first,'ready')
  })
  await wait(()=>$('activityDetail').textContent.includes('Retrying'))
  assert(await p.evaluate(()=>!oldImage.hasAttribute('src')&&first.body.firstElementChild.hasAttribute('src')))
  assert.equal(await el('#activityDisplay img').count(),0)
  await p.evaluate(()=>{retry.step(nextRow,'ready');retry.finish([first,nextRow],[])})
  await wait(()=>$('activityBrief').textContent.includes('0 of 2 saved'))
  assert.equal(await el('#activityDisplay img').count(),0)
  assert(await el('#activityResult').isHidden())
  await p.evaluate(()=>{
   for(let k=0;k<48;k++){
    const run=swarmActivity.gallery()
    run.step(testRow(k,'rapid '+k),'ready')
    $('activityToggle').click()
    if($('activityDisplay').childElementCount!==1)throw Error('Accumulated preview')
   }
   window.priorProofs=$('chatProof').childElementCount
   $('prompt').value='unsaved'
  })
  p.once('dialog',d=>d.accept())
  await p.evaluate(()=>$('newchat').click())
  await wait(()=>!busy&&calls.includes('new_thread'))
  await p.evaluate(()=>{older.step(0,'working');fresh.finish([]);retry.step(nextRow,'ready');swarmActivity.frame(oldSeat)})
  assert(await retired())
  assert(await p.evaluate(()=>$('chatProof').childElementCount===priorProofs&&priorProofs>0))
  assert.deepEqual(await p.evaluate(()=>calls),['gallery_run','work_plan','work_preview','work_run','halt','new_thread'])
  if(width===1330&&!light&&process.argv.includes('--memory')){
   const dev=await p.context().newCDPSession(p)
   async function measure(){
    await dev.send('HeapProfiler.collectGarbage')
    const {nodes,jsEventListeners}=await dev.send('Memory.getDOMCounters')
    const {usedSize,backingStorageSize}=await dev.send('Runtime.getHeapUsage')
    return {nodes,jsEventListeners,usedSize,backingStorageSize}
   }
   async function cycles(times){
    await p.evaluate(times=>{
     for(let i=0;i<times;i++){
      const run=swarmActivity.gallery()
      run.step(testRow(i,'stress '+i),'ready')
      $('activityToggle').click()
      swarmActivity.release()
      const c=window.oldSeat
      cards.set('writer',c)
      c.last++;c.frame.op='stress'
      swarmActivity.startSeats()
      swarmActivity.frame(c)
      $('activityToggle').click()
      swarmActivity.release()
      cards.clear()
     }
    },times)
    await p.waitForTimeout(180)
    assert(await retired())
    return measure()
   }
   const warm=await cycles(10),half=await cycles(150),final=await cycles(150)
   console.log('Post-GC retention sample (bytes for heap values)',{warm,half,final})
   assert(final.nodes<warm.nodes+50)
   assert(final.jsEventListeners<=warm.jsEventListeners+2)
   await dev.detach()
  }
  assert.deepEqual(errors,[])
  console.log('PASS Gallery / Work / MCP / WSL / Stop / stale runs / contrast / keyboard',width,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
   (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const w of [390,840,1330])for(const light of [false,true])await check(b,w,light)}
 finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
