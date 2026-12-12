// SPDX-License-Identifier: MIT
// Two actual isolated Chromium profiles. Render only the captures and input
// coordinates observed in this operation. No user-supplied document is mounted.
'use strict'
{
 const views=[[1100,720],[390,780]],names=['Desktop','Narrow'],stages=['loaded','interaction','checked']
 const captions=['Loaded','Click','Readback']
 const integer=(n,max)=>Number.isSafeInteger(n)&&n>=0&&n<=max
 const hex=(s,n=64)=>typeof s==='string'&&s.length===n&&/^[a-f0-9]+$/.test(s)
 const label=(s,n=300)=>typeof s==='string'&&s.length>0&&s.length<=n&&!/[\u0000-\u001f\u007f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/u.test(s)
 const valid=(s)=>s?.v===1&&hex(s.run,32)&&receiptFields(s)&&integer(s.count,200)&&s.count>0
 function png(data,[w,h]){
  if(typeof data!=='string'||data.length<48||data.length>1398104||!data.startsWith('iVBORw0KGgo')||
     !/^[A-Za-z0-9+/]+={0,2}$/.test(data)||data.length%4)return null
  const raw=atob(data)
  if(raw.length>1048576||raw.slice(12,16)!=='IHDR')return null
  const binary=Uint8Array.from(raw,c=>c.charCodeAt(0))
  const head=new DataView(binary.buffer)
  return head.getUint32(16)===w&&head.getUint32(20)===h?binary:null
 }
 async function digest(bytes){
  const hash=await crypto.subtle.digest('SHA-256',bytes)
  return [...new Uint8Array(hash)].map(x=>x.toString(16).padStart(2,'0')).join('')
 }
 // Both views use the same observed coordinates, scaled in the image's
 // own coordinate space. The enlarged view never re-opens the page.
 function paint(image,marker,i,j,frame){
  const [w,h]=views[i]
  image.alt=names[i]+' view · '+captions[j]
  image.src='data:image/png;base64,'+frame.png
  image.hidden=false
  marker.hidden=j!==1
  if(!marker.hidden){
   marker.style.left=100*frame.x/w+'%'
   marker.style.top=100*frame.y/h+'%'
   image.alt+=' at '+frame.x+', '+frame.y
  }
 }
 function inspect(i,frames,selected,opener){
  if(busy||!frames[selected]||$('browserCapture'))return
  const [w,h]=views[i]
  const viewer=make('dialog'),header=line('','bsHeader'),title=make('h2',names[i]+' · '+w+' × '+h)
  viewer.id='browserCapture';title.id='bsCaptureTitle'
  viewer.setAttribute('aria-labelledby',title.id)
  header.append(title)
  const fit=addButton(header,'Fit',()=>{actual=!actual;render()})
  const back=addButton(header,'Back',()=>viewer.close())
  const panel=line('','bsViewport'),plane=line('','bsPlane'),image=make('img'),marker=line('','bsTarget')
  panel.tabIndex=0
  panel.setAttribute('role','region')
  panel.setAttribute('aria-label','Screenshot · Use arrow keys to scroll')
  marker.setAttribute('aria-hidden','true')
  plane.append(image,marker);panel.append(plane)
  const foot=line('','bsInspectFoot'),readout=make('small'),history=line('','bsHistory')
  readout.setAttribute('role','status')
  const buttons=captions.map((text,j)=>{
   const button=addButton(history,text,()=>{selected=j;render()})
   button.disabled=!frames[j]
   return button
  })
  foot.append(readout,history)
  let actual=true
  function render(){
   const frame=frames[selected]
   fit.textContent=actual?'Fit':'Actual size'
   panel.dataset.actual=String(actual)
   paint(image,marker,i,selected,frame)
   buttons.forEach((button,j)=>button.setAttribute('aria-pressed',String(selected===j)))
   readout.textContent=captions[selected]+' · '+frame.elapsed_ms+' ms'+(selected===1?' · '+frame.x+', '+frame.y+' px':'')
   panel.scrollLeft=selected===1?frame.x-panel.clientWidth/2:0
   panel.scrollTop=selected===1?frame.y-panel.clientHeight/2:0
  }
  viewer.dataset.view=names[i]
  viewer.append(header,panel,foot)
  viewer.addEventListener('close',()=>{
   viewer.remove()
   if(opener.isConnected)opener.focus({preventScroll:true})
  },{once:true})
  document.body.append(viewer)
  viewer.showModal()
  render();back.focus({preventScroll:true})
 }
 function seat(parent,i){
  const [w,h]=views[i]
  const area=make('article','','bsDevice'),title=line('','bsDeviceLabel'),stage=make('small','Waiting')
  title.append(make('b',names[i]),make('span',w+' × '+h),stage)
  const bay=line('','bsBay'),plane=line('','bsPlane')
  const image=make('img'),marker=line('','bsTarget')
  image.hidden=marker.hidden=true
  marker.setAttribute('aria-hidden','true')
  plane.append(image,marker);bay.append(plane)
  const info=make('ul','','bsChecks')
  const frames=[],actions=line('','bsHistory')
  const buttons=captions.map((text,j)=>{
   const b=addButton(actions,text,()=>{if(!busy&&frames[j])display(j)})
   b.setAttribute('aria-label',names[i]+' · '+text)
   b.disabled=true
   return b
  })
  area.append(title,bay,actions,info)
  parent.append(area)
  let last=-1,selected=-1
  const zoom=addButton(title,'Enlarge',()=>inspect(i,frames,selected,zoom),'bsZoom')
  zoom.setAttribute('aria-label','Enlarge '+names[i]+' capture')
  zoom.hidden=true
  function display(j){
   const frame=frames[j]
   selected=j
   paint(image,marker,i,j,frame)
   stage.textContent=captions[j]+' · '+frame.elapsed_ms+' ms'
   buttons.forEach((b,k)=>b.setAttribute('aria-pressed',String(k===j)))
  }
  function receive(frame){
   const j=stages.indexOf(frame.stage)
   if(j<0||j<=last||!integer(frame.elapsed_ms,20000)||last>=0&&frame.elapsed_ms<frames[last].elapsed_ms||
      frame.viewport?.length!==2||frame.viewport[0]!==w||frame.viewport[1]!==h||
      (j===1?!(integer(frame.x,w-1)&&integer(frame.y,h-1)):frame.x!=null||frame.y!=null)||
      !png(frame.png,views[i]))return false
   frames[j]=frame
   last=j
   display(j)
   return true
  }
  async function check(s,hash){
   if(s?.slot!==i||s.width!==w||s.height!==h||!label(s.title,480)||s.document_hash!==hash||
      !integer(s.elapsed_ms,20000)||!hex(s.hash)||!Array.isArray(s.checks)||s.checks.length<1||
      !Array.isArray(s.issues)||s.checks.length+s.issues.length>16||
      ![...s.checks,...s.issues].every(v=>label(v)))return false
   const raw=png(s.png,views[i])
   if(!raw||await digest(raw)!==s.hash)return false
   if(frames[2])return frames[2].png===s.png&&frames[2].elapsed_ms===s.elapsed_ms
   // An inactive WebView can miss intermediate events. Only show the
   // measured final frame and keep the missing stages unavailable.
   return receive({stage:'checked',viewport:[w,h],png:s.png,elapsed_ms:s.elapsed_ms})
  }
  return {
   receive,check,
   show(s){
    for(const text of s.checks)info.append(make('li',text))
    for(const text of s.issues)info.append(make('li',text,'bsIssue'))
    buttons.forEach((b,j)=>b.disabled=!frames[j])
    zoom.hidden=false
    image.onclick=()=>zoom.click()
    display(2)
   },
   discard(){
    image.hidden=marker.hidden=true;image.removeAttribute('src')
    zoom.hidden=true;image.onclick=null
    frames.length=0;info.replaceChildren();stage.textContent='Unconfirmed'
    buttons.forEach(b=>b.disabled=true)
   }
  }
 }
 window.browserReview=async({anchor,slot,label:subject,hash})=>{
  if(busy||scanning||$('browserReview')||!valid(anchor)||
      (slot!==null&&(!integer(slot,5)||!hex(hash)))||!label(subject,160))return
  const sheet=make('dialog');sheet.id='browserReview';sheet.setAttribute('aria-labelledby','bsHeading')
  const head=line('','bsHeader'),parts=line('','bsTitle')
  const heading=make('h2',subject);heading.id='bsHeading'
  parts.append(make('small','Chrome · Isolated computers'),heading);head.append(parts)
  let closing=false,running=false,disposed=false
  const close=()=>{if(!running&&sheet.open)sheet.close()}
  const exit=addButton(head,'Close',close);exit.setAttribute('aria-label','Close browser checks')
  const body=line('','bsBody'),summary=make('p','Checking the local browser environment…','bsSummary')
  summary.setAttribute('role','status')
  const pair=line('','bsPair'),seats=views.map((_,i)=>seat(pair,i))
  const note=make('p',slot===null?'Two browsers will change different dimensions in the project and check the resulting counts.':
   'Two browsers will check the heading, layout and opposite ends of the saved page. Scripts are not run.','bsNote')
  const info=make('details','','bsDetails')
  info.append(make('summary','Source and test details'),make('pre','Original run\n'+anchor.run+(hash?'\nPage SHA-256\n'+hash:'')))
  const policy=make('p','Both browsers use temporary profiles in SwarmOS-L2 without external network access. The app saves six screenshots and signed observations on this PC.','bsNote')
  info.append(policy)
  body.append(summary,note,pair,info)
  const footer=line('','bsActions'),state=make('small','Local check')
  footer.append(state)
  const run=addButton(footer,'Review test…',test,'primary');run.disabled=true
  const stop=addButton(footer,'Stop',cancel,'stop');stop.hidden=true
  sheet.append(head,body,footer);document.body.append(sheet)
  // Disabling the focused Review button can move focus to document.body.
  // Capture before the app-wide Escape listener and the dialog cancel event.
  const escape=e=>{
   if(e.key!=='Escape'||!sheet.open||!running)return
   e.preventDefault();e.stopPropagation();cancel()
  }
  document.addEventListener('keydown',escape,true)
  sheet.addEventListener('close',()=>{
   document.removeEventListener('keydown',escape,true)
   disposed=true;sheet.remove()
  },{once:true})
  sheet.addEventListener('cancel',e=>{if(running){e.preventDefault();cancel()}})
  sheet.showModal()
  function cancel(){
   if(!running||closing)return
   closing=true;stop.disabled=true
   summary.textContent='Stopping both browsers…'
   if(generation===stopGeneration&&!$('stop').hidden)$('stop').click()
  }
  function lockSheet(value){
   running=value
   stop.hidden=!value;exit.disabled=value;stop.disabled=false
   if(value)stop.focus({preventScroll:true})
  }
  const generation=stopGeneration
  lockSheet(true)
  await action('Checking browsers',async()=>{
   let status
   try{status=await invoke('browser_status')}catch{}
   if(disposed)return
   if(closing||generation!==stopGeneration){
    summary.textContent='Check stopped. No page was opened.'
   }else if(status?.available===true&&label(status.browser,64)){
    state.textContent=status.browser
    summary.textContent='Ready to compare both layouts'
    run.disabled=false
   }else{
    summary.textContent='The isolated browser runtime is unavailable'
    note.textContent='Install the browser package in the dedicated SwarmOS-L2 environment, then try again. The saved project is unchanged.'
    pair.hidden=true;run.hidden=true
    state.textContent='No browser launched'
   }
  })
  lockSheet(false)
  if(!run.disabled&&!disposed)run.focus({preventScroll:true})
  async function test(){
   if(disposed||busy||running||closing||run.disabled||generation!==stopGeneration)return
   lockSheet(true);run.hidden=run.disabled=true
   state.textContent='Waiting for Windows approval'
   summary.textContent='Review this local test in Windows'
   let received='',broken=false,undo,report
   await action('Testing page',async()=>{
    const live=()=>!disposed&&sheet.open&&!closing&&stopGeneration===generation
    try{
     undo=await window.__TAURI__.event.listen('browser-step',({payload:e})=>{
      if(!live()||!hex(e?.run,32)||e.run===anchor.run||received&&received!==e.run)return
      if(!integer(e.slot,1))return
      try{
       if(!seats[e.slot].receive(e)){broken=true;return}
       received=e.run
       state.textContent='Local captures'
       summary.textContent='Checking the page in two browsers…'
      }catch{broken=true}
     })
     if(!live())return
     const result=await invoke('browser_test',{run:anchor.run,slot})
     if(!live()||broken||!valid(result?.anchor)||result.anchor.count!==8||
       result.run!==result.anchor.run||received&&received!==result.run||
       result.source_run!==anchor.run||result.run===anchor.run||result.anchor.nonce===anchor.nonce||
       result.anchor.public_key!==anchor.public_key||!hex(result.source_hash)||hash&&result.source_hash!==hash||
       !integer(result.overlap_ms,20000)||!Array.isArray(result.seats)||result.seats.length!==2||
       !(await Promise.all(seats.map((s,i)=>s.check(result.seats[i],result.source_hash)))).every(Boolean)||
       result.seats[0].title!==result.seats[1].title||!live())return
     report=result
    }catch{}finally{undo?.()}
   })
   lockSheet(false)
   if(disposed)return
   if(!report||closing||stopGeneration!==generation){
    seats.forEach(s=>s.discard())
    summary.textContent=closing||stopGeneration!==generation?'Browser checks stopped':'The test could not be confirmed'
    state.textContent='No confirmed report'
    note.textContent='No result was accepted. Check approval and the original project files before starting another test. Some local captures may remain.'
    exit.focus();return
   }
   const issues=report.seats.flatMap(s=>s.issues)
   summary.textContent=issues.length?'Review '+issues.length+(issues.length===1?' layout issue':' layout issues'):'Both layouts passed the page checks'
   summary.classList.add(issues.length?'bsNeedsReview':'bsPassed')
   state.textContent=report.overlap_ms?report.overlap_ms+' ms of overlapping checks':'No measured overlap'
   note.textContent='Select a captured step below each view. Timings are relative to that browser’s start.'
   seats.forEach((s,i)=>s.show(report.seats[i]))
   const proof=evidence('Browser checks · '+subject,report.anchor)
   info.append(make('pre','Test run\n'+report.run+'\nPage SHA-256\n'+report.source_hash+'\n\n'+receiptLabel(report.anchor)))
   addButton(footer,'Receipt',()=>{close();openReceipt(proof)})
   addButton(footer,'Open captures ↗',()=>{if(!busy){close();reveal('browser-'+report.run)}},'primary')
   exit.focus({preventScroll:true})
  }
 }
}
