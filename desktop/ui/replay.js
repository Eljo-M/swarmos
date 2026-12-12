// SPDX-License-Identifier: MIT
// The Rust reader verifies the selected receipt chain and the stored samples.
// Coordinates are observed operation targets, never a captured mouse path.
'use strict'
{
 const inks=['mint','lilac','sky','peach']
 const labels={open:'Opened',insert:'Inserted text',row:'Added row',sort:'Sorted table',check:'Checked column',
  save:'Saved · bytes verified',equalButton:'Equals · display verified',plusButton:'Invoked +',
  minusButton:'Invoked −',multiplyButton:'Invoked ×',click:'Click'}
 const operation=op=>Object.hasOwn(labels,op)?labels[op]:/^num\dButton$/.test(op)?'Invoked '+op[3]:op
 const confirmed=e=>e.action==='save'||e.action==='equalButton'
 const clock=ms=>(ms/1000).toFixed(3)+' s'
 const agent=e=>'#'+(e.slot+1)+' '+e.role
 function usable(data,count){
  const {version,display:d,events,mode}=data||{}
  if(version!==1||!['notes','project','calculator','work'].includes(mode)||!d||
     ![d.x,d.y,d.width,d.height].every(Number.isSafeInteger)||d.width<=0||d.height<=0||
     !Array.isArray(events)||!events.length||events.length+1!==count)return false
  let last=0
  const roles=new Map(),finished=new Set()
  for(const e of events){
   if(!e||![e.slot,e.x,e.y,e.elapsed_ms].every(Number.isSafeInteger)||e.slot<0||e.slot>3||
      e.x<d.x||e.x>=d.x+d.width||e.y<d.y||e.y>=d.y+d.height||
      e.elapsed_ms<last||e.elapsed_ms>46000||typeof e.role!=='string'||!e.role||
      typeof e.action!=='string'||!e.action||typeof e.readback_hash!=='string'||!/^[a-f0-9]{64}$/.test(e.readback_hash)||
      finished.has(e.slot)||(roles.has(e.slot)?roles.get(e.slot)!==e.role||e.action==='open':e.action!=='open'))return false
   roles.set(e.slot,e.role)
   if(confirmed(e))finished.add(e.slot)
   last=e.elapsed_ms
  }
  return finished.size===roles.size&&finished.has(0)&&(mode!=='project'||finished.has(1))
 }
 function map(canvas,display,events,index,colors){
  const w=canvas.clientWidth,h=canvas.clientHeight,dpr=window.devicePixelRatio||1
  if(!w||!h)return
  canvas.width=Math.round(w*dpr);canvas.height=Math.round(h*dpr)
  const g=canvas.getContext('2d')
  g.scale(dpr,dpr)
  const k=Math.min((w-36)/display.width,(h-36)/display.height)
  const left=(w-k*display.width)/2,top=(h-k*display.height)/2
  const rect=getComputedStyle(canvas)
  g.strokeStyle=rect.borderColor;g.lineWidth=1
  g.strokeRect(left,top,k*display.width,k*display.height)
  // Preserve the origin and aspect ratio from the receipt even on a different PC.
  const last=new Map()
  for(let i=0;i<=index;i++){
   const e=events[i],x=left+(e.x-display.x)*k,y=top+(e.y-display.y)*k
   last.set(e.slot,{e,x,y})
   const current=i===index
   g.globalAlpha=current?1:.45
   g.fillStyle=g.strokeStyle=colors[e.slot]
   const r=current?5:3
   if(confirmed(e))g.fillRect(x-r,y-r,r*2,r*2)
   else{
    g.beginPath();g.arc(x,y,r,0,2*Math.PI)
    if(e.action==='click'){g.lineWidth=2;g.stroke()}else g.fill()
   }
   if(current){
    g.lineWidth=1.5
    for(const sign of [-1,1]){
     g.beginPath();g.moveTo(x+sign*8,y);g.lineTo(x+sign*14,y)
     g.moveTo(x,y+sign*8);g.lineTo(x,y+sign*14);g.stroke()
    }
   }
  }
  // Tip positions are fixed to the latest sample from each slot. Only labels
  // can move to avoid overlapping other labels or covering a measured point.
  const tips=[...last.values()].sort((a,b)=>Number(b.e===events[index])-Number(a.e===events[index]))
  const occupied=tips.map(({x,y})=>({l:x-7,r:x+16,t:y-7,b:y+17}))
  g.font='600 12px "Segoe UI",sans-serif'
  for(const {x,y,e} of tips){
   g.globalAlpha=1
   for(const tag of [agent(e),'#'+(e.slot+1)]){
    const width=g.measureText(tag).width+14
    const choices=[[x+18,y+9],[x-width-10,y+9],[x+18,y-24],[x-width-10,y-24],[x-width/2,y-35],[x-width/2,y+25]]
    const fit=choices.find(([l,t])=>l>=2&&l+width<=w-2&&t>=2&&t+20<=h-2&&
      occupied.every(r=>l>r.r||l+width<r.l||t>r.b||t+20<r.t))
    if(!fit)continue
    const [l,t]=fit
    occupied.push({l:l-2,t:t-2,r:l+width+2,b:t+22})
    g.fillStyle=colors[e.slot]
    g.beginPath();g.roundRect(l,t,width,20,5);g.fill()
    g.fillStyle=rect.backgroundColor;g.fillText(tag,l+7,t+14)
    break
   }
  }
  for(const {x,y,e} of tips.reverse()){
   g.globalAlpha=1;g.fillStyle=colors[e.slot];g.strokeStyle=rect.backgroundColor;g.lineWidth=1.75;g.lineJoin='round'
   g.beginPath();g.moveTo(x,y);g.lineTo(x+4,y+14);g.lineTo(x+7,y+8);g.lineTo(x+14,y+6)
   g.closePath();g.stroke();g.fill()
  }
 }
 function player(parent,{display,events,mode}){
  const duration=events.at(-1).elapsed_ms,media=matchMedia('(prefers-reduced-motion: reduce)')
  const header=make('div','', 'replayInfo')
  header.append(make('b',({notes:'Windows notes',project:'CSV report',calculator:'Calculator',work:'SwarmOS work panels'})[mode]),
   make('span',events.length+' operations · '+clock(duration)),make('span','Signed events verified','replayVerified'))
  const scene=make('div','','replayScene'),space=make('div','','replaySpace')
  const canvas=make('canvas')
  canvas.setAttribute('aria-hidden','true')
  space.append(canvas,make('small','Last target per agent · '+display.width+' × '+display.height+' px'))
  const lanes=make('div','','replayLanes')
  const slots=[...new Set(events.map(e=>e.slot))].sort()
  const markers=[],tracks=[],colors=[]
  for(const slot of slots){
   const lane=make('div','','replayLane '+inks[slot]),first=events.find(e=>e.slot===slot)
   const track=make('div','','replayTrack')
   track.setAttribute('aria-hidden','true')
   tracks.push(track)
   lane.append(make('b',agent(first)),track)
   for(const [i,e] of events.entries())if(e.slot===slot){
    const mark=make('i','',confirmed(e)?'readback':e.action==='click'?'clickPoint':'')
    mark.style.left=(duration?100*e.elapsed_ms/duration:0)+'%'
    track.append(mark);markers[i]=mark
   }
   lanes.append(lane)
  }
  lanes.append(make('small','● Operation   ■ Verified readback'))
  scene.append(space,lanes)
  const focus=make('div','','replayFocus'),point=make('b'),position=make('span')
  focus.setAttribute('aria-live','polite');focus.setAttribute('aria-atomic','true')
  focus.append(point,position)
  const controls=make('div','','replayControls')
  const prev=addButton(controls,'Previous',()=>step(index-1))
  const play=addButton(controls,'Play',()=>playing?pause():start(),'primary')
  const next=addButton(controls,'Next',()=>step(index+1))
  const seek=make('input'),elapsed=make('span'),speed=make('select')
  seek.type='range';seek.min='0';seek.max=String(duration);seek.step='1';seek.disabled=!duration
  seek.setAttribute('aria-label','Elapsed time in recorded run')
  speed.setAttribute('aria-label','Replay speed')
  for(const n of [1,2,3]){const opt=make('option',n+'×');opt.value=n;speed.append(opt)}
  controls.append(seek,elapsed,speed)
  const log=make('details','','replayLog'),digest=make('pre'),trail=make('div','','replayRows')
  log.append(make('summary','Event log and selected readback hash'),digest,trail)
  const rows=events.map((e,i)=>{
   const row=addButton(trail,'',()=>step(i))
   row.append(make('span',(i+1)+' · '+clock(e.elapsed_ms)),make('b',agent(e)),make('span',operation(e.action)),make('span',e.x+', '+e.y))
   return row
  })
  parent.append(header,scene,focus,controls,log)
  for(const slot of slots)colors[slot]=getComputedStyle(tracks[slots.indexOf(slot)]).color
  let index=-2,now=0,playing=false,frame=0,origin=0,offset=0
  const draw=()=>map(canvas,display,events,index,colors)
  const resize=new ResizeObserver(draw)
  resize.observe(canvas)
  function render(ms,i){
   now=ms
   if(media.matches&&i===index&&playing)return
   seek.value=ms;elapsed.textContent=clock(ms)
   seek.setAttribute('aria-valuetext',clock(ms)+' of '+clock(duration))
   if(!media.matches||i!==index||!playing)lanes.style.setProperty('--position',(duration?100*ms/duration:0)+'%')
   if(i===index)return
   if(index>=0){rows[index].removeAttribute('aria-current');markers[index].classList.remove('current')}
   index=i
   const e=events[i]
   if(e){
    rows[i].setAttribute('aria-current','step');markers[i].classList.add('current')
    point.textContent=agent(e)+' · '+operation(e.action)
    position.textContent=(i+1)+' / '+events.length+' · '+clock(e.elapsed_ms)+' · ('+e.x+', '+e.y+')'
    digest.textContent='Readback SHA-256 · '+e.readback_hash
   }else{
    point.textContent='Before first observation';position.textContent='0 / '+events.length;digest.textContent=''
   }
   prev.disabled=i<=0;next.disabled=i===events.length-1
   draw()
  }
  function seekTo(ms){
   let lo=0,hi=events.length
   while(lo<hi){
    const mid=(lo+hi)>>>1
    if(events[mid].elapsed_ms<=ms)lo=mid+1
    else hi=mid
   }
   render(ms,lo-1)
  }
  function pause(){
   playing=false;cancelAnimationFrame(frame)
   focus.setAttribute('aria-live','polite')
   play.textContent=index===events.length-1?'Restart':'Play'
  }
  function step(i){
   if(!events[i])return
   render(events[i].elapsed_ms,i);pause()
  }
  function tick(t){
   if(!playing)return
   const ms=Math.min(duration,offset+Math.round(Math.max(0,t-origin)*Number(speed.value)))
   seekTo(ms)
   if(ms>=duration)pause()
   else frame=requestAnimationFrame(tick)
  }
  function start(){
   focus.setAttribute('aria-live','off')
   if(index===events.length-1)render(0,-1)
   offset=now;origin=performance.now();playing=true;play.textContent='Pause'
   frame=requestAnimationFrame(tick)
  }
  speed.onchange=()=>{offset=now;origin=performance.now()}
  seek.oninput=()=>{seekTo(Number(seek.value));pause()}
  const background=()=>{if(document.hidden)pause()}
  document.addEventListener('visibilitychange',background)
  render(0,events[0].elapsed_ms===0?0:-1)
  return ()=>{pause();resize.disconnect();document.removeEventListener('visibilitychange',background)}
 }
 async function open(run,count){
  if(busy||document.querySelector('dialog[open]'))return
  const dialog=make('dialog','','replayDialog'),top=make('div','','replayHeader')
  const heading=make('h2','Recorded operations')
  heading.id='replayHeading';dialog.setAttribute('aria-labelledby',heading.id)
  const close=make('button','Close')
  close.onclick=()=>dialog.close()
  top.append(heading,close)
  const body=make('div','','replayContent')
  const status=make('div','Checking the signed Windows run…','replayStatus')
  status.setAttribute('role','status')
  body.append(status)
  dialog.append(top,make('p','Host observation times and targets only. No screen recording or desktop input.'),body)
  let cleanup
  dialog.onclose=()=>{cleanup?.();dialog.remove()}
  document.body.append(dialog)
  dialog.showModal()
  try{
   const reply=await invoke('windows_replay',{run})
   if(!dialog.open)return
   if(!usable(reply,count))throw Error('Invalid recorded actions')
   body.replaceChildren()
   cleanup=player(body,reply)
  }catch{
   if(!dialog.open)return
   status.textContent='Unable to verify this recording. Check the saved receipt and try again in the original session.'
   body.replaceChildren(status)
  }
 }
 window.attachWindowsReplay=(receipt,{run,count})=>{
  if(!run||receipt.querySelector('.openReplay'))return
  const button=make('button','Replay operations','openReplay')
  button.setAttribute('aria-haspopup','dialog')
  button.onclick=()=>{
   if(busy){notice('Finish the current operation before opening replay.');return}
   open(run,count)
  }
  receipt.querySelector('summary').after(button)
 }
}
