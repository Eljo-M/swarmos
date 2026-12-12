// SPDX-License-Identifier: MIT
// Read-only projection of one foreground invocation. The owner checks its
// events and hands us presentation data. No IPC, persistent storage, extra
// polling, background captures or independent pointer animation.
'use strict'
{
 const panel=$('activityView'),toggle=$('activityToggle'),surface=$('activityDisplay'),list=$('activityList')
 const ink=['#70e1cb','#c3a1ff','#80c5ff','#ffb58b','#ff9fbe','#cbdd83','#ffce69']
 const titles={gallery:'Pictures',work:'Work',seats:'WSL editors'}
 const safe=s=>String(s??'').replace(/[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/gu,' ').slice(0,240)
 let owner=null,selected=null,presented=null,renderTicket=0,editors=null
 list.setAttribute('aria-label','Follow a task with the arrow keys, Home or End')
 surface.setAttribute('role','region')
 $('activityDetail').setAttribute('role','status')
 function fit(){
  if(panel.hidden)return
  const stop=$('cancel').getBoundingClientRect()
  const bottom=stop.height?Math.max(38,innerHeight-stop.top+8):38
  panel.style.bottom=bottom+'px'
  panel.style.maxHeight='max(110px, calc(100dvh - '+(bottom+(current==='chat'?60:140))+'px))'
 }
 window.addEventListener('resize',fit)
 function dropPreview(){
  // Dispose only the inspector mirror. The task view owns the source pixels.
  const node=surface.firstElementChild
  if(node instanceof HTMLCanvasElement)node.width=node.height=0
  if(node instanceof HTMLImageElement)node.removeAttribute('src')
  surface.replaceChildren();presented=null
  surface.hidden=$('activityZoom').hidden=true
  zoom(false)
 }
 function visibility(open,restore=true){
  panel.hidden=!open
  toggle.setAttribute('aria-expanded',String(open))
  if(open){
   fit();draw()
   selected?.button.focus({preventScroll:true})
   selected?.button.scrollIntoView({block:'nearest',inline:'nearest'})
  }else{
   dropPreview()
   list.replaceChildren();$('activityLog').replaceChildren()
   $('activityResult').hidden=$('activityDismiss').hidden=true
   text('activityTitle','Activity')
   for(const id of ['activityMessage','activityDetail','activityScope','activitySelected'])text(id,'')
   panel.classList.remove('clean');$('activityClean').setAttribute('aria-pressed','false')
   if(restore&&!toggle.hidden)toggle.focus({preventScroll:true})
  }
 }
 function release(kind){
  if(!owner||kind&&owner.kind!==kind)return
  owner.observer.disconnect()
  cancelAnimationFrame(renderTicket);renderTicket=0
  visibility(false,false)
  for(const row of owner.rows.values()){
   row.button.onclick=null
   row.locate=row.visual=null
  }
  owner.rows.clear()
  owner=selected=editors=null
  toggle.hidden=true;toggle.removeAttribute('title')
  $('activityPips').replaceChildren();text('activityBrief','')
 }
 toggle.onclick=()=>{if(owner)visibility(panel.hidden)}
 $('activityClose').onclick=()=>visibility(false)
 $('activityDismiss').onclick=()=>{
  if(!owner?.closed)return
  release()
  const target=current==='chat'?$('prompt'):document.querySelector('nav [aria-current="true"]')
  ;(target?.getClientRects().length?target:$('theme')).focus({preventScroll:true})
 }
 $('activityClean').onclick=()=>{
  const clean=panel.classList.toggle('clean')
  $('activityClean').setAttribute('aria-pressed',String(clean))
  if(clean)zoom(false)
 }
 function zoom(on){
  surface.classList.toggle('zoom',on)
  $('activityZoom').setAttribute('aria-pressed',String(on))
  text('activityZoom',on?'Fit':'Actual pixels')
  if(!on)surface.scrollTop=surface.scrollLeft=0
 }
 $('activityZoom').onclick=()=>{zoom(!surface.classList.contains('zoom'));surface.focus({preventScroll:true})}
 $('activityResult').onclick=()=>{
  if(!owner?.closed||busy||!selected?.locate)return
  visibility(false,false);selected.locate()
 }
 document.addEventListener('pointerdown',e=>{
  if(!panel.hidden&&!panel.contains(e.target)&&!toggle.contains(e.target))visibility(false,false)
 })
 document.addEventListener('keydown',e=>{
  if(!panel.hidden&&e.key==='Escape'&&$('stop').hidden&&!document.querySelector('dialog[open]'))visibility(false)
 })
 document.addEventListener('focusin',e=>{
  if(!panel.hidden&&!panel.contains(e.target)&&!toggle.contains(e.target))visibility(false,false)
 })
 function choose(row){
  if(panel.hidden||!owner||row.button.parentNode!==list)return
  selected=row;owner.follow?.(row.id);zoom(false);draw()
  row.button.scrollIntoView({block:'nearest',inline:'nearest'})
 }
 list.addEventListener('keydown',e=>{
  if(!owner||!selected)return
  const rows=[...owner.rows.values()],i=rows.indexOf(selected)
  const next={ArrowLeft:i-1,ArrowRight:i+1,ArrowUp:i-1,ArrowDown:i+1,Home:0,End:rows.length-1}[e.key]
  if(!Number.isInteger(next))return
  e.preventDefault()
  if(rows[next]){choose(rows[next]);selected.button.focus({preventScroll:true})}
 })
 function dirty(){
  if(!renderTicket)renderTicket=requestAnimationFrame(()=>{renderTicket=0;draw()})
 }
 function draw(){
  if(!owner)return
  const rows=[...owner.rows.values()]
  const count=rows.filter(row=>row.stage==='done').length
  const failure=rows.some(row=>row.stage==='attention')
  const active=rows.filter(row=>row.stage==='active').length
  const scope=owner.closed?'Last '+titles[owner.kind].toLowerCase():titles[owner.kind]
  const previews=rows.filter(row=>row.visual instanceof HTMLImageElement).length
  const stats=owner.summary||(active?active+' active':previews?previews+' preview'+(previews===1?'':'s'):count?count+' checked':'Waiting')
  const caption=stats+(failure?' · Check results':'')
  if($('activityBrief').textContent!==caption)text('activityBrief',caption)
  toggle.title=scope+' · '+caption
  toggle.hidden=!rows.length
  if(panel.hidden||!selected)return
  text('activityTitle',scope)
  for(const row of rows){
   if(!row.button.isConnected)list.append(row.button)
   row.button.tabIndex=row===selected?0:-1
   row.button.setAttribute('aria-pressed',String(row===selected))
  }
  const r=selected
  text('activitySelected','Following '+r.name)
  if($('activityDetail').textContent!==r.detail)text('activityDetail',r.detail)
  text('activityScope',r.scope)
  $('activityLog').replaceChildren(...r.history.map(item=>make('span',item)))
  $('activityResult').hidden=!owner.closed||!r.locate||!!busy
  $('activityDismiss').hidden=!owner.closed
  const message=owner.closed?failure?'Some results need review.':'Run ended. Review the results.':
    failure?'Check the affected task.':'Watch only · Esc stops the run'
  if($('activityMessage').textContent!==message)text('activityMessage',message)
  if(presented!==r.visual){
   dropPreview()
   presented=r.visual||null
   if(presented instanceof HTMLCanvasElement){
    const canvas=make('canvas')
    canvas.width=presented.width;canvas.height=presented.height
    canvas.setAttribute('aria-label',r.name+' · WSL capture')
    surface.append(canvas)
    mirror(presented)
   }else if(presented instanceof HTMLImageElement)surface.append(presented.cloneNode(false))
  }
  surface.hidden=$('activityZoom').hidden=!presented
 }
 function mirror(canvas){
  if(panel.hidden||document.hidden||presented!==canvas)return
  const layer=surface.firstElementChild
  if(layer instanceof HTMLCanvasElement)layer.getContext('2d')?.drawImage(canvas,0,0)
 }
 function start(kind,follow){
  release()
  const run={kind,follow,closed:false,rows:new Map(),stamp:stopGeneration,summary:'',view:current}
  owner=run
  // Navigation can also come from a command or code, without pointer or
  // keyboard events. Leave only the aggregate strip while an action is live.
  run.observer=new MutationObserver(changes=>{
   if(owner!==run)return
   if(changes.some(change=>change.target===$('workDelivery')&&$('workDelivery').hidden)){
    release();return
   }
   if(changes.some(change=>change.target===document.body&&change.oldValue!==document.body.dataset.view)){
    if(run.closed)release()
    else visibility(false,false)
   }
  })
  run.observer.observe(document.body,{attributeFilter:['data-view'],attributeOldValue:true})
  if(kind==='work'&&!$('workDelivery').hidden)run.observer.observe($('workDelivery'),{attributeFilter:['hidden']})
  function update(id,data){
   if(owner!==run||run.closed||run.stamp!==stopGeneration)return
   let r=run.rows.get(id)
   if(!r){
    const button=make('button'),person=make('span','','activityPerson')
    button.onclick=()=>choose(r)
    const name=make('b'),body=make('span'),sub=make('small'),state=make('span'),pip=make('i')
    const tone=data.color||ink[run.rows.size%ink.length]
    for(const node of [button,pip])node.style.setProperty('--tone',tone)
    $('activityPips').append(pip)
    name.textContent=safe(data.name)
    body.append(name,sub);person.append(make('i'),body);button.append(person,state)
    r={id,name:name.textContent,button,pip,sub,state,history:[]}
    run.rows.set(id,r)
    if(!selected)selected=r
   }
   r.stage=data.stage
   r.button.dataset.stage=r.pip.dataset.stage=data.stage
   r.sub.textContent=safe(data.sub);r.state.textContent=safe(data.label)
   r.detail=safe(data.detail);r.scope=safe(data.scope)
   r.visual=data.visual||null;r.locate=data.locate
   if(data.history&&r.history.at(-1)!==data.history)r.history=[...r.history.slice(-4),safe(data.history)]
   dirty()
  }
  function finish(summary){
   if(owner!==run||run.stamp!==stopGeneration||run.closed)return
   run.closed=true;run.summary=summary
   if(!run.rows.size||current!==run.view)release()
   else dirty()
  }
  return {update,finish}
 }
 function gallery(){
  const session=start('gallery')
  const latest=new Map()
  const labels={search:'Searching',target:'Selecting',selected:'Selected',fetch:'Fetching',retry:'Retrying',ready:'Preview',failed:'Unavailable'}
  return {
   step(row,stage){
    if(row.worker<0||!Object.hasOwn(labels,stage)||row.slot<latest.get(row.worker))return
    latest.set(row.worker,row.slot)
    const visual=stage==='ready'?row.body.querySelector('img'):null
    session.update(row.worker,{name:'Agent '+(row.worker+1),color:row.color,sub:'Picture '+(row.slot+1),label:labels[stage],
     history:labels[stage],stage:stage==='failed'?'attention':stage==='ready'||stage==='selected'?'waiting':'active',
     detail:'Picture '+(row.slot+1)+' · '+labels[stage],visual,
     scope:visual?'Waiting for the final save record.':stage==='selected'?'Waiting for the worker to confirm.':'Wikimedia Commons · Approved search'})
   },
   finish(rows,photos){
    const workers=new Set(rows.filter(row=>row.worker>=0).map(row=>row.worker))
    for(const worker of workers){
     const own=rows.filter(row=>row.worker===worker)
     const saved=own.filter(row=>photos.some(p=>p.slot===row.slot))
     const row=saved.at(-1)||own.at(-1)
     const visual=saved.length?row.body.querySelector('img'):null,full=saved.length===own.length
     session.update(worker,{name:'Agent '+(worker+1),sub:saved.length+' of '+own.length+' saved',label:full?'Saved':'Partial',
      stage:full?'done':'attention',history:full?'Saved':'Partial',visual,
      detail:visual?'Picture '+(row.slot+1)+' · '+visual.alt:'No confirmed image',
      scope:visual?'Review the image, source and license in Chat.':'No saved picture available.',
      locate:visual?()=>{tab('chat');row.card.scrollIntoView({block:'center'});row.body.querySelector('.photoImage')?.focus({preventScroll:true})}:null})
    }
    session.finish(photos.length+' of '+rows.length+' saved')
   }
  }
 }
 function work(lanes,tools,show){
  const session=start('work',show)
  const labels={waiting:'Waiting',working:'Working',verified:'Checking',failed:'Failed',blocked:'Blocked'}
  function paint(i,stage,product){
   const lane=lanes[i],j=lane.job,external=j.tool==='mcp'
   const issue=['failed','blocked'].includes(stage)
   const status=product?(external?'Response':'Checked'):labels[stage]
   const detail=product?product.file:issue?stage==='blocked'?'Prerequisite did not finish.':'No checked output.':
    stage==='waiting'?(j.after==null?'Waiting to start.':'Waiting for task '+(j.after+1)+'.'):
    stage==='verified'?'Checking the final run record.':external?'Connected tool in progress.':'Creating '+lane.path
   const scope=external?'A tool response alone cannot confirm an external change.':
     product?'File integrity checked. Review the contents in Work.':'No output confirmed yet.'
   session.update(i,{name:(i+1)+' · '+j.role,sub:tools[j.tool][0],stage:issue?'attention':product?'done':stage==='working'?'active':'waiting',
    label:status,history:status,detail,scope,locate:product?()=>{tab('work');show(i);lane.button.focus()}:null})
  }
  lanes.forEach((_,i)=>paint(i,'waiting'))
  return {step:(i,stage)=>paint(i,stage),finish(results){
   lanes.forEach((l,i)=>{
    const result=results.find(r=>r.slot===i)
    paint(i,result?'verified':l.stage==='blocked'?'blocked':'failed',result)
   })
   session.finish(results.length+' of '+lanes.length+' checked')
  }}
 }
 function frame(c){
  if(!editors||owner?.kind!=='seats'||cards.get(c.role)!==c)return
  if(owner.closed){mirror(c.canvas);return}
  if(c.activitySeq!==c.last){
   c.activitySeq=c.last
   editors.update(c.role,{name:roles[c.role],color:seatInk[c.role],sub:'WSL · X11',label:'Frame '+(c.last+1),stage:'active',
    detail:'Frame '+(c.last+1)+' · '+c.frame.op,history:c.frame.op,visual:c.canvas,scope:'Latest editor capture · Read only'})
  }
  mirror(c.canvas)
 }
 function finishSeats(summaries){
  if(!editors||owner?.kind!=='seats')return
  for(const r of summaries){
   const c=cards.get(r.role)
   editors.update(r.role,{name:roles[r.role],color:seatInk[r.role],sub:'WSL · X11',label:'Saved',stage:'done',
    detail:r.count+' frames · '+r.anchor.count+' signed records',scope:'Last editor capture · Read saved text in Computers.',
    history:'Saved',visual:c.canvas,locate:()=>{
     tab('seats')
     if(c.card.hidden){
      focused=''
      for(const item of cards.values()){item.card.hidden=false;item.card.querySelector('button').textContent='Focus'}
     }
     c.card.scrollIntoView({block:'center'});c.card.querySelector('button').focus()
    }})
  }
  editors.finish(summaries.length+' editors saved')
 }
 window.swarmActivity={release,gallery,work,frame,finishSeats,
  selectWork(slot){
   if(owner?.kind!=='work')return
   const row=owner.rows.get(slot)
   if(row&&selected!==row){selected=row;dirty()}
  },
  startSeats(){editors=start('seats')},
  settle(){if(owner&&!owner.closed)release();else if(owner){fit();dirty()}}
 }
}
