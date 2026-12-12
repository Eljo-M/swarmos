// SPDX-License-Identifier: MIT
// Timeline, not a screen recording. All operation samples come from the
// pinned local receipt. No network, thumbnails, guesses or pointer paths.
'use strict'
{
 const states={search:'Searching',target:'Selecting',fetch:'Fetching',retry:'Retry',failed:'Failed',ready:'Saved'}
 const notes={search:'Wikimedia Commons lookup',target:'A candidate was offered to this worker.',
  fetch:'The worker started fetching the preview.',retry:'Trying another candidate.',failed:'No picture confirmed for this slot.'}
 const transitions={search:['target','failed'],target:['fetch','failed'],fetch:['retry','ready','failed'],retry:['target','failed'],ready:[],failed:[]}
 const clock=ms=>(ms/1000).toFixed(3)+' s'
 const number=n=>Number.isSafeInteger(n)&&n>=0
 const plain=s=>s.replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�')
 const sha=s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
 // Rust rechecks the pinned chain, files and signatures on every open. Match
 // its reply to this exact turn as well before displaying a single marker.
 function valid(data,done,workers){
  const {anchor:a,count,events,sources,complete}=data||{}
  if(data?.version!==1||!a||a.v!==1||typeof a.run!=='string'||!/^[0-9a-f]{32}$/.test(a.run)||
    ![a.final_hash,a.public_key,a.nonce].every(sha)||!number(a.count)||!a.count||
    !['v','run','count','public_key','nonce','final_hash'].every(k=>a[k]===done.anchor[k])||
    !number(count)||!count||count>12||done.count!==count||done.query!==data.query||typeof data.query!=='string'||
    data.workers!==workers||!number(workers)||!workers||workers>count||typeof complete!=='boolean'||
    (typeof done.complete==='boolean'&&done.complete!==complete)||
    !Array.isArray(events)||!events.length||events.length>count*12||
    !Array.isArray(sources)||sources.length!==done.photos.length||complete&&sources.length!==count)return false
  const phase=new Map(),previous=new Map(),saved=new Set()
  for(const [i,e] of events.entries()){
   if(!e||e.seq!==i+1||!number(e.elapsed_ms)||e.elapsed_ms<(events[i-1]?.elapsed_ms||0)||
      !number(e.slot)||e.slot>=count||e.agent!==e.slot%workers||typeof e.stage!=='string'||!Object.hasOwn(states,e.stage))return false
   const {slot,agent,stage}=e,prior=phase.get(slot)
   if(prior?!transitions[prior].includes(stage):slot<workers?stage!=='search':!['target','failed'].includes(stage))return false
   if(previous.get(agent)!==slot){
    if(slot>=workers&&(previous.get(agent)!==slot-workers||!['ready','failed'].includes(phase.get(slot-workers))))return false
    previous.set(agent,slot)
   }
   phase.set(slot,stage)
   if(stage==='ready')saved.add(slot)
  }
  if(previous.size!==workers||saved.size!==sources.length)return false
  for(const s of sources){
   const photo=done.photos.find(p=>p.slot===s?.slot)
   if(!photo||!saved.delete(s.slot)||s.agent!==s.slot%workers||!sha(s.hash)||
    !['source','title','author','license','hash'].every(k=>typeof s[k]==='string'&&s[k]===photo[k]))return false
  }
  return true
 }
 function player(data,tones,opener){
  const {events,sources,count,workers}=data,end=events.length-1,duration=events[end].elapsed_ms
  const dialog=make('dialog','','galleryReplay')
  dialog.setAttribute('aria-label','Image search replay')
  const head=line('','grHead'),intro=line(''),title=make('h2',plain(data.query))
  intro.append(make('small','Image search · Verified event log'),title)
  head.append(intro)
  addButton(head,'Close',()=>dialog.close())
  const summary=line('','grSummary'),progress=make('span'),counter=make('span')
  summary.append(progress,counter,make('span',data.complete?'Complete run':'Partial run',data.complete?'grComplete':'grPartial'))
  const plot=make('ol','','grPlot')
  plot.setAttribute('aria-label','Recorded activity by agent')
  const lanes=Array.from({length:workers},(_,agent)=>{
   const row=make('li'),name=make('b','Agent '+(agent+1)),track=line('','grTrack'),state=make('span','','grPhase')
   row.style.setProperty('--ink',tones[agent])
   track.setAttribute('aria-hidden','true')
   row.append(name,track,state);plot.append(row)
   return {row,track,state}
  })
  const markers=events.map(e=>{
   const dot=make('i')
   dot.style.left=(duration?e.elapsed_ms/duration*100:0)+'%'
   dot.dataset.stage=e.stage;dot.title=clock(e.elapsed_ms)+' · '+states[e.stage]+' · Picture '+(e.slot+1)
   lanes[e.agent].track.append(dot)
   return dot
  })
  const controls=line('','grControls'),time=make('output'),speed=make('select')
  const play=addButton(controls,'Play',toggle,'primary')
  const prev=addButton(controls,'←',()=>seek(at-1)),next=addButton(controls,'→',()=>seek(at+1))
  prev.setAttribute('aria-label','Previous event');next.setAttribute('aria-label','Next event')
  play.autofocus=end>0;play.disabled=end===0
  for(const rate of [0.25,1,2,3])speed.add(new Option(rate+'×',String(rate)))
  speed.value='1';speed.setAttribute('aria-label','Replay speed')
  controls.append(speed,time)
  const scrub=make('input','','grScrub')
  scrub.type='range';scrub.min='1';scrub.max=String(events.length);scrub.step='1'
  scrub.setAttribute('aria-label','Recorded event')
  const detail=line('','grDetail'),caption=make('b'),hint=make('small')
  detail.append(caption,hint)
  detail.setAttribute('role','status');detail.setAttribute('aria-atomic','true')
  const credits=make('details','','grCredits'),creditHead=make('summary'),list=make('ol')
  const creditSpace=line('','grCreditSpace')
  credits.append(creditHead,list)
  creditSpace.append(credits)
  const foot=make('small','Local playback · Markers show recorded operations. No screen captures or new searches.','grFoot')
  dialog.append(head,summary,plot,scrub,controls,detail,creditSpace,foot)
  let at=0,position=events[0].elapsed_ms,playing=false,start=0,base=0,timer=0,rate=1
  function draw(){
   const event=events[at],latest=[],seen=[]
   for(let i=0;i<=at;i++){
    const e=events[i]
    latest[e.agent]=e
    if(e.stage==='ready')seen.push(sources.find(s=>s.slot===e.slot))
   }
   for(const [i,marker] of markers.entries()){
    marker.classList.toggle('grPast',i<=at)
    marker.classList.toggle('grNow',i===at)
   }
   for(const [agent,lane] of lanes.entries()){
    const e=latest[agent]
    lane.state.textContent=e?states[e.stage]+' · '+(e.slot+1):'—'
    lane.row.classList.toggle('grActive',event.agent===agent)
   }
   counter.textContent='Event '+(at+1)+' / '+events.length
   progress.textContent=seen.length+' / '+count+' saved'
   time.textContent=clock(event.elapsed_ms)+' / '+clock(duration)
   scrub.value=String(at+1)
   const label='Agent '+(event.agent+1)+' · Picture '+(event.slot+1)+' · '+states[event.stage]
   scrub.setAttribute('aria-valuetext',(at+1)+' of '+events.length+' · '+clock(event.elapsed_ms)+' · '+label)
   caption.textContent=label
   hint.textContent=event.stage==='ready'?plain(seen.at(-1).title):
    at===end&&!data.complete?'End of the partial record.':notes[event.stage]
   hint.title=hint.textContent
   prev.setAttribute('aria-disabled',String(at===0));next.setAttribute('aria-disabled',String(at===end))
   play.textContent=playing?'Pause':at===end?'Restart':'Play'
   credits.hidden=!seen.length
   if(!seen.length)credits.open=false
   creditHead.textContent='Sources · '+seen.length
   // Remove future metadata on backwards seeks, including collapsed details.
   list.replaceChildren(...seen.map(s=>{
    const item=make('li')
    item.append(make('b','Picture '+(s.slot+1)+' · '+plain(s.title)),
     make('span',[plain(s.author),plain(s.license)].filter(Boolean).join(' · ')),
     make('code',plain(s.source)),make('code','SHA-256 · '+s.hash))
    return item
   }))
  }
  function pause(){
   if(playing)position=Math.min(duration,base+(performance.now()-start)*rate)
   clearTimeout(timer);playing=false
   play.textContent=at===end?'Restart':'Play'
  }
  function seek(i){
   if(i<0||i>end)return
   pause();at=i;position=events[i].elapsed_ms;draw()
  }
  // Schedule only observed transitions. Same-millisecond events retain their
  // sequence order for stepping. No idle paint loop or artificial spacing.
  function tick(){
   if(!playing||!dialog.open)return
   const now=base+(performance.now()-start)*rate
   let i=at
   while(i<end&&events[i+1].elapsed_ms<=now)i++
   if(i===end){playing=false;position=duration}
   if(at!==i||!playing){at=i;draw()}
   if(playing)timer=setTimeout(tick,Math.min(60_000,Math.max(1,(events[at+1].elapsed_ms-now)/rate)))
  }
  function toggle(){
   if(playing)return pause()
   credits.open=false
   if(at===end)seek(0)
   playing=true;play.textContent='Pause'
   start=performance.now();base=position;tick()
  }
  speed.onchange=()=>{
   const resume=playing
   pause();rate=Number(speed.value)
   if(resume)toggle()
  }
  scrub.oninput=()=>seek(scrub.valueAsNumber-1)
  credits.ontoggle=()=>{if(credits.open)pause()}
  dialog.addEventListener('keydown',e=>{
   if(e.ctrlKey||e.altKey||e.metaKey||e.target===speed)return
   const i={ArrowLeft:at-1,ArrowRight:at+1,Home:0,End:end}[e.key]
   if(Number.isInteger(i)){e.preventDefault();seek(i)}
  })
  const suspend=()=>{if(document.hidden)pause()}
  document.addEventListener('visibilitychange',suspend)
  dialog.addEventListener('close',()=>{
   pause();document.removeEventListener('visibilitychange',suspend);dialog.remove()
   if(current==='chat'&&opener.isConnected&&!document.querySelector('dialog[open]'))opener.focus({preventScroll:true})
  },{once:true})
  document.body.append(dialog);draw();dialog.showModal()
 }
 window.attachGalleryReplay=(footer,done,tones,workers)=>{
  if(done?.timeline_version!==1)return
  const status=make('small','','grError')
  status.setAttribute('role','status')
  const open=addButton(footer,'Replay search',async()=>{
   if(open.getAttribute('aria-disabled')==='true'||busy||!open.isConnected)return
   open.setAttribute('aria-disabled','true')
   status.textContent='Checking local records…'
   try{
    const data=await invoke('gallery_replay',{run:done.anchor.run})
    if(!valid(data,done,workers))throw Error()
    status.textContent=''
    if(current==='chat'&&open.isConnected&&!busy&&!document.querySelector('dialog[open]'))player(data,tones,open)
   }catch{
    status.textContent='Replay unavailable. The local records could not be confirmed for this session.'
   }finally{open.removeAttribute('aria-disabled')}
  },'grOpen')
  open.setAttribute('aria-haspopup','dialog');footer.append(status)
 }
}
