// SPDX-License-Identifier: MIT
// All dynamic content is assigned as plain text. The 3MF preview uses only
// triangles supplied by the planner. No model, mail client or slicer is opened.
'use strict'
{
 const root=$('studio')
 root.innerHTML=`<form id="studioFields">
 <label>Project title<input id="studioTitle" required maxlength="72" value="Workbench organizer" autocomplete="off"></label>
 <label>Width <span>mm</span><input id="studioWidth" type="number" min="20" max="300" step="1" required value="120"></label>
 <label>Depth <span>mm</span><input id="studioDepth" type="number" min="20" max="300" step="1" required value="80"></label>
 <label>Height <span>mm</span><input id="studioHeight" type="number" min="4" max="180" step="1" required value="32"></label>
 <label>Recipient <span>optional</span><input id="studioRecipient" type="email" autocomplete="off" maxlength="254" placeholder="Leave blank"></label>
 <button id="studioPreview" type="submit">Preview</button>
</form>
<div id="studioPanes">
 <article class="projectPane modelPane mint">
  <div class="paneHead"><span class="paneDot"></span><h2>Organizer</h2><span class="workStage"></span><button class="paneToggle" aria-label="Focus organizer"></button></div>
  <div class="paneEmpty">Preview the 3MF model for Bambu Studio.</div>
  <div class="paneWork" hidden>
   <div class="modelFrame"><canvas id="studioGeometry" tabindex="0" role="img" aria-label="Organizer geometry. Drag or use arrow keys to rotate. Home resets the view."></canvas></div>
   <div class="geometryTools"><button id="studioLeft" aria-label="Rotate left">↶</button><button id="studioRight" aria-label="Rotate right">↷</button><button id="studioTop">Top</button><button id="studioReset">Reset</button></div>
   <div class="meshCaption"><b id="studioGeometryInfo"></b><span>3MF · 2 mm walls and base</span></div>
  </div>
 </article>
 <article class="projectPane mailPane lilac">
  <div class="paneHead"><span class="paneDot"></span><h2>Email draft</h2><span class="workStage"></span><button class="paneToggle" aria-label="Focus draft"></button></div>
  <div class="paneEmpty">Review the unsent EML file before creating it.</div>
  <div class="paneWork" hidden tabindex="0" aria-label="Email draft preview">
   <div class="draftAddress">To <span id="studioTo"></span> <b>Unsent</b></div>
   <h3 id="studioSubject"></h3><div id="studioDraft"></div>
  </div>
 </article>
 <article class="projectPane codePane sky">
  <div class="paneHead"><span class="paneDot"></span><h2>Code</h2><span class="workStage"></span><button class="paneToggle" aria-label="Focus code"></button></div>
  <div class="paneEmpty">Preview the code and project tests.</div>
  <div class="paneWork" hidden>
   <div class="sourceTabs"><button data-source-tab="text" id="studioFile"></button><button data-source-tab="tests" id="studioTests">Tests</button></div>
   <pre id="studioSource" tabindex="0" aria-label="Source preview"></pre>
  </div>
 </article>
</div>
<div class="studioReview">
 <div class="studioSummary">
  <div id="studioStatus" role="status" aria-live="polite" aria-atomic="true"></div>
  <details id="studioPlan" hidden><summary><b id="studioFileCount"></b> <span id="studioFolder"></span></summary><pre id="studioManifest"></pre></details>
 </div>
 <button id="studioReceipt" hidden>Receipt</button>
 <button id="testStudioPage" hidden>Test in Chrome</button>
 <button id="reviewStudio" hidden>Review in panels</button>
 <button id="studioOpen" class="primary" hidden>Open folder ↗</button>
 <button id="studioRun" class="primary" disabled>Approve &amp; create</button>
</div>`
 const ids=['title','width','depth','height','recipient']
 const fields=ids.map(id=>$('studio'+id[0].toUpperCase()+id.slice(1)))
 const panes=[...root.querySelectorAll('.projectPane')]
 const canvas=$('studioGeometry')
 let ticket=null,confirmed=null,proposed=null,key='',active=false,started=false,sourceTab='text'
 let yaw=-.65,tilt=.68,gesture=null,frame=0,expanded=null
 const request=()=>Object.fromEntries(ids.map((id,i)=>[id,fields[i].type==='number'?fields[i].valueAsNumber:fields[i].value.trim()]))
 const stamp=()=>JSON.stringify(request())
 const status=(s)=>text('studioStatus',s)
 function mark(i,stage,value){
  const elem=panes[i].querySelector('.workStage')
  elem.dataset.stage=stage;elem.textContent=value
 }
 function sync(){
  const blocked=!!busy
  for(const input of fields)input.disabled=blocked
  $('studioPreview').disabled=blocked
  $('studioRun').disabled=blocked||!ticket||key!==stamp()
  $('studioRun').hidden=!!confirmed
  $('studioOpen').hidden=$('studioReceipt').hidden=$('reviewStudio').hidden=!confirmed
  $('testStudioPage').hidden=!confirmed
  $('testStudioPage').disabled=blocked||!confirmed?.anchor
  $('studioOpen').disabled=$('studioReceipt').disabled=$('reviewStudio').disabled=blocked
  $('studioPreview').textContent=confirmed?'New plan':'Preview'
  for(const b of root.querySelectorAll('.geometryTools button'))b.disabled=!proposed
  if($('openStudio'))$('openStudio').disabled=blocked
 }
 window.syncStudio=sync
 function paneFocus(pane){
  expanded=expanded===pane?null:pane
  $('studioPanes').classList.toggle('solo',!!expanded)
  for(const p of panes){
   p.hidden=!!expanded&&p!==expanded
   const b=p.querySelector('.paneToggle')
   b.textContent=p===expanded?'Show all':'Focus'
   b.setAttribute('aria-label',p===expanded?'Show all panes':'Focus '+p.querySelector('h2').textContent)
   b.setAttribute('aria-pressed',String(p===expanded))
  }
  schedule()
 }
 panes.forEach(p=>p.querySelector('.paneToggle').onclick=()=>paneFocus(p))
 function codeTab(name){
  sourceTab=name
  text('studioSource',proposed?.code[name]||'')
  $('studioSource').scrollTop=$('studioSource').scrollLeft=0
  for(const b of root.querySelectorAll('[data-source-tab]'))b.setAttribute('aria-pressed',String(b.dataset.sourceTab===name))
 }
 for(const b of root.querySelectorAll('[data-source-tab]'))b.onclick=()=>codeTab(b.dataset.sourceTab)
 function invalidate(){
  leaveReview()
  ticket=confirmed=proposed=null;key=''
  $('studioOpen').onclick=$('studioReceipt').onclick=null
  $('studioPlan').hidden=true;$('studioPlan').open=false
  for(const id of ['studioFolder','studioManifest','studioSubject','studioTo','studioDraft','studioFile','studioSource','studioGeometryInfo'])text(id,'')
  $('studioTests').hidden=true
  for(const [i,p] of panes.entries()){
   mark(i,'empty','Pending preview')
   p.querySelector('.paneEmpty').hidden=false
   p.querySelector('.paneWork').hidden=true
  }
  canvas.getContext('2d').clearRect(0,0,canvas.width,canvas.height)
  status('Preview the updated project before creating files.')
  sync()
 }
 function showPlan(p,req){
  const validMesh=Array.isArray(p.vertices)&&p.vertices.length>=4&&p.vertices.length<=50000&&
   p.vertices.every(v=>Array.isArray(v)&&v.length===3&&v.every(Number.isFinite))&&
   Array.isArray(p.triangles)&&p.triangles.length>=4&&p.triangles.length<=100000&&
   p.triangles.every(t=>Array.isArray(t)&&t.length===3&&t.every(n=>Number.isSafeInteger(n)&&n>=0&&n<p.vertices.length))
  if(!validMesh||typeof p.plan_hash!=='string'||!/^[\da-f]{64}$/.test(p.plan_hash)||!p.folder||
     !Array.isArray(p.files)||!p.files.length||!p.code?.path||!p.code?.text||!p.draft?.body||!p.draft.subject)
   throw Error('The project preview is incomplete. Review the inputs and try again.')
  proposed=p
  ticket=p.plan_hash;key=JSON.stringify(req)
  text('studioSubject',p.draft.subject)
  text('studioTo',p.draft.recipient||req.recipient||'No recipient')
  text('studioDraft',p.draft.body)
  text('studioFile',p.code.path)
  $('studioTests').hidden=!p.code.tests
  codeTab('text')
  text('studioGeometryInfo',[req.width,req.depth,req.height].join(' × ')+' mm'+(Number.isFinite(p.volume_mm3)?'  ·  '+(p.volume_mm3/1000).toFixed(1)+' cm³':''))
  for(const [i,pane] of panes.entries()){
   mark(i,'preview','Preview')
   pane.querySelector('.paneEmpty').hidden=true
   pane.querySelector('.paneWork').hidden=false
  }
  text('studioFolder',p.folder)
  $('studioFolder').title=p.folder
  text('studioFileCount',p.files.length+' files · Review plan')
  text('studioManifest',p.files.join('\n')+'\n\nPlan SHA-256\n'+p.plan_hash)
  $('studioPlan').hidden=false
  status('Creates one new local folder. No email is sent and no printer is contacted.')
  schedule()
 }
 async function preview(){
  if(busy||!$('studioFields').reportValidity())return
  const req=request()
  if(!req.title){fields[0].focus();status('Give this project a title.');return}
  if(expanded)paneFocus(expanded)
  invalidate()
  await action('Preparing preview',async()=>{
   status('Preparing a local preview…')
   try{
    const result=await invoke('studio_preview',{request:req})
    if(stamp()!==JSON.stringify(req))return
    showPlan(result,req)
   }catch(err){invalidate();status('Preview unavailable. Check the project details.');throw err}
  })
  sync()
 }
 function event({payload:e}){
  if(!active||!e||!Number.isInteger(e.slot)||e.slot<0||e.slot>=panes.length)return
  const labels={working:'Working',verified:'Verified',failed:'Failed'}
  if(!Object.hasOwn(labels,e.stage))return
  mark(e.slot,e.stage,labels[e.stage])
  if(e.message)status(e.message)
 }
 const listening=window.__TAURI__.event.listen('studio-step',event).then(()=>true,()=>false)
 async function run(){
  if(busy||!ticket||key!==stamp())return
  const approval=ticket,stopAt=stopGeneration
  ticket=null
  if(expanded)paneFocus(expanded)
  await action('Building project',async()=>{
   try{
    if(!await listening)throw Error('The project event channel is unavailable.')
    if(stopAt!==stopGeneration)throw Error('Stopped before creating files.')
    active=true
    status('Creating the approved project · Esc to stop')
    const done=await invoke('studio_run',{approval})
    if(!done?.anchor?.run||done.folder!==proposed.folder||!Array.isArray(done.files)||
      done.files.length!==proposed.files.length||done.files.some(file=>!proposed.files.includes(file)))
     throw Error('The completed files differ from the plan. Check the output folder.')
    confirmed=done
    const receipt=evidence('Project · '+request().title,done.anchor)
    for(let i=0;i<panes.length;i++)mark(i,'verified','Verified')
    status(done.message)
    $('studioOpen').onclick=()=>reveal('studio-'+done.anchor.run)
    $('studioReceipt').onclick=()=>openReceipt(receipt)
   }catch(err){
    for(const [i,pane] of panes.entries()){
     const stage=pane.querySelector('.workStage').dataset.stage
     if(stage==='preview'||stage==='working')mark(i,'failed','Unconfirmed')
    }
    status('Project incomplete. Check the folder before approving a new plan.')
    throw err
   }finally{active=false}
  })
  sync()
 }
 $('studioFields').oninput=invalidate
 $('studioFields').onsubmit=e=>{e.preventDefault();preview()}
 $('studioRun').onclick=run
 $('testStudioPage').onclick=()=>{
  if(!busy&&confirmed?.anchor)window.browserReview?.({anchor:confirmed.anchor,slot:null,label:'Batch planner'})
 }
 window.enterStudio=()=>{
  sync()
  if(!started&&!busy){started=true;preview()}
  else schedule()
 }
 if($('openStudio'))$('openStudio').onclick=()=>tab('studio')
 let reviewRun='',reviewActive=false
 const reviewRoles=['Designer','Editor','Engineer']
 const reviewActions=[{mesh:'Model displayed',rotate:'Model rotated'},{draft:'Draft staged'},{source:'Code displayed',highlight:'Code highlighted'}]
 function leaveReview(){
  if(reviewActive||!reviewRun)return
  reviewRun=''
  $('reviewStudioCard').hidden=true
  $('pcMain').classList.remove('reviewOnly')
 }
 window.leaveStudioReview=leaveReview
 window.syncStudioReview=()=>{
  $('approveReview').disabled=!!busy||!reviewRun||reviewRun!==confirmed?.anchor.run||!displayReady()
 }
 window.studioHostStep=payload=>{
  if(!reviewActive)return false
  const {slot,role,action:op,x,y,elapsed_ms:ms}=payload||{}
  if(![slot,x,y,ms].every(Number.isSafeInteger)||slot<0||slot>2||ms<0||role!==reviewRoles[slot]||
    !Object.hasOwn(reviewActions[slot],op))return true
  text('reviewSlot'+slot,reviewActions[slot][op])
  $('hostDetails').hidden=false
  $('hostLog').prepend(line(ms+' ms · '+role+' · '+op+' ('+x+', '+y+')','entry'))
  return true
 }
 $('reviewStudio').onclick=()=>{
  if(!confirmed||busy)return
  reviewRun=confirmed.anchor.run
  text('reviewStudioTitle','Review · '+request().title)
  ;['Inspect and rotate model','Stage unsent draft','Inspect project code'].forEach((v,i)=>text('reviewSlot'+i,v))
  $('reviewStudioCard').hidden=false
  $('pcMain').classList.add('reviewOnly')
  resetActivity();tab('panels')
  window.syncStudioReview()
 }
 $('backStudio').onclick=()=>tab('studio')
 $('approveReview').onclick=()=>{
  if(busy||!reviewRun||reviewRun!==confirmed?.anchor.run||!displayReady())return
  const run=reviewRun,stopAt=stopGeneration
  reviewActive=true
  action('Controlling Windows',async()=>{
   resetActivity();text('pcResult','Checking display…')
   try{
    await hostEvents
    if(!await refreshDisplays(true)||!displayReady())throw Error('Check the selected display and approve again.')
    if(stopAt!==stopGeneration)throw Error('Stopped before opening the review.')
    const display=targetDisplay||displays[0]
    text('pcResult','Review in progress · Esc to stop')
    const done=await invoke('studio_review',{run,display})
    text('pcResult',done.message)
    const receipt=evidence('Windows · Project review',done.anchor)
    $('pcReceipt').hidden=false;$('pcReceipt').onclick=()=>openReceipt(receipt)
    text('pcOpen','Open review folder ↗')
    $('pcOpen').hidden=false;$('pcOpen').onclick=()=>reveal(done.folder)
   }catch(err){
    if(/display|monitor/i.test(String(err))){targetDisplay=null;mustSelect=true;await refreshDisplays(true)}
    text('pcResult','Review stopped · Check Windows');throw err
   }finally{reviewActive=false}
  })
 }

 // Orthographic Z-up projection. Each pixel keeps the nearest triangle so
 // thin walls correctly hide the floor even when their screen bounds overlap.
 function schedule(){
  if(!frame)frame=requestAnimationFrame(()=>{frame=0;draw()})
 }
 const buffer=document.createElement('canvas')
 function draw(){
  if(!proposed||!canvas.clientWidth||!canvas.clientHeight)return
  const ratio=gesture?.pointer!=null?1:Math.min(2.25,Math.max(1.5,devicePixelRatio))
  const w=canvas.width=Math.round(canvas.clientWidth*ratio),h=canvas.height=Math.round(canvas.clientHeight*ratio)
  const g=canvas.getContext('2d'),day=document.documentElement.classList.contains('light')
  const bounds=[0,1,2].map(axis=>{
   let lo=Infinity,hi=-Infinity
   for(const point of proposed.vertices){lo=Math.min(lo,point[axis]);hi=Math.max(hi,point[axis])}
   return [(lo+hi)/2,(hi-lo)/2]
  })
  const [[cx],[cy],[cz,halfZ]]=bounds
  const a=Math.cos(yaw),b=Math.sin(yaw),c=Math.cos(tilt),d=Math.sin(tilt)
  const project=(x,y,z)=>{
   const u=x*a-y*b,v=x*b+y*a
   return [u,v*d-z*c,v*c+z*d,z]
  }
  let uMax=0,vMax=0
  const points=proposed.vertices.map(([x,y,z])=>{
   const p=project(x-cx,y-cy,z-cz)
   uMax=Math.max(uMax,Math.abs(p[0]));vMax=Math.max(vMax,Math.abs(p[1]))
   return p
  })
  const scale=Math.min(.405*w/Math.max(.001,uMax),.383*h/Math.max(.001,vMax))
  const screen=([x,y,z,t])=>[w*.5+x*scale,h*.49+y*scale,z,t]
  const pixels=points.map(screen)
  // A 10 mm reference grid sits on the lower face of the planned model.
  const extent=500
  g.lineWidth=ratio*.7
  for(let n=-extent;n<=extent;n+=10){
   g.strokeStyle=day?(n%50?'#42615c10':'#42615c28'):(n%50?'#98e4ce0e':'#98e4ce21')
   g.beginPath()
   for(const axis of [0,1]){
    const projectLine=t=>screen(project(axis?t:n,axis?n:t,-halfZ))
    const l=projectLine(-extent),r=projectLine(extent)
    g.moveTo(l[0],l[1]);g.lineTo(r[0],r[1])
   }
   g.stroke()
  }
  buffer.width=w;buffer.height=h
  const ctx=buffer.getContext('2d'),image=ctx.createImageData(w,h),out=image.data
  const depth=new Float32Array(w*h).fill(-Infinity)
  for(const [i,j,k] of proposed.triangles){
   const [x,y,z,t]=pixels[i],[x1,y1,z1,t1]=pixels[j],[x2,y2,z2,t2]=pixels[k]
   const dx=x1-x,dy=y1-y,dz=(z1-z)*scale,ex=x2-x,ey=y2-y,ez=(z2-z)*scale
   const area=dx*ey-dy*ex
   if(Math.abs(area)<1e-6)continue
   const nx=dy*ez-dz*ey,ny=dz*ex-dx*ez
   const brightness=Math.max(0,Math.sign(area)*(-.38*nx-.74*ny+.54*area)/Math.hypot(nx,ny,area))
   const left=Math.max(0,Math.floor(Math.min(x,x1,x2))),right=Math.min(w-1,Math.ceil(Math.max(x,x1,x2)))
   const top=Math.max(0,Math.floor(Math.min(y,y1,y2))),bottom=Math.min(h-1,Math.ceil(Math.max(y,y1,y2)))
   for(let row=top;row<=bottom;row++){
    for(let col=left;col<=right;col++){
     const u=((col+.5-x)*ey-(row+.5-y)*ex)/area,v=(dx*(row+.5-y)-dy*(col+.5-x))/area
     if(u<-.00001||v<-.00001||u+v>1.00001)continue
     const at=row*w+col,dist=z+u*(z1-z)+v*(z2-z)
     if(dist<=depth[at])continue
     depth[at]=dist
     const level=(t+u*(t1-t)+v*(t2-t)+halfZ)/Math.max(.01,halfZ*2)
     const light=.32+.52*brightness+.16*level,idx=4*at
     out[idx]=(day?49:86)*light+25*brightness**4
     out[idx+1]=(day?181:228)*light
     out[idx+2]=(day?156:199)*light
     out[idx+3]=255
    }
   }
  }
  ctx.putImageData(image,0,0)
  g.shadowBlur=18*ratio;g.shadowOffsetY=9*ratio;g.shadowColor=day?'#05251a30':'#04080866'
  g.drawImage(buffer,0,0)
 }
 function orbit(x,y){
  yaw+=x;tilt=Math.max(.09,Math.min(Math.PI/2,tilt+y))
  schedule()
 }
 function reset(){yaw=-.65;tilt=.68;schedule()}
 $('studioLeft').onclick=()=>orbit(-Math.PI/8,0)
 $('studioRight').onclick=()=>orbit(Math.PI/8,0)
 $('studioTop').onclick=()=>{yaw=0;tilt=Math.PI/2;schedule()}
 $('studioReset').onclick=reset
 canvas.onkeydown=e=>{
  const moves={ArrowLeft:[-.2,0],ArrowRight:[.2,0],ArrowUp:[0,.13],ArrowDown:[0,-.13]}
  if(Object.hasOwn(moves,e.key)){e.preventDefault();orbit(...moves[e.key])}
  else if(e.key==='Home'){e.preventDefault();reset()}
 }
 canvas.onpointerdown=e=>{
  if(e.button!==0||gesture)return
  canvas.setPointerCapture(e.pointerId)
  gesture={pointer:e.pointerId,x:e.clientX,y:e.clientY}
 }
 canvas.onpointermove=e=>{
  if(gesture?.pointer!==e.pointerId)return
  orbit((e.clientX-gesture.x)*.012,(gesture.y-e.clientY)*.012)
  gesture.x=e.clientX;gesture.y=e.clientY
 }
 canvas.onlostpointercapture=()=>{gesture=null;schedule()}
 new ResizeObserver(schedule).observe(canvas)
 new MutationObserver(schedule).observe(document.documentElement,{attributes:true,attributeFilter:['class']})
 for(const pane of panes)pane.querySelector('.paneToggle').textContent='Focus'
 invalidate()
}
