// SPDX-License-Identifier: MIT
// Works with two selected opaque access-list IDs. Metadata and actual
// numeric comparison require separate decisions in Windows.
'use strict'
window.bindGridCompare=({picker,report,selection,windowsTask,resetList,proof,name,sameWindow,selectedScreen})=>{
 const integer=(n,min,max)=>Number.isSafeInteger(n)&&n>=min&&n<=max
 const hex=(s,n)=>typeof s==='string'&&s.length===n&&/^[0-9a-f]+$/.test(s)
 const receipt=(a,count)=>a?.v===1&&hex(a.run,32)&&a.count===count&&receiptFields(a)
 const alive=ms=>Number.isSafeInteger(ms)&&ms>Date.now()&&ms<=Date.now()+60000
 const sameDisplay=(a,b)=>a&&b&&['id','x','y','width','height','primary','dpi'].every(k=>a[k]===b[k])
 const boxOK=(b,d)=>Array.isArray(b)&&b.length===4&&b.every(Number.isSafeInteger)&&
  b[0]>=d.x&&b[1]>=d.y&&b[2]>0&&b[3]>0&&b[0]+b[2]<=d.x+d.width&&b[1]+b[3]<=d.y+d.height
 const overlaps=([x,y,w,h],[u,v,a,b])=>x<u+a&&u<x+w&&y<v+b&&v<y+h
 const exact=(region,request)=>['window','label','row','column'].every(k=>region?.[k]===request[k])
 const delay=us=>us<1000?us+' µs':us/1000+' ms'
 const countLabel=n=>n===1?'1 pair':n+' pairs'
 const pairRow=(r,n)=>'Column '+r.column+' · '+(n===1?'Row '+r.row:'Rows '+r.row+'–'+(r.row+n-1))
 const names=['Left','Right']
 function checkedPreview(p,r,d){
  return hex(p?.run,32)&&hex(p.approval,64)&&receipt(p.anchor,2)&&p.anchor.run!==p.run&&alive(p.expires_utc_ms)&&
   p.rows===r.rows&&p.overlay===r.overlay&&Array.isArray(p.regions)&&p.regions.length===2&&
   [d.x,d.y,d.width,d.height].every(Number.isSafeInteger)&&d.width>0&&d.height>0&&
   p.regions.every((v,i)=>exact(v,i?r.right:r.left)&&boxOK(v.box,d))&&
   !overlaps(p.regions[0].box,p.regions[1].box)
 }
 function checkedResult(r,p){
  if(!receipt(r?.anchor,4)||r.anchor.run!==p.run||r.anchor.public_key!==p.anchor.public_key||
     r.rows!==p.rows||!Array.isArray(r.differences)||r.differences.length>p.rows||
     !r.differences.every((n,i,a)=>integer(n,1,p.rows)&&(!i||n>a[i-1]))||
     r.equal!==(r.differences.length===0)||typeof r.delta_minor!=='string'||
     !/^(?:0|-?[1-9]\d{0,12})$/.test(r.delta_minor)||r.equal&&r.delta_minor!=='0'||
     (r.differences.length===1&&r.delta_minor==='0')||
     Math.abs(Number(r.delta_minor))>r.differences.length*199999999998||!Array.isArray(r.lanes)||r.lanes.length!==2)return false
  for(const [i,l] of r.lanes.entries()){
   if(l?.slot!==i||!integer(l.start_us,0,30000000)||!integer(l.end_us,l.start_us,30000000)||
      l.end_us-l.start_us>14500000||!Array.isArray(l.marked)||l.marked.length>(p.overlay?Math.min(6,p.rows):0))return false
   const [x,y,w,h]=p.regions[i].box
   let last=0,time=Math.max(0,Math.floor((l.end_us-l.start_us-1)/1000))
   for(const m of l.marked){
    if(!integer(m?.offset,last+1,p.rows)||!integer(m.x,x,x+w-1)||!integer(m.y,y,y+h-1)||
       !integer(m.elapsed_ms,time,14500))return false
    last=m.offset;time=m.elapsed_ms
   }
  }
  const [a,b]=r.lanes
  return Math.min(a.start_us,b.start_us)===0&&
   r.overlap_us===Math.max(0,Math.min(a.end_us,b.end_us)-Math.max(a.start_us,b.start_us))
 }
 const put=(root,tag,text='',cls='',id='')=>{
  const e=make(tag,text,cls);if(id)e.id=id;root.append(e);return e
 }
 const section=put(picker,'details','','gridCompare','gridCompare')
 put(section,'summary','Compare numeric columns')
 const choose=put(section,'p')
 put(section,'p','Choose two separate apps with visible, non-overlapping grids. Windows must expose a DataGrid or Table with readable values. No scrolling, typing or clicks.')
 const form=put(section,'div','','gridForm')
 function field(box,caption,max,key){
  const wrap=put(box,'label')
  put(wrap,'span',caption)
  const input=put(wrap,'input')
  input.setAttribute('aria-label',key+' '+caption)
  input.autocomplete='off'
  if(max){
   input.type='number';input.min=1;input.max=max;input.step=1;input.value='1'
  }else{
   input.maxLength=48;input.placeholder='Exact grid name';input.spellcheck=false
  }
  return input
 }
 const inputs=names.map((key,i)=>{
  const group=put(form,'div','','gridColumn')
  const title=put(group,'b')
  const label=field(group,'Grid label',0,key)
  const pair=put(group,'div','','gridNumbers')
  return {title,label,row:field(pair,'First row',100000,key),column:field(pair,'Column',512,key)}
 })
 const options=put(form,'div','','gridOptions')
 const rows=field(options,'Pairs',12,'Number of')
 const flag=put(options,'label','','gridToggle'),markers=put(flag,'input')
 markers.type='checkbox'
 put(flag,'span','Show and record read markers')
 const help=put(form,'details')
 put(help,'summary','Which labels and numbers work?')
 put(help,'p','Labels are case sensitive. Use English letters and single spaces. Row and column numbers start at 1 in Windows accessibility data and may differ from sheet addresses.')
 put(help,'p','Use plain whole numbers or two decimal places with a period. No grouping, currency signs or leading zeros. Values can be negative. Both ranges must remain fully visible.')
 const hint=put(section,'p','','gridHint','gridHint')
 hint.setAttribute('role','status')
 const review=addButton(section,'Review regions…',preview)
 review.id='gridReview'
 const output=make('section','','gridOutput')
 output.id='gridOutput';output.tabIndex=-1;output.hidden=true;output.setAttribute('aria-label','Numeric comparison result')
 report.after(output)
 const dialog=put(document.body,'dialog','','gridDialog','gridDialog')
 dialog.setAttribute('aria-labelledby','gridTitle')
 const header=put(dialog,'div','','gridHead')
 put(header,'h2','Check both regions','','gridTitle')
 const cancel=addButton(header,'Cancel',()=>invalidate())
 const details=put(dialog,'div')
 const footer=put(dialog,'div','','gridHead')
 const deadline=put(footer,'small')
 const submit=addButton(footer,'Compare in Windows…',commit,'primary')
 submit.id='gridContinue'
 let pending=null,timer,locked=true,version=0,binding=''
 const matches=windows=>selection().length===2&&windows.every((w,i)=>sameWindow(w,selection()[i]))
 function lock(wait){
  locked=wait
  const pair=selection(),ready=pair.length===2
  const next=JSON.stringify(pair.map(w=>w.id))
  if(binding!==next){
   binding=next
   for(const input of inputs){input.label.value='';input.row.value=input.column.value='1'}
   rows.value='1';markers.checked=false
  }
  choose.textContent=ready?'Selection order sets left and right. First, Windows checks the regions without reading cell values.':
   'Choose exactly two windows above, left first and right second.'
  review.disabled=wait||!ready||!!pending
  form.hidden=review.hidden=!ready
  inputs.forEach((f,i)=>f.title.textContent=ready?names[i]+' · '+name(pair[i]):'')
  for(const el of form.querySelectorAll('input'))el.disabled=wait||!!pending
  submit.disabled=wait||!pending||pending.stop!==stopGeneration||!alive(pending.preview.expires_utc_ms)
 }
 function invalidate(){
  version++;clearTimeout(timer);pending=null
  if(dialog.open)dialog.close()
  details.replaceChildren();hint.textContent=''
  lock(locked)
 }
 function reset(){
  invalidate();section.open=false
  output.hidden=true;output.replaceChildren()
 }
 for(const input of form.querySelectorAll('input'))input.oninput=invalidate
 dialog.oncancel=e=>{e.preventDefault();invalidate()}
 dialog.onclose=()=>{if(!busy&&current==='pc'&&picker.open&&section.open)review.focus({preventScroll:true})}
 function request(){
  const fields=inputs.map((f,i)=>({window:selection()[i]?.id,label:f.label.value,row:f.row.valueAsNumber,column:f.column.valueAsNumber}))
  return {left:fields[0],right:fields[1],rows:rows.valueAsNumber,overlay:markers.checked}
 }
 function warn(el,msg){hint.textContent=msg;el.focus()}
 function preview(){
  if(busy||locked||pending||selection().length!==2)return
  invalidate()
  const r=request(),windows=selection().map(w=>({...w}))
  if(windows[0].id===windows[1].id)return
  if(!integer(r.rows,1,12))return warn(rows,'Compare 1–12 pairs at a time.')
  for(const [i,v] of [r.left,r.right].entries()){
   const f=inputs[i]
   if(v.label.length>48||!/^[A-Za-z]+(?: [A-Za-z]+)*$/.test(v.label))return warn(f.label,'Enter the exact grid label. Use English letters and single spaces.')
   if(!integer(v.row,1,100001-r.rows))return warn(f.row,'Choose a starting row that keeps the range within rows 1–100000.')
   if(!integer(v.column,1,512))return warn(f.column,'Choose a column from 1 to 512.')
  }
  const seq=version,stop=stopGeneration
  const fresh=()=>version===seq&&stopGeneration===stop&&matches(windows)&&JSON.stringify(request())===JSON.stringify(r)
  return windowsTask('Checking grid regions…',async(d,check)=>{
   try{
    check()
    if(!fresh())return
    const p=await invoke('grid_preview',r)
    check()
    if(!fresh()||!checkedPreview(p,r,d))throw Error()
    proof('Grid regions · Metadata',p.anchor)
    pending={preview:p,windows,d:{...d},stop,fresh}
    draw(pending,details)
    put(details,'p','After you confirm in Windows, two readers check the numbers twice. The report saves differing positions, the net difference and read times.'+
      (p.overlay?' It may include marker positions.':' Markers are off.'))
    put(details,'p','Keep both regions visible and still. Only compare non-sensitive values. Esc stops pending work.')
    deadline.textContent='Review expires at '+new Date(p.expires_utc_ms).toLocaleTimeString()
    submit.textContent='Compare '+countLabel(r.rows)+'…'
    timer=setTimeout(()=>{
     if(pending?.preview===p){invalidate();hint.textContent='Review expired. Check both regions again.'}
    },p.expires_utc_ms-Date.now()+1)
    text('pcResult','Regions checked · No comparison yet')
    dialog.showModal();dialog.scrollTop=0;cancel.focus()
   }catch{
    invalidate()
    hint.textContent='Could not check both regions. Confirm the exact grid names, indices and visibility in different apps.'
    text('pcResult','No confirmed grid review')
   }
  })
 }
 function draw({preview:p,windows,d},container,lanes){
  const layout=put(container,'div','','gridScope')
  const stage=put(layout,'div','','gridStage')
  stage.style.aspectRatio=d.width+' / '+d.height
  stage.style.width='min(100%, '+(180*d.width/d.height)+'px)'
  stage.setAttribute('aria-hidden','true')
  const list=put(layout,'div','','gridNames')
  for(const [i,r] of p.regions.entries()){
   const [x,y,w,h]=r.box
   const ink='var(--gridInk'+i+', '+seatInk['agent'+(i+1)]+')'
   const rect=put(stage,'span','','gridRect')
   rect.style.outlineColor=ink
   Object.assign(rect.style,{left:100*(x-d.x)/d.width+'%',top:100*(y-d.y)/d.height+'%',width:100*w/d.width+'%',height:100*h/d.height+'%'})
   const part=put(list,'div','','gridScopeName')
   const label=put(part,'b',names[i]+' · '+name(windows[i]))
   label.style.borderColor=ink
   put(part,'span',r.label+' · '+pairRow(r,p.rows))
   put(part,'small',w+' × '+h+' at ('+x+', '+y+') px')
   if(lanes){
    const l=lanes[i]
    put(part,'small','Reader '+(i+1)+' · '+delay(l.end_us-l.start_us)+(p.overlay?' · '+l.marked.length+(l.marked.length===1?' marker':' markers'):''))
    for(const m of l.marked){
     const dot=put(stage,'i')
     dot.style.backgroundColor=ink
     dot.style.left=100*(m.x-d.x)/d.width+'%';dot.style.top=100*(m.y-d.y)/d.height+'%'
    }
   }
  }
  put(container,'small','Selected regions on the '+d.width+' × '+d.height+' work area. The diagram shows coordinates only.')
 }
 function commit(){
  const state=pending
  if(!state||busy||locked||submit.disabled||!dialog.open)return
  const {preview:p,d,stop,fresh}=state
  if(!fresh()||!sameDisplay(selectedScreen(),d)||!alive(p.expires_utc_ms)){
   invalidate();hint.textContent='Selection changed or expired. Review the regions again.';return
  }
  clearTimeout(timer);pending=null;dialog.close();details.replaceChildren()
  return windowsTask('Awaiting Windows approval for two readers…',async(display,check)=>{
   let report
   try{
    if(!fresh()||!sameDisplay(display,d)||!alive(p.expires_utc_ms))return
    const r=await invoke('grid_compare',{approval:p.approval})
    check()
    if(fresh()&&checkedResult(r,p))report=r
   }catch{/* Never render partial results or native exception details. */}
   finally{
    if(current==='pc')resetList('Refresh windows for another comparison.')
   }
   if(!report||stopGeneration!==stop||current!=='pc'){
    text('pcResult','No verified comparison. Refresh and check both windows again.');return
   }
   proof('Compare visible numbers',report.anchor)
   render(state,report)
  })
 }
 function render(state,r){
  const p=state.preview,summary=r.rows===1?(r.equal?'The values match':'The values differ'):r.equal?'All '+countLabel(r.rows)+' match':
   r.differences.length+' of '+countLabel(r.rows)+(r.differences.length===1?' differs':' differ')
  const cents=r.delta_minor.replace('-','').padStart(3,'0')
  const delta=(r.delta_minor[0]==='-'?'−':'')+cents.slice(0,-2)+'.'+cents.slice(-2)
  output.hidden=false;output.replaceChildren()
  put(output,'h3',summary)
  put(output,'p','Left total minus right total · '+delta+(r.overlap_us?' · Measured read overlap '+delay(r.overlap_us):' · No measured read overlap'))
  if(!r.equal){
   const list=put(output,'div','','gridDifferences')
   for(const n of r.differences){
    put(list,'span','Pair '+n+' · Left row '+(p.regions[0].row+n-1)+' · Right row '+(p.regions[1].row+n-1))
   }
  }
  draw(state,output,r.lanes)
  if(r.lanes.some(l=>l.marked.length)){
   const marks=put(output,'details','','gridPositions')
   put(marks,'summary','Recorded marker positions')
   put(marks,'p','Times are relative to each reader’s start. Markers appear after the read and do not represent clicks.')
   for(const l of r.lanes)for(const m of l.marked)
    put(marks,'div','Reader '+(l.slot+1)+' · Pair '+m.offset+' · ('+m.x+', '+m.y+') px · +'+m.elapsed_ms+' ms')
  }
  put(output,'p','The readers checked each region separately. The report excludes individual values.')
  text('pcResult',summary+' · Read only')
  output.focus({preventScroll:true});output.scrollIntoView({block:'start'})
 }
 return {lock,invalidate,reset}
}
