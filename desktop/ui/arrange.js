// SPDX-License-Identifier: MIT
// The drawing is a scale map of native rectangles. No screenshots, control
// discovery, activation or input. A layout approval never grants a read pass.
'use strict'
window.bindWindowLayout=({picker,report,selection,windowsTask,resetList,proof,name,sameWindow,selectedScreen})=>{
 const put=(root,el,id)=>{if(id)el.id=id;root.append(el);return el}
 const group=(root,cls,id)=>put(root,make('div','',cls),id)
 const section=group(picker,'waLayout','windowLayout')
 const head=group(section,'waLayoutRow')
 head.append(make('b','Arrange windows'))
 const review=addButton(head,'Preview layout',()=>prepare(false));review.id='layoutReview'
 section.append(make('small','Use the same selection to move and resize two to four windows. No control scan. Select resizable, non-maximized apps on one display.'))
 const hint=put(section,make('small'),'layoutHint');hint.setAttribute('role','status')
 const result=make('div','','waLayoutResult');result.id='layoutResult';result.hidden=true
 report.after(result)
 const prior=group(result,'waLayoutRow')
 const label=put(prior,make('b'),'layoutState');label.setAttribute('role','status')
 const restore=addButton(prior,'Preview restore',()=>prepare(true));restore.id='layoutRestore'
 const details=put(result,make('small'),'layoutDetails')
 const sheet=put(document.body,make('dialog','','waLayoutDialog'),'layoutDialog')
 sheet.setAttribute('aria-labelledby','layoutTitle')
 const lead=group(sheet,'waLayoutRow'),title=put(lead,make('h2'),'layoutTitle')
 const cancel=addButton(lead,'Cancel',()=>sheet.close());cancel.id='layoutCancel'
 const caption=put(sheet,make('p'),'layoutScope'),maps=group(sheet,'waLayoutMaps')
 const list=group(sheet,'waLayoutRows','layoutRows')
 const note=put(sheet,make('p'),'layoutLimit')
 const bar=group(sheet,'waLayoutRow waLayoutConfirm'),limit=put(bar,make('small'))
 const accept=addButton(bar,'Arrange…',commit,'primary');accept.id='layoutContinue'
 let locked=true,pending=null,undo=null,serial=0,epoch=0,expiry,restoreExpiry,trigger=null
 const hex=(v,n)=>typeof v==='string'&&v.length===n&&/^[0-9a-f]+$/.test(v)
 const future=(ms,ttl)=>Number.isSafeInteger(ms)&&ms>Date.now()&&ms<=Date.now()+ttl
 const displayEqual=(a,b)=>a&&b&&['id','x','y','width','height','primary','dpi'].every(k=>a[k]===b[k])
 const validBox=(v,d)=>Array.isArray(v)&&v.length===4&&v.every(Number.isSafeInteger)&&
  v[2]>=100&&v[3]>=60&&v[2]<=65535&&v[3]<=65535&&v[0]>=d.x&&v[1]>=d.y&&
  v[0]+v[2]<=d.x+d.width&&v[1]+v[3]<=d.y+d.height
 const sameBox=(a,b)=>a.every((n,i)=>n===b[i])
 const overlap=([x,y,w,h],[u,v,a,b])=>x<u+a&&u<x+w&&y<v+b&&v<y+h
 const geometry=([x,y,w,h])=>w+' × '+h+' at ('+x+', '+y+')'
 const chosen=()=>selection().map(w=>({id:w.id,app:w.app,title:w.title||''}))
 function fit(p,d,targets,prior){
  return p?.restore===!!prior&&hex(p.run,32)&&hex(p.approval,64)&&future(p.expires_utc_ms,90000)&&
   displayEqual(p.display,d)&&d.width>0&&d.height>0&&[d.x,d.y,d.width,d.height,d.dpi].every(Number.isSafeInteger)&&
   Array.isArray(p.windows)&&p.windows.length===targets.length&&targets.length>=2&&targets.length<=4&&
   new Set(targets.map(w=>w.id)).size===targets.length&&
   p.windows.every((item,i)=>sameWindow(item?.window,targets[i])&&validBox(item.before,d)&&validBox(item.after,d)&&
    (prior?sameBox(item.before,prior.windows[i].after)&&sameBox(item.after,prior.windows[i].before):
     !p.windows.slice(0,i).some(other=>overlap(other.after,item.after))))&&
   p.windows.some(item=>!sameBox(item.before,item.after))
 }
 function identity(p,targets,prior){
  if(!displayEqual(selectedScreen(),p.display))return false
  if(prior)return undo===prior&&prior.deadline>Date.now()&&p.run!==prior.run
  const now=chosen()
  return !locked&&now.length===targets.length&&targets.every((w,i)=>sameWindow(w,now[i]))
 }
 function drawn(key,p){
  const view=group(maps,'waLayoutMap'),d=p.display
  view.append(make('b',key==='before'?'Current bounds':p.restore?'Original bounds':'Proposed bounds'))
  const area=group(view,'waLayoutDisplay')
  area.setAttribute('aria-hidden','true')
  area.style.aspectRatio=d.width+' / '+d.height
  for(const [i,row] of p.windows.entries()){
   const [x,y,w,h]=row[key]
   const rect=put(area,make('span',String(i+1),'waLayoutTile '+['mint','lilac','sky','peach'][i]))
   Object.assign(rect.style,{left:100*(x-d.x)/d.width+'%',top:100*(y-d.y)/d.height+'%',
                            width:100*w/d.width+'%',height:100*h/d.height+'%'})
  }
 }
 function draw(p){
  title.textContent=p.restore?'Restore window positions':'Arrange windows'
  caption.textContent='Work area · '+geometry([p.display.x,p.display.y,p.display.width,p.display.height])+' px'
  maps.replaceChildren();list.replaceChildren()
  drawn('before',p);drawn('after',p)
  for(const [i,item] of p.windows.entries()){
   const row=put(list,make('button','','waLayoutItem '+['mint','lilac','sky','peach'][i]))
   row.type='button'
   row.title='Highlight this window on both maps'
   row.setAttribute('aria-label','Highlight '+(i+1)+' · '+name(item.window)+' · From '+geometry(item.before)+' to '+geometry(item.after))
   const highlight=key=>{
    for(const display of maps.querySelectorAll('.waLayoutDisplay'))
     for(const [index,tile] of Array.from(display.children).entries())tile.classList.toggle('waLayoutFocus',index===key)
   }
   row.onpointerenter=row.onfocus=()=>highlight(i)
   row.onpointerleave=row.onblur=()=>highlight(Array.from(list.children).indexOf(document.activeElement))
   row.onclick=()=>{highlight(i);maps.scrollIntoView({block:'nearest'})}
   row.append(make('b',(i+1)+' · '+name(item.window)),make('span','From '+geometry(item.before)),make('span','To '+geometry(item.after)))
  }
  note.textContent='Only the listed windows can move and resize. Other windows may still cover them. Nothing is launched, typed or clicked. Keep windows still during verification. Stop cannot undo a move.'
  limit.textContent=p.restore?'Windows will ask for one-time approval.':'Windows will ask for approval. Restore is available briefly if the windows stay unchanged.'
  accept.textContent=p.restore?'Restore…':'Arrange…'
  accept.disabled=false
  sheet.showModal();sheet.scrollTop=0;cancel.focus({preventScroll:true})
 }
 function cancelPreview(){
  clearTimeout(expiry);serial++;pending=null;accept.disabled=true
  if(sheet.open)sheet.close()
  maps.replaceChildren();list.replaceChildren()
 }
 function dropUndo(reason){
  clearTimeout(restoreExpiry);undo=null;restore.hidden=true;restore.disabled=true
  if(reason)details.textContent=reason
 }
 function lock(wait){
  locked=wait
  review.disabled=wait||selection().length<2||selection().length>4
  if(undo&&(undo.stop!==stopGeneration||undo.deadline<=Date.now()))dropUndo('Restore expired. Check the apps directly.')
  if(undo){
   const matches=displayEqual(undo.display,selectedScreen())
   restore.hidden=false
   restore.disabled=!!busy||scanning||readingDisplays||!matches
   details.textContent=(!matches?'Select the original display. ':'')+'Restore by '+new Date(undo.deadline).toLocaleTimeString()+
    ' if window titles, positions and sizes stay unchanged.'
  }
 }
 function invalidate(){
  if(!pending?.prior)cancelPreview()
  hint.textContent=''
 }
 function reset(){
  epoch++;cancelPreview();dropUndo();hint.textContent='';details.textContent='';label.textContent='';result.hidden=true
 }
 function prepare(restoring){
  if(current!=='pc'||busy||readingDisplays||sheet.open||!selectedScreen()||!restoring&&(!picker.open||picker.hidden))return
  lock(locked)
  if(restoring?(restore.disabled||!undo):review.disabled)return
  const prior=restoring?undo:null
  const targets=prior?prior.windows.map(row=>row.window):chosen()
  if(!targets.every(w=>typeof w.id==='string'&&!!w.id&&typeof w.app==='string'&&w.app))return
  const stop=stopGeneration,stamp=++serial
  trigger=restoring?restore:review
  const msg=restoring?details:hint
  msg.textContent='Checking the selected windows…'
  let plan
  return windowsTask('Checking window positions…',async(d,check)=>{
   try{
    const p=await invoke('layout_preview',{targets:prior?[]:targets.map(w=>w.id),restore:prior?.token||null})
    check()
    if(serial===stamp&&stop===stopGeneration&&fit(p,d,targets,prior))plan=p
   }catch{ /* A stale native selection never becomes a new approval. */ }
  })?.then(()=>{
   if(current!=='pc'||stamp!==serial)return
   if(!plan||stop!==stopGeneration||!identity(plan,targets,prior)){
    if(prior)dropUndo('Restore unavailable. Check the display and window positions.')
    else msg.textContent='Preview unavailable. Choose resizable, non-maximized windows on the same display, then refresh.'
    text('pcResult','Layout not approved. No move requested.')
    return
   }
   msg.textContent='';text('pcResult','Review the exact window positions before approval.')
   pending={plan,targets,prior,stop}
   draw(plan)
   expiry=setTimeout(()=>{
    if(pending?.plan===plan){cancelPreview();msg.textContent='Preview expired. Review again.'}
   },Math.min(plan.expires_utc_ms,prior?.deadline??Infinity)-Date.now()+1)
  })
 }
 function valid(r,p){
  const a=r?.anchor
  if(!a||a.v!==1||!receiptFields(a)||a.count!==3||
     a.run!==p.run||r.approval!==p.approval||!['unknown','verified'].includes(r.status))return false
  if(p.restore||r.status==='unknown')return r.restore===null&&r.restore_expires_utc_ms===null
  return hex(r.restore,32)&&future(r.restore_expires_utc_ms,600000)
 }
 function commit(){
  if(!sheet.open||!pending||busy||current!=='pc')return
  const {plan:p,prior,targets,stop}=pending
  if(readingDisplays||stop!==stopGeneration||!fit(p,selectedScreen(),targets,prior)||!identity(p,targets,prior)){
   cancelPreview();text('pcResult','Selection changed. Review again.');return
  }
  trigger=null;cancelPreview();dropUndo()
  const generation=epoch
  const title=prior?'Restore windows':'Arrange windows'
  let r
  result.hidden=false;label.textContent='Waiting for Windows approval…';details.textContent=''
  return windowsTask(prior?'Review restore in Windows.':'Review arrangement in Windows.',async(d,check)=>{
   try{
    if(!fit(p,d,targets,prior))return
    const done=await invoke('layout_run',{approval:p.approval})
    check()
    if(valid(done,p)&&(!prior||prior.signer===done.anchor.public_key))r=done
   }catch{ /* May be refusal, interruption or an unconfirmed move. */ }
  })?.then(()=>{
   if(generation!==epoch||current!=='pc'){result.hidden=true;return}
   const confirmed=stop===stopGeneration&&r?.status==='verified'&&displayEqual(selectedScreen(),p.display)
   resetList('Refresh windows before another task.')
   const note=confirmed?targets.length+' windows '+(prior?'restored':'arranged')+' · Positions checked':
    'No confirmed layout · Check the apps before retrying'
   label.textContent=note;text('pcResult',note)
   if(r&&stop===stopGeneration)proof(title,r.anchor)
   if(confirmed&&!prior){
    undo={signer:r.anchor.public_key,token:r.restore,deadline:r.restore_expires_utc_ms,windows:p.windows,display:p.display,run:p.run,stop}
    restoreExpiry=setTimeout(()=>{dropUndo('Restore expired. Check the apps directly.')},undo.deadline-Date.now()+1)
   }
   lock(locked);result.tabIndex=-1;result.focus({preventScroll:true});result.scrollIntoView({block:'nearest'})
  })
 }
 sheet.addEventListener('close',()=>{
  if(sheet.open)return
  cancelPreview()
  if(trigger?.isConnected&&!busy)trigger.focus({preventScroll:true})
  trigger=null
 })
 window.arrangeUI={reset}
 reset()
 return {invalidate,lock}
}
