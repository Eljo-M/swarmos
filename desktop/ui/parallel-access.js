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
 let rows=[],selected=[],pending=null,locked=true,expiry,active=null,reviewGeneration=-1,display=null
 const color=slot=>seatInk['agent'+(slot+1)]
 const matchesDisplay=(a,b)=>a&&b&&['id','x','y','width','height','primary','dpi'].every(k=>a[k]===b[k])
 function scope(d){
  const number=displays.findIndex(item=>matchesDisplay(item,d))
  return (number>=0?'Display '+(number+1)+' · ':'')+d.width+' × '+d.height+' work area'
 }
 function reader(w,i){
  const label=make('div','','readerIdentity'),key=make('i')
  key.style.backgroundColor=color(i)
  key.setAttribute('aria-hidden','true')
  label.append(key,make('span','Reader '+(i+1)+' · '+name(w)))
  return label
 }
 const arrangement=window.bindWindowLayout?.({picker,report,selection:()=>selected,windowsTask,resetList,proof,name,sameWindow,selectedScreen})
 const grid=window.bindGridCompare?.({picker,report,selection:()=>selected,windowsTask,resetList,proof,name,sameWindow,selectedScreen})
 function invalidate(){
  arrangement?.invalidate()
  grid?.invalidate()
  clearTimeout(expiry);pending=display=null;card.hidden=true;card.replaceChildren()
  message.textContent='';lock(locked)
 }
 function clear(){
  grid?.reset()
  rows=[];selected=[];active=null;overlay.checked=false
  choices.replaceChildren();picker.open=false;picker.hidden=true
  report.replaceChildren();report.hidden=true;invalidate()
 }
 function lock(wait){
  locked=wait
  arrangement?.lock(wait||!!pending)
  grid?.lock(wait||!!pending)
  for(const row of rows)row.input.disabled=locked||!row.input.checked&&selected.length>=4
  overlay.disabled=locked;review.disabled=locked||selected.length<2
  review.hidden=!!pending;continueButton.hidden=!pending
  continueButton.disabled=locked||!pending||Date.now()>=pending.expires_utc_ms
  footer.hidden=!!active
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
  return reviewGeneration===stopGeneration&&matchesDisplay(display,selectedScreen())&&p?.overlay===overlay.checked&&/^[\da-f]{32}$/.test(p.run)&&/^[\da-f]{64}$/.test(p.approval)&&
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
   display={...d}
   if(!matchesPlan(p))throw Error('Window selection changed. Refresh and try again.')
   card.hidden=false
   card.append(make('b','Review one read-only pass'),make('small',scope(d)))
   p.windows.forEach((w,i)=>card.append(reader(w,i)))
   card.append(make('small','Check each window yourself. A signed runtime can host an unverified program.'))
   card.append(make('p','Save supported control names, states and scan times on this PC.'+
    (p.overlay?' Show and record up to six markers per window.':' No on-screen markers or recorded positions.')+' No clicks or typing.'))
   pending=p;lock(locked)
   expiry=setTimeout(()=>{if(pending===p){invalidate();message.textContent='Selection expired. Review again.'}},p.expires_utc_ms-Date.now()+1)
   text('pcResult','Review the readers, then confirm in Windows.')
   card.scrollIntoView({block:'nearest'})
  })
 }
 function dashboard(p,d,stream){
  const title=make('b','Waiting for Windows approval'),bar=make('div','','readerLiveHead')
  const session={run:p.run,stop:stopGeneration,d,title}
  card.replaceChildren(bar,make('small',scope(d)+' · Read only'))
  bar.append(title)
  footer.hidden=true
  session.lines=p.windows.map((w,i)=>{
   const row=reader(w,i),label=make('small','Waiting')
   row.setAttribute('role','status');row.setAttribute('aria-atomic','true')
   row.append(label);card.append(row)
   return {label,at:-1,finished:false}
  })
  card.append(make('p',stream?'Times start when readers launch after approval. Check the final report for results.':'Progress unavailable. Wait for the checked report.'))
  title.setAttribute('role','status')
  card.scrollIntoView({block:'start'})
  return session
 }
 const running=window.__TAURI__.event.listen('parallel-step',({payload:p})=>{
  if(!active||p?.run!==active.run||current!=='pc'||stopGeneration!==active.stop||!Number.isSafeInteger(p.slot)||
     !active.lines[p.slot]||!Number.isSafeInteger(p.elapsed_ms)||p.elapsed_ms<0||!matchesDisplay(active.d,selectedScreen()))return
  const names={starting:'Starting',observed:'Read returned',unavailable:'Unavailable'}
  const row=active.lines[p.slot]
  if(typeof p.stage!=='string'||!Object.hasOwn(names,p.stage)||row.finished||p.elapsed_ms<row.at||
     p.stage==='starting'&&row.at!==-1)return
  row.at=p.elapsed_ms;row.finished=p.stage!=='starting'
  row.label.textContent=names[p.stage]+' · +'+row.at+' ms'
  const total=active.lines.length,returned=active.lines.filter(line=>line.finished).length
  active.title.textContent=!returned?'Reading controls · '+total+' readers':
   returned===total?'Checking the report…':returned+' of '+total+' readers returned'
  text('pcResult',active.title.textContent+' · Read only')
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
    active=dashboard(p,d,stream)
    const result=await invoke('parallel_run',{approval:p.approval})
    check()
    if(!valid(result,p,d))throw Error('No verified report was returned.')
    resetList('One-time selection used. Refresh to inspect again.')
    proof('Read Windows controls',result.anchor)
    render(result.timeline,p,d)
   }catch(e){
    if(current==='pc')resetList('No reader report accepted. Refresh windows to start again.')
    throw e
   }finally{active=null;footer.hidden=false}
  })
 }
 function valid(r,p,d){
  const t=r?.timeline,a=r?.anchor,interval=n=>Number.isSafeInteger(n)&&n>=0&&n<=30000000
  if(!matchesDisplay(d,display)||![d.x,d.y,d.width,d.height].every(Number.isSafeInteger)||d.width<1||d.height<1)return false
  if(!a||a.run!==p.run||a.v!==1||a.count!==p.windows.length+3||r.approval!==p.approval||
     !receiptFields(a)||
     t?.version!==1||!Array.isArray(t.lanes)||t.lanes.length!==p.windows.length)return false
  let overlap=0
  const scans=[]
  for(const [i,l] of t.lanes.entries()){
   if(l?.slot!==i)return false
   const s=l.scan
   if(s===null)continue
   if(!s||!interval(s.start_us)||!interval(s.end_us)||s.end_us<s.start_us||s.end_us-s.start_us>14500000||
      !Array.isArray(s.controls)||s.controls.length>64||!s.controls.every(c=>
       typeof c?.label==='string'&&typeof c.role==='string'&&typeof c.state==='string'&&
       /^[A-Za-z ]{1,48}$/.test(c.label)&&/^(Button|CheckBox|RadioButton|TabItem|Group|TreeItem|Edit)$/.test(c.role)&&
       /^(on|off|ready|empty|expanded|collapsed|unselected)$/.test(c.state))||
      !Array.isArray(s.markers)||s.markers.length>(p.overlay?6:0))return false
   // Signed scan endpoints are separately rounded to microseconds.
   let before=Math.max(0,Math.floor((s.end_us-s.start_us-1)/1000))
   const seen=new Set()
   for(const marker of s.markers){
    if(!marker||![marker.index,marker.x,marker.y,marker.elapsed_ms].every(Number.isSafeInteger)||
       marker.x<d.x||marker.x>=d.x+d.width||marker.y<d.y||marker.y>=d.y+d.height||
       !s.controls[marker.index]||seen.has(marker.index)||marker.elapsed_ms<before||marker.elapsed_ms>14500)return false
    seen.add(marker.index);before=marker.elapsed_ms
   }
   for(const prev of scans)overlap=Math.max(overlap,Math.min(prev.end_us,s.end_us)-Math.max(prev.start_us,s.start_us))
   scans.push(s)
  }
  return overlap===t.max_pair_overlap_us
 }
 // Point samples only. Scan timing and marker presentation have different
 // clocks, so do not animate, connect or sort points across readers.
 function mapMarkers(t,p,d){
  const points=[]
  for(const {slot,scan} of t.lanes){
   if(!scan)continue
   for(const [i,m] of scan.markers.entries())points.push({slot,m,target:scan.controls[m.index],i})
  }
  if(!points.length){report.append(make('p','No on-screen marker positions were confirmed.'));return}
  const panel=make('div','','readerMap'),frame=make('div','','readerBounds')
  const board=make('div','','readerBoard'),key=make('div','','readerKey'),detail=make('div','','readerSelected')
  board.style.aspectRatio=d.width+' / '+d.height
  board.style.width='min(100%, calc(var(--reader-map-height,172px) * '+d.width/d.height+'))'
  board.setAttribute('aria-hidden','true')
  frame.append(board)
  const column=make('div','','readerNotes')
  detail.setAttribute('role','status');detail.setAttribute('aria-atomic','true')
  column.append(make('b','Recorded markers'),make('small','Display positions only · No clicks. Each reader has its own clock.'),key,detail)
  panel.append(frame,column);report.append(panel)
  let slot=-1,selection=null
  for(const row of points){
   const {m,target,i}=row
   const mark=make('i')
   mark.style.left=((m.x-d.x)*100/d.width)+'%'
   mark.style.top=((m.y-d.y)*100/d.height)+'%'
   mark.style.backgroundColor=color(row.slot)
   board.append(mark);row.mark=mark
   if(slot!==row.slot){
    slot=row.slot
    selection=make('div','','readerStops')
    const dot=make('i')
    dot.style.backgroundColor=color(slot);dot.setAttribute('aria-hidden','true')
    selection.append(dot,make('span','Reader '+(slot+1)))
    key.append(selection)
   }
   const b=addButton(selection,String(i+1),()=>show(row))
   b.title='Reader '+(slot+1)+' · '+name(p.windows[slot])+' · '+target.label
   b.setAttribute('aria-label',b.title+' · Marker '+(i+1)+' at '+m.elapsed_ms+' ms')
   b.onkeydown=e=>{
    if(e.ctrlKey||e.shiftKey||e.altKey||e.metaKey)return
    const n=points.indexOf(row),index={ArrowLeft:n-1,ArrowRight:n+1,Home:0,End:points.length-1}[e.key]
    if(!Number.isInteger(index))return
    e.preventDefault()
    if(points[index]){show(points[index]);points[index].button.focus()}
   }
   row.button=b
  }
  function show(current){
   for(const {button,mark} of points){
    const on=button===current.button
    button.tabIndex=on?0:-1
    button.setAttribute('aria-pressed',String(on))
    mark.className=on?'readerPin':''
   }
   const {m,target,slot}=current
   detail.replaceChildren(make('b','Reader '+(slot+1)+' · '+name(p.windows[slot])),
    make('span',target.label+' · '+target.role+' · '+target.state),
    make('small','('+m.x+', '+m.y+') px · +'+m.elapsed_ms+' ms from scan start'))
  }
  show(points[0])
 }
 function render(t,p,d){
  const elapsed=us=>us<1000?us+' µs':(us/1000).toLocaleString(undefined,{maximumFractionDigits:3})+' ms'
  const scans=t.lanes.filter(l=>l.scan),max=Math.max(1,...scans.map(l=>l.scan.end_us))
  const progress=scans.length+' of '+t.lanes.length+' windows read'
  const summary=t.max_pair_overlap_us?'Longest overlap between two scans · '+elapsed(t.max_pair_overlap_us):'No measured overlap between scans'
  report.hidden=false
  report.append(make('h3',progress),make('small','Verified read-only report · '+scope(d)),make('p',summary))
  if(p.overlay)mapMarkers(t,p,d)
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
  report.focus({preventScroll:true});report.scrollIntoView({block:'start'})
 }
 clear()
 return {clear,list,lock,open:()=>{if(!picker.hidden)picker.open=true}}
}
