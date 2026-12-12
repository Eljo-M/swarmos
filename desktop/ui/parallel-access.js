// SPDX-License-Identifier: MIT
// A shared window picker. Comparison and arrangement have separate approvals.
'use strict'
window.bindParallelAccess=({windowsTask,resetList,proof,name,sameWindow,selectedScreen})=>{
 const picker=make('details','','readers'),summary=make('summary','Compare or arrange open windows')
 const choices=make('div','','readerChoices'),hint=make('small'),flags=make('label')
 const overlay=make('input'),card=make('div','','readerCard'),report=make('section','','readers')
 const footer=make('div','','accessHead'),review=addButton(footer,'Review comparison',preview)
 const continueButton=addButton(footer,'Continue to Windows',run,'primary')
 const message=make('div','','readerMessage')
 picker.id='parallelPicker';overlay.id='readerMarkers';review.id='readerReview'
 continueButton.id='readerContinue';report.id='readerResult';choices.id='readerChoices'
 report.setAttribute('aria-label','Window comparison');report.tabIndex=-1
 message.setAttribute('role','status')
 overlay.type='checkbox';overlay.checked=false;overlay.onchange=invalidate
 flags.append(overlay,make('span','Show temporary read markers during comparison'))
 footer.prepend(hint)
 picker.append(summary,make('p','Choose two to four visible windows from different processes. Compare reads supported controls once. Arrange changes window positions and sizes only.'),choices,flags,card,message,footer)
 $('accessStatus').after(picker,report)
 let rows=[],selected=[],pending=null,locked=true,expiry,active=null,reviewGeneration=-1
 const arrangement=window.bindWindowLayout?.({picker,report,selection:()=>selected,windowsTask,resetList,proof,name,sameWindow,selectedScreen})
 function invalidate(){
  arrangement?.invalidate()
  clearTimeout(expiry);pending=null;card.hidden=true;card.replaceChildren()
  message.textContent='';lock(locked)
 }
 function clear(){
  rows=[];selected=[];active=null;overlay.checked=false
  choices.replaceChildren();picker.open=false;picker.hidden=true
  report.replaceChildren();report.hidden=true;invalidate()
 }
 function lock(wait){
  locked=wait
  arrangement?.lock(wait||!!pending)
  for(const row of rows)row.input.disabled=locked||!row.input.checked&&selected.length>=4
  overlay.disabled=locked;review.disabled=locked||selected.length<2
  review.hidden=!!pending;continueButton.hidden=!pending
  continueButton.disabled=locked||!pending||Date.now()>=pending.expires_utc_ms
  hint.textContent=selected.length+' of 4 selected'
 }
 function list(windows,matches){
  if(rows.length!==windows.length||rows.some((r,i)=>r.window!==windows[i])){
   clear()
   if(windows.length<2)return
   picker.hidden=false
   for(const w of windows){
    const label=make('label'),input=make('input')
    input.type='checkbox'
    input.onchange=()=>{
     if(locked||input.checked&&selected.length>=4){input.checked=selected.includes(w);return}
     selected=selected.filter(v=>v!==w)
     if(input.checked)selected.push(w)
     invalidate()
    }
    label.append(input,make('span',name(w)))
    choices.append(label);rows.push({input,label,window:w})
   }
  }
  for(const row of rows)row.label.hidden=!row.input.checked&&!matches.includes(row.window)
 }
 function matchesPlan(p){
  return reviewGeneration===stopGeneration&&p?.overlay===overlay.checked&&/^[\da-f]{32}$/.test(p.run)&&/^[\da-f]{64}$/.test(p.approval)&&
   Number.isSafeInteger(p.expires_utc_ms)&&p.expires_utc_ms>Date.now()&&p.expires_utc_ms<=Date.now()+90000&&
   Array.isArray(p.windows)&&p.windows.length===selected.length&&p.windows.every((w,i)=>sameWindow(w,selected[i]))
 }
 function preview(){
  if(locked||busy||pending||selected.length<2||selected.length>4)return
  invalidate()
  reviewGeneration=stopGeneration
  const args={targets:selected.map(w=>w.id),overlay:overlay.checked}
  return windowsTask('Checking window identities…',async(d,check)=>{
   const p=await invoke('parallel_preview',args)
   check()
   if(!matchesPlan(p))throw Error('Window selection changed. Refresh and try again.')
   card.hidden=false
   card.append(make('b','Review one read-only pass'))
   p.windows.forEach((w,i)=>card.append(make('div','Reader '+(i+1)+' · '+name(w))))
   card.append(make('small','Check each window yourself. A signed runtime can host an unverified program.'))
   card.append(make('p','Local record includes supported control names, states and scan times.'+
    (p.overlay?' Up to six observed positions per window can appear on screen and in the record.':' No on-screen markers or recorded positions.')))
   pending=p;lock(locked)
   expiry=setTimeout(()=>{if(pending===p){invalidate();message.textContent='Selection expired. Review again.'}},p.expires_utc_ms-Date.now()+1)
   text('pcResult','Review the readers, then confirm in Windows.')
  })
 }
 const running=window.__TAURI__.event.listen('parallel-step',({payload:p})=>{
  if(!active||p?.run!==active.run||current!=='pc'||stopGeneration!==active.stop||!Number.isSafeInteger(p.slot)||
     !active.lines[p.slot]||!Number.isSafeInteger(p.elapsed_ms)||p.elapsed_ms<0)return
  const names={starting:'Starting',observed:'Read complete',unavailable:'Unavailable'}
  if(Object.hasOwn(names,p.stage)){
   active.lines[p.slot].textContent='Reader '+(p.slot+1)+' · '+names[p.stage]+' · '+p.elapsed_ms+' ms'
  }
 }).then(()=>true,()=>false)
 function run(){
  const p=pending
  if(locked||busy||!p||continueButton.disabled||!picker.open)return
  if(!matchesPlan(p)){invalidate();return}
  clearTimeout(expiry);pending=null
  return windowsTask('Awaiting Windows approval…',async(d,check)=>{
   try{
    const stream=await running
    check()
    if(!matchesPlan(p))throw Error('Reader approval expired or changed.')
    const lines=p.windows.map((w,i)=>make('div','Reader '+(i+1)+' · '+name(w)))
    if(stream){active={run:p.run,stop:stopGeneration,lines};message.replaceChildren(...lines)}
    const result=await invoke('parallel_run',{approval:p.approval})
    check()
    if(!valid(result,p))throw Error('No verified report was returned.')
    resetList('One-time selection used. Refresh to inspect again.')
    render(result.timeline,p)
    proof('Read Windows controls',result.anchor)
   }catch(e){
    if(current==='pc')resetList('No reader report accepted. Refresh windows to start again.')
    throw e
   }finally{active=null}
  })
 }
 function valid(r,p){
  const t=r?.timeline,a=r?.anchor,interval=n=>Number.isSafeInteger(n)&&n>=0&&n<=30000000
  if(!a||a.run!==p.run||a.v!==1||a.count!==p.windows.length+3||r.approval!==p.approval||
     !receiptFields(a)||
     t?.version!==1||!Array.isArray(t.lanes)||t.lanes.length!==p.windows.length)return false
  let overlap=0
  const scans=[]
  for(const [i,l] of t.lanes.entries()){
   if(l?.slot!==i)return false
   const s=l.scan
   if(s===null)continue
   if(!s||!interval(s.start_us)||!interval(s.end_us)||s.end_us<s.start_us||
      !Array.isArray(s.controls)||s.controls.length>64||!s.controls.every(c=>
       typeof c?.label==='string'&&typeof c.role==='string'&&typeof c.state==='string'&&
       /^[A-Za-z ]{1,48}$/.test(c.label)&&/^(Button|CheckBox|RadioButton|TabItem|Group|TreeItem|Edit)$/.test(c.role)&&
       /^(on|off|ready|empty|expanded|collapsed|unselected)$/.test(c.state))||
      !Array.isArray(s.markers)||s.markers.length>(p.overlay?6:0))return false
   let before=0
   const seen=new Set()
   for(const marker of s.markers){
    if(!marker||![marker.index,marker.x,marker.y,marker.elapsed_ms].every(Number.isSafeInteger)||
       !s.controls[marker.index]||seen.has(marker.index)||marker.elapsed_ms<before||marker.elapsed_ms>14500)return false
    seen.add(marker.index);before=marker.elapsed_ms
   }
   for(const prev of scans)overlap=Math.max(overlap,Math.min(prev.end_us,s.end_us)-Math.max(prev.start_us,s.start_us))
   scans.push(s)
  }
  return overlap===t.max_pair_overlap_us
 }
 function render(t,p){
  const elapsed=us=>us<1000?us+' µs':(us/1000).toLocaleString(undefined,{maximumFractionDigits:3})+' ms'
  const scans=t.lanes.filter(l=>l.scan),max=Math.max(1,...scans.map(l=>l.scan.end_us))
  const progress=scans.length+' of '+t.lanes.length+' windows read'
  const summary=t.max_pair_overlap_us?'Longest overlap between two scans · '+elapsed(t.max_pair_overlap_us):'No measured overlap between scans'
  report.hidden=false
  report.append(make('h3',progress),make('small',summary))
  text('pcResult',progress+' · Read only')
  const differences=new Map(),details=[]
  for(const {slot,scan:s} of t.lanes){
   const panel=make('details','','readerReport'),heading=make('summary')
   const label='Reader '+(slot+1)+' · '+name(p.windows[slot])
   const count=s?s.controls.length+' controls · '+elapsed(s.end_us-s.start_us):'Unavailable'
   heading.append(make('b',label),make('small',count))
   panel.append(heading)
   if(s){
    const bar=make('div','','readerTime'),span=make('i')
    span.style.marginLeft=(100*s.start_us/max)+'%';span.style.width=(100*(s.end_us-s.start_us)/max)+'%'
    span.style.backgroundColor=seatInk['agent'+(slot+1)];bar.append(span);bar.setAttribute('aria-hidden','true')
    heading.append(bar)
    panel.append(make('small','Scan '+elapsed(s.start_us)+' – '+elapsed(s.end_us)+
     (p.overlay?' · '+s.markers.length+' markers shown':'')))
    if(!s.controls.length)panel.append(make('p','No supported controls were visible to this reader.'))
    for(const [i,c] of s.controls.entries()){
     const row=make('div','','readerField')
     row.append(make('span',c.label),make('small',c.role+' · '+c.state))
     const mark=s.markers.find(m=>m.index===i)
     if(mark)row.append(make('small','Shown at '+mark.x+', '+mark.y+' after '+mark.elapsed_ms+' ms'))
     panel.append(row)
     const key=c.role+' · '+c.label.toLowerCase()
     if(!differences.has(key))differences.set(key,new Map())
     const seen=differences.get(key)
     seen.set(slot,seen.has(slot)?null:c.state)
    }
   }else panel.append(make('p','The app, target or reading could not be verified. Check that the window is visible.'))
   details.push(panel)
  }
  for(const [label,items] of differences){
   if(!Array.from(items.values()).includes(null)&&new Set(items.values()).size>1)
    report.append(make('p',label+' differs · '+Array.from(items,([i,v])=>'Reader '+(i+1)+' '+v).join(' · ')))
  }
  report.append(...details,make('small','Only visible, supported controls are listed. Empty results do not establish that a feature is absent.'))
  report.focus({preventScroll:true})
 }
 clear()
 return {clear,list,lock,open:()=>{if(!picker.hidden)picker.open=true}}
}
