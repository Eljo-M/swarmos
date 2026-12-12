// SPDX-License-Identifier: MIT
// Each pointer is a real participant in the dispatch loop. Only a native
// single-use target ticket starts a path, and only selection releases a fetch.
'use strict'
{
 const tones=['#70e1cb','#c3a1ff','#80c5ff','#ffb58b','#ff9fbe','#cbdd83','#ffce69','#a4aaff','#70dfec','#ceae92','#baebaf','#ffa39b']
 const phases={search:'Searching',target:'Selecting',fetch:'Fetching',retry:'Trying another source',ready:'Preview ready',failed:'Unavailable'}
 const plain=s=>typeof s==='string'?s.replace(/[\u0000-\u001f\u007f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�'):''
 const photoOK=(p,slot)=>p?.slot===slot&&typeof p.preview==='string'&&p.preview.startsWith('data:image/jpeg;base64,')&&
  Number.isSafeInteger(p.width)&&p.width>0&&Number.isSafeInteger(p.height)&&p.height>0&&typeof p.title==='string'&&
  typeof p.file==='string'&&/^[0-9a-f]{64}$/i.test(p.hash)&&typeof p.source==='string'
 const shot=(p,title)=>{
  const img=make('img')
  img.alt=plain(title||p.title);img.decoding='async';img.src=p.preview
  return img
 }
 function preview(done,photos,slot,opener){
  const previousFocus=document.activeElement
  const dialog=make('dialog','','photoViewer')
  dialog.setAttribute('aria-label','Picture preview')
  const bar=line('','photoBar'),counter=make('b'),view=line('','photoViewport')
  const title=make('h2'),caption=line('','photoByline'),files=make('details'),info=make('pre')
  const actions=line('','photoBar')
  let at=photos.findIndex(p=>p.slot===slot)
  const move=offset=>{at=(at+photos.length+offset)%photos.length;show()}
  const previous=addButton(bar,'←',()=>move(-1)),next=addButton(bar,'→',()=>move(1))
  previous.setAttribute('aria-label','Previous picture');next.setAttribute('aria-label','Next picture')
  previous.hidden=next.hidden=photos.length<2
  bar.append(counter)
  const zoom=addButton(bar,'Zoom preview',()=>{
   const enlarged=view.classList.toggle('large')
   zoom.textContent=enlarged?'Fit preview':'Zoom preview'
   zoom.setAttribute('aria-pressed',String(enlarged))
  })
  const close=addButton(bar,'Close',()=>dialog.close())
  close.autofocus=true
  files.append(make('summary','File and source details'),info)
  const open=addButton(actions,'Open source ↗',async()=>{
   if(open.disabled)return
   const photo=photos[at]
   open.disabled=true
   try{await invoke('gallery_source',{run:done.anchor.run,slot:photo.slot})}
   catch{feedback.textContent='Could not open this source.'}
   finally{open.disabled=false}
  })
  const feedback=make('small');feedback.setAttribute('role','status');actions.append(feedback)
  function show(){
   const p=photos[at]
   counter.textContent=(at+1)+' of '+photos.length
   view.classList.remove('large');view.replaceChildren(shot(p));view.scrollTop=view.scrollLeft=0
   zoom.textContent='Zoom preview';zoom.setAttribute('aria-pressed','false')
   title.textContent=plain(p.title)||'Picture '+(p.slot+1)
   caption.textContent=[plain(p.author),plain(p.license),p.width+' × '+p.height].filter(Boolean).join(' · ')
   files.open=false;feedback.textContent=''
   info.textContent=[plain(p.file),plain(p.source),'SHA-256',p.hash].join('\n')
  }
  dialog.addEventListener('keydown',e=>{
   if(e.altKey||e.ctrlKey||e.metaKey||!['ArrowLeft','ArrowRight'].includes(e.key))return
   e.preventDefault();move(e.key==='ArrowLeft'?-1:1)
  })
  dialog.addEventListener('close',()=>{
   dialog.remove()
   // Mouse activation need not focus the originating button in every WebView.
   // Never steal focus from another dialog or a tab the user has switched to.
   if(current==='chat'&&opener?.isConnected&&!document.querySelector('dialog[open]')&&
      [previousFocus,document.body].includes(document.activeElement))opener.focus({preventScroll:true})
  },{once:true})
  dialog.append(bar,view,title,caption,actions,files)
  document.body.append(dialog);show();dialog.showModal()
 }

 // One DPR-aware surface for every active lane. The two endpoints are read
 // from the live layout so a resize can never select a neighbouring card.
 function dispatch(grid,canvas,rows,send){
  const ctx=canvas.getContext('2d')
  const reduced=matchMedia('(prefers-reduced-motion: reduce)')
  const flights=new Map()
  // One real Commons search feeds all target tickets. Mark its dispatch
  // point in a measured gutter so the index never covers a Fetch button.
  const index=make('span','','photoIndex')
  index.setAttribute('aria-hidden','true')
  index.hidden=true;grid.append(index)
  let origin=null
  function shared(r){
   if(origin&&origin.width===r.width&&origin.height===r.height)return origin.xy
   const cells=rows.map(({card})=>card.getBoundingClientRect())
   const first=cells[0]
   let x=r.width/2,y=r.height/2
   if(cells.length===1){
    return center(rows[0].mark,r)
   }
   const seams=[]
   for(let i=1;i<cells.length;i++)if(cells[i].top>cells[i-1].top)
    seams.push((cells[i-1].bottom+cells[i].top)/2-r.top)
   if(seams.length)y=seams.sort((a,b)=>Math.abs(a-y)-Math.abs(b-y))[0]
   else x=(first.right+cells[1].left)/2-r.left
   index.style.left=x+'px';index.style.top=y+'px'
   origin={width:r.width,height:r.height,xy:[x,y]}
   return origin.xy
  }
  let raf=0
  const center=(element,r)=>{
   const box=element.getBoundingClientRect()
   return [box.left+box.width/2-r.left,box.top+box.height/2-r.top]
  }
  const dot=(a,b,c,t)=>a*(1-t)**2+2*b*t*(1-t)+c*t*t
  function draw({row,start,duration,bend,rate},r,now,labels){
   const a=shared(r),b=center(row.fetch,r)
   const dx=b[0]-a[0],dy=b[1]-a[1],t=Math.min(1,Math.max(0,(now-start)/duration))
   const cx=Math.min(r.width-20,Math.max(3,a[0]+dx*.48-dy*bend))
   const cy=Math.min(r.height-20,Math.max(3,a[1]+dy*.48+dx*bend))
   // Normalized critically damped step. Each worker reaches its true button
   // at t=1, independent of refresh rate, and never moves after selection.
   const step=p=>1-(1+rate*p)*Math.exp(-rate*p)
   const end=step(1),ease=p=>step(p)/end
   const at=p=>[dot(a[0],cx,b[0],ease(p)),dot(a[1],cy,b[1],ease(p))]
   const [x,y]=at(t),color=row.color
   ctx.save();ctx.lineCap=ctx.lineJoin='round'
   for(let i=1;i<8;i++){
    ctx.strokeStyle=color;ctx.globalAlpha=(8-i)*.082;ctx.lineWidth=2.8-i*.24
    ctx.beginPath();ctx.moveTo(...at(Math.max(0,t-(i-1)*.029)))
    ctx.lineTo(...at(Math.max(0,t-i*.029)));ctx.stroke()
   }
   ctx.globalAlpha=1;ctx.translate(x,y)
   ctx.beginPath();ctx.moveTo(0,0);ctx.lineTo(16,8);ctx.lineTo(9,9.1);ctx.lineTo(5,16);ctx.closePath()
   ctx.strokeStyle='#0a1020';ctx.lineWidth=3.5;ctx.stroke()
   ctx.strokeStyle='#f9fcff';ctx.lineWidth=1.7;ctx.stroke()
   ctx.fillStyle=color;ctx.fill()
   ctx.font='600 11px "Segoe UI",sans-serif'
   const label=row.agent.textContent,w=ctx.measureText(label).width+13
   const left=Math.min(r.width-w-2,Math.max(2,x+(dx<0?-w-5:13)))
   const top=Math.min(r.height-21,Math.max(2,y+(dy<0?-22:12)))
   // Keep labels on the outside of the flight. Suppress colliding labels
   // while pointers share the index; the cards always show the worker.
   if(Math.hypot(x-a[0],y-a[1])>8&&!labels.some(l=>left<l.right&&left+w>l.left&&top<l.bottom&&top+19>l.top)){
    labels.push({left:left-2,top:top-2,right:left+w+2,bottom:top+21})
    ctx.beginPath();ctx.roundRect(left-x,top-y,w,19,6);ctx.fill()
    ctx.strokeStyle='#0b112a';ctx.lineWidth=1.3;ctx.stroke()
    ctx.fillStyle='#080e19';ctx.fillText(label,left-x+6,top-y+13)
   }
   ctx.restore()
   return t>=1
  }
  function frame(now){
   raf=0
   const r=grid.getBoundingClientRect()
   const hidden=!ctx||!r.width||!r.height||document.hidden||reduced.matches
   if(!hidden){
    const d=Math.min(2,devicePixelRatio||1,Math.sqrt(4000000/(r.width*r.height)))
    const w=Math.round(r.width*d),h=Math.round(r.height*d)
    if(canvas.width!==w)canvas.width=w
    if(canvas.height!==h)canvas.height=h
    ctx.setTransform(d,0,0,d,0,0)
    ctx.clearRect(0,0,r.width,r.height)
   }
   const labels=[]
   for(const [slot,f] of flights){
    if(hidden||draw(f,r,now,labels)){flights.delete(slot);send(f.row,f.ticket)}
   }
   index.hidden=hidden||!flights.size||rows.length===1
   if(flights.size)raf=requestAnimationFrame(frame)
   else if(!hidden)raf=requestAnimationFrame(()=>{raf=0;if(flights.size)frame(performance.now());else canvas.width=canvas.width})
   else canvas.width=canvas.width
  }
  const flush=()=>{if(flights.size){cancelAnimationFrame(raf);frame(performance.now())}}
  reduced.addEventListener('change',flush);document.addEventListener('visibilitychange',flush)
  return {
   aim(row,ticket){
    const r=grid.getBoundingClientRect(),a=shared(r),b=center(row.fetch,r)
    const dist=Math.hypot(a[0]-b[0],a[1]-b[1])
    const lane=(row.worker*.38196601125+row.slot*.045)%1
    const duration=Math.max(245,Math.min(840,(405+370*lane)*Math.sqrt(dist/220)))
    const bend=(row.worker%2?1:-1)*(.09+lane*.19)
    flights.set(row.slot,{row,ticket,start:performance.now(),duration,bend,rate:4.7+lane*1.6})
    if(!r.width||!ctx||document.hidden||reduced.matches)flush()
    else if(!raf)raf=requestAnimationFrame(frame)
   },
   release(row){flights.delete(row.slot)},
   stop(){flights.clear();cancelAnimationFrame(raf);canvas.remove();index.remove();reduced.removeEventListener('change',flush);document.removeEventListener('visibilitychange',flush)}
  }
 }
 window.runGallery=async(request,panel)=>{
  const {count,workers,query}=request,stop=stopGeneration
  if(!Number.isInteger(count)||count<1||count>12||!Number.isInteger(workers)||workers<1||workers>12)throw Error('Invalid gallery request.')
  let run='',finished=false
  const root=line('','photoWall'),grid=line('','photoGrid'),canvas=make('canvas')
  const heading=line('','photoHeading'),meter=make('small')
  const used=new Set()
  heading.append(make('h2',plain(query)),meter)
  root.setAttribute('role','group');root.setAttribute('aria-label','Image search results')
  canvas.setAttribute('aria-hidden','true')
  grid.classList.add(count===1?'single':count===2?'pair':'many')
  grid.dataset.count=String(count)
  panel.node.classList.add('galleryTurn')
  root.append(heading,grid);panel.node.append(root)
  panel.status.setAttribute('role','status');panel.status.textContent='Waiting for search approval…'
  const scope='Image search · Wikimedia Commons receives the topic. Previews are saved on this PC.'
  if(busy)text('scope',scope)
  const rows=Array.from({length:count},(_,slot)=>{
   const card=make('section','','photoCard'),head=line('','photoHead'),mark=make('span','','photoMark')
   const agent=make('span','Picture '+(slot+1)),phase=make('small','Waiting'),body=line('','photoBody')
   const fetch=addButton(body,'Fetch',()=>pick(rows[slot],rows[slot].ticket),'photoFetch')
   fetch.setAttribute('aria-label','Fetch picture '+(slot+1));fetch.setAttribute('aria-disabled','true')
   fetch.disabled=true;fetch.hidden=true
   const caption=make('small','Waiting for a worker','photoCaption')
   head.append(mark,agent,phase);card.append(head,body,caption);grid.append(card)
   card.setAttribute('aria-label','Picture '+(slot+1))
   return {slot,worker:-1,agent,phase,mark,body,card,fetch,caption,ticket:'',color:'#bdc5d4'}
  })
  grid.append(canvas)
  // In a short window, fit the real buttons while workers are choosing
  // candidates. Return to the normal scrollable photo grid after completion.
  const stream=$('stream')
  function fitTargets(){
   if(finished||!stream.clientHeight)return
   grid.classList.remove('photoDispatch')
   if(grid.clientHeight<=stream.clientHeight)return
   const lanes=new Set(rows.map(row=>row.card.offsetTop)).size
   const height=Math.floor((stream.clientHeight-5*(lanes-1))/lanes)
   if(height<56)return
   grid.style.setProperty('--target-height',height+'px')
   grid.classList.add('photoDispatch')
  }
  fitTargets()
  const sizing=new ResizeObserver(fitTargets)
  sizing.observe(stream)
  function showWall(){
   if(current!=='chat'||!root.isConnected)return
   const h=$('stream').clientHeight
   if(panel.node.clientHeight<=h)panel.node.scrollIntoView({block:'nearest'})
   else grid.scrollIntoView({block:grid.clientHeight>=h-4?'start':'nearest'})
  }
  showWall()
  const pointers=dispatch(grid,canvas,rows,pick)
  const activity=window.swarmActivity?.gallery()
  function workerState(row,state){
   const id='statusphoto'+row.worker,slot=$(id)
   if(!slot)return
   slot.closest('.member')?.style.setProperty('--agent',row.color)
   const task=slot.previousElementSibling?.querySelector('small')
   if(task){
    const label='Picture '+(row.slot+1),name=row.picture||''
    task.parentElement.title=name?label+' · '+name:label
    task.dir='auto'
    task.textContent=name?Array.from(name).slice(0,19).join('')+(Array.from(name).length>19?'…':''):label
   }
   text(id,state)
  }
  function pick(row,ticket){
   if(!ticket||used.has(ticket)||row.ticket!==ticket||finished||stop!==stopGeneration)return
   pointers.release(row);used.add(ticket);row.ticket=''
   row.fetch.setAttribute('aria-disabled','true');row.fetch.disabled=true
   row.fetch.textContent='Selected';row.card.dataset.phase='selected';row.phase.textContent='Selected'
   workerState(row,'Selected')
   activity?.step(row,'selected')
   invoke('gallery_pick',{run,slot:row.slot,ticket}).catch(()=>{
    if(row.card.dataset.phase==='selected'){row.phase.textContent='Not confirmed';row.caption.textContent='Waiting for worker status';workerState(row,'Unconfirmed')}
   })
  }
  function display(row,p,open){
   const button=make('button','','photoImage')
   button.append(shot(p));button.setAttribute('aria-label','Preview '+plain(p.title))
   button.disabled=!open
   if(open)button.onclick=open
   row.body.replaceChildren(button)
   row.caption.textContent=plain(p.title);row.caption.title=plain(p.title)
   row.phase.textContent='Ready';row.card.dataset.phase='ready'
  }
  function countReady(){
   const total=rows.filter(r=>r.card.dataset.phase==='ready').length
   meter.textContent=total+' / '+count+' pictures'
  }
  function event({payload:e}){
   if(finished||stop!==stopGeneration||!e||!Number.isInteger(e.slot)||!rows[e.slot]||
    !Number.isInteger(e.agent)||e.agent<0||e.agent>=workers||typeof e.run!=='string'||!e.run||
    run&&e.run!==run||!Object.hasOwn(phases,e.stage))return
   const row=rows[e.slot]
   if(['failed','ready'].includes(row.card.dataset.phase)||row.worker>=0&&row.worker!==e.agent)return
   if(e.stage==='target'&&(!e.ticket||typeof e.ticket!=='string'||used.has(e.ticket)||row.ticket===e.ticket))return
   run=e.run;row.worker=e.agent;row.color=tones[e.agent]
   row.card.style.setProperty('--worker',row.color)
   row.agent.textContent='Agent '+(e.agent+1)
   pointers.release(row);row.ticket=''
   row.card.dataset.phase=e.stage
   row.phase.textContent=phases[e.stage]
   if(busy)text('scope',scope)
   row.picture=e.stage==='ready'?plain(e.photo?.title):['target','fetch'].includes(e.stage)?plain(e.message):''
   workerState(row,e.stage==='retry'?'Retrying':phases[e.stage])
   row.caption.textContent=plain(e.message)||phases[e.stage]
   row.caption.title=row.caption.textContent
   row.fetch.hidden=e.stage!=='target'
   if(e.stage==='target'){
    row.ticket=e.ticket
    row.fetch.textContent='Fetch';row.fetch.disabled=false;row.fetch.setAttribute('aria-disabled','false')
    pointers.aim(row,e.ticket)
   }
   if(e.stage==='ready'&&photoOK(e.photo,e.slot))display(row,e.photo,null)
   activity?.step(row,e.stage)
   countReady()
   panel.status.textContent='Wikimedia Commons · '+workers+(workers===1?' search worker':' search workers')
  }
  countReady()
  let undo
  try{
   undo=await window.__TAURI__.event.listen('gallery-step',event)
   if(stop!==stopGeneration)throw Error('Search stopped.')
   const done=await invoke('gallery_run',{request})
   finished=true
   if(!done?.anchor?.run||run&&run!==done.anchor.run||done.count!==count||done.query!==query||
    !Array.isArray(done.photos)||new Set(done.photos.map(p=>p.slot)).size!==done.photos.length||
    done.photos.some(p=>!Number.isInteger(p.slot)||!rows[p.slot]||!photoOK(p,p.slot)))throw Error('Could not confirm the returned gallery.')
   const photos=done.photos.slice().sort((a,b)=>a.slot-b.slot)
   for(const row of rows){
    const p=photos.find(item=>item.slot===row.slot)
    if(p)display(row,p,e=>preview(done,photos,p.slot,e.currentTarget))
    else{
     row.body.replaceChildren();row.card.dataset.phase='failed';row.phase.textContent='Unavailable'
     row.caption.title=row.caption.textContent='No confirmed picture'
    }
   }
   countReady()
   const receipt=evidence('Image search · '+plain(query),done.anchor)
   const footer=line('','photoFooter')
   if(photos.length&&done.folder)addButton(footer,'Open folder ↗',()=>reveal(done.folder))
   if(done.timeline_version===1)window.attachGalleryReplay?.(footer,done,tones,workers)
   addButton(footer,done.anchor.count+' signed records',()=>openReceipt(receipt))
   root.append(footer)
   const complete=photos.length===count&&stop===stopGeneration&&done.complete!==false
   activity?.finish(rows,photos)
   panel.observe?.(query,done.anchor,receipt,photos.length+' / '+count+' saved',complete,
    'Wikimedia Commons · '+query+'\n'+photos.map(p=>p.file+' · SHA-256 '+p.hash).join('\n'))
   const note=plain(done.message)||meter.textContent
   panel.status.textContent=complete?note:(photos.length?'Incomplete search':'No confirmed pictures')+' · '+note
   panel.status.classList.toggle('complete',complete)
   if(!complete)panel.status.style.color='var(--warn)'
   if(grid.getBoundingClientRect().top>=$('stream').getBoundingClientRect().top-1)showWall()
   return done
  }catch(error){
   for(const row of rows){
    row.body.replaceChildren();row.phase.textContent='Stopped';row.caption.title=row.caption.textContent='No confirmed result';row.card.dataset.phase='failed'
    row.picture='';workerState(row,'Unconfirmed')
   }
   countReady();panel.status.textContent='Image search incomplete';panel.status.style.color='var(--warn)';throw error
  }finally{
   finished=true;sizing.disconnect();pointers.stop();grid.classList.remove('photoDispatch');undo?.()
  }
 }
 window.galleryView={dispatch,preview,photoOK,tones}
}
