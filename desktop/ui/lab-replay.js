// SPDX-License-Identifier: MIT
// Call window.labReplay(container,report) when rendering a signed Lab report.
// Only an explicit request reopens the native, session-pinned recording.
// Each browser has its own clock, with no interpolated movement or fake frames.
'use strict'
;(()=>{
 const dimensions=[[1100,720],[390,780]], names=['Desktop','Mobile']
 const ops={click:'Click',fill:'Fill',text:'Check text',value:'Check value'}
 const uint=n=>Number.isSafeInteger(n)&&n>=0
 const hex=(s,n=64)=>typeof s==='string'&&s.length===n&&/^[a-f0-9]+$/.test(s)
 const require=ok=>{if(!ok)throw Error('Invalid recording')}
 const same=(a,b)=>a===b||Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&a.every((n,i)=>n===b[i])
 function add(parent,tag,value='',cls=''){
  const n=document.createElement(tag)
  if(cls)n.className=cls
  n.textContent=value
  parent.append(n)
  return n
 }
 function button(parent,text,handler,cls='',label=''){
  const b=add(parent,'button',text,cls)
  b.type='button';b.onclick=handler
  if(label)b.setAttribute('aria-label',label)
  return b
 }
 function validate(source,r){
  const a=r?.anchor
  require(r?.version===1&&a?.v===1&&receiptFields(a)&&hex(a.run,32)&&uint(a.count)&&a.count>0&&a.count<=128&&
   ['v','count','run','nonce','final_hash','public_key'].every(k=>source.anchor[k]===a[k])&&
   ['plan_hash','draft_hash','policy'].every(k=>hex(r[k])&&source[k]===r[k]))
  require(Array.isArray(r.seats)&&r.seats.length===2&&source.seats.length===2)
  require(r.seats.some(s=>s?.events?.length))
  for(const [i,s] of r.seats.entries()){
   const original=source.seats[i],[w,h]=dimensions[i]
   require(s.slot===i&&s.width===w&&s.height===h&&uint(s.elapsed_ms)&&s.elapsed_ms<=25000&&
    ['slot','width','height','elapsed_ms'].every(k=>s[k]===original[k])&&
    Array.isArray(s.events)&&s.events.length<=10&&s.events.length===original.results.length)
   let last=0
   for(const [j,e] of s.events.entries()){
    const observed=original.results[j]
    require(e.step===j&&typeof e.op==='string'&&Object.hasOwn(ops,e.op)&&typeof e.id==='string'&&
     /^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(e.id)&&typeof e.ok==='boolean'&&
     ['op','id','ok'].every(k=>e[k]===observed[k])&&same(e.box,observed.box)&&
     uint(e.elapsed_ms)&&e.elapsed_ms>=last&&e.elapsed_ms<=s.elapsed_ms)
    last=e.elapsed_ms
    if(e.box!==null){
     require(Array.isArray(e.box)&&e.box.length===4&&e.box.every(uint))
     const [x,y,width,height]=e.box
     require(width&&height&&x+width<=w&&y+height<=h)
    }else require(!e.ok)
    if(e.point!==null){
     require(e.op==='click'&&e.ok&&Array.isArray(e.point)&&e.point.length===2&&e.point.every(uint))
     const [x,y]=e.point,[left,top,width,height]=e.box
     require(x>=left&&x<left+width&&y>=top&&y<top+height)
    }
    require(e.image===null||e.box!==null&&typeof e.image==='string'&&e.image.length>0&&e.image.length<=131072)
   }
  }
 }
 // Native code verifies the signed bytes and PNG chunks. Before decoding,
 // also bound dimensions/size and disallow animation and compressed metadata.
 function imageURL(data,w,h){
  const raw=atob(data)
  require(btoa(raw)===data&&raw.length<=96*1024&&raw.startsWith('\x89PNG\r\n\x1a\n'))
  const u=i=>raw.charCodeAt(i),word=i=>u(i)*16777216+u(i+1)*65536+u(i+2)*256+u(i+3)
  let body=0
  const sizes=new Map([['sRGB',1],['gAMA',4],['pHYs',9],['cHRM',32]])
  for(let p=8;p+12<=raw.length;){
   const n=word(p),type=raw.slice(p+4,p+8)
   require(p+12+n<=raw.length)
   if(p===8){
    require(type==='IHDR'&&n===13&&word(p+8)===w&&word(p+12)===h&&u(p+16)===8&&
     [2,6].includes(u(p+17))&&!u(p+18)&&!u(p+19)&&!u(p+20))
   }else if(type==='IDAT')body+=n
   else if(type==='IEND'){
    require(n===0&&p+12===raw.length&&body>0)
    return 'data:image/png;base64,'+data
   }else require(!body&&sizes.get(type)===n&&sizes.delete(type))
   p+=12+n
  }
  throw Error('Missing PNG end')
 }
 async function decode(s,active){
  const images=[]
  for(const e of s.events){
   require(active())
   if(e.image===null){images.push(null);continue}
   const img=new Image()
   img.alt=names[s.slot]+' browser before step '+(e.step+1)
   img.width=s.width;img.height=s.height
   img.src=imageURL(e.image,s.width,s.height)
   await img.decode()
   require(img.naturalWidth===s.width&&img.naturalHeight===s.height)
   images.push(img)
  }
  return images
 }
 function pointer(mark,x,y,w,h){
  const ns='http://www.w3.org/2000/svg'
  const arrow=document.createElementNS(ns,'svg')
  arrow.setAttribute('viewBox','0 0 20 24')
  arrow.setAttribute('aria-hidden','true')
  const style=arrow.style
  style.left=x/w*100+'%';style.top=y/h*100+'%'
  style.transform='scale('+(x<w/2?1:-1)+','+(y<h/2?1:-1)+')'
  for(const width of [4,1.7]){
   const path=document.createElementNS(ns,'path')
   path.setAttribute('d','M0 0 17 11 10 12 14 20 10 22 6 14 1 19 Z')
   path.setAttribute('stroke',width===4?'#ffffff':'#0a1729')
   path.setAttribute('stroke-width',String(width))
   path.setAttribute('stroke-linejoin','round')
   path.setAttribute('fill','var(--lr-color)')
   arrow.append(path)
  }
  mark.append(arrow)
 }
 function seatView(parent,seat,images){
  const {width,height,events}=seat,name=names[seat.slot]
  const section=add(parent,'section','','lrSeat')
  section.setAttribute('aria-label',name+' browser replay')
  const head=add(section,'div','','lrHead')
  add(head,'h3',name)
  add(head,'small',width+' × '+height+' · '+seat.elapsed_ms+' ms total')
  const surface=add(section,'div','','lrFrame')
  if(!events.length){add(surface,'p','No steps recorded.');return ()=>{}}
  const bar=add(section,'div','','lrBar')
  const previous=button(bar,'‹',()=>seek(index-1),'lrStep',name+' previous step')
  const play=button(bar,'Play',()=>playing?pause():start(),'lrPlay')
  const next=button(bar,'›',()=>seek(index+1),'lrStep',name+' next step')
  const speed=add(bar,'select')
  speed.setAttribute('aria-label',name+' playback speed')
  for(const n of [1,2,3])speed.add(new Option(n+'×',String(n)))
  const time=add(bar,'time')
  const list=add(section,'div','','lrList')
  list.setAttribute('role','group');list.setAttribute('aria-label',name+' steps')
  const info=add(section,'div','','lrInfo')
  info.setAttribute('role','status');info.setAttribute('aria-atomic','true')
  const phrase=e=>ops[e.op]+' #'+e.id+' · '+(e.ok?'Passed':'Failed')
  const buttons=events.map((e,i)=>button(list,String(i+1),()=>seek(i),e.ok?'':'lrFailed',
   name+' step '+(i+1)+' · '+phrase(e)+' · +'+e.elapsed_ms+' ms'))
  let index=0,playing=false,timer,base=events[0].elapsed_ms,started,rate=1
  const last=events.length-1
  function display(){
   const e=events[index]
   surface.replaceChildren()
   if(images[index]){
    const mark=add(surface,'div','','lrStill')
    mark.style.setProperty('--lr-ratio',String(width/height))
    mark.append(images[index])
    if(e.box){
     const [x,y,w,h]=e.box
     const outline=add(mark,'span','','lrBox')
     Object.assign(outline.style,{left:x/width*100+'%',top:y/height*100+'%',width:w/width*100+'%',height:h/height*100+'%'})
    }
    if(e.point)pointer(mark,e.point[0],e.point[1],width,height)
   }else add(surface,'p','No screenshot for this step.')
   const point=e.point?'Click point · '+e.point.join(', ')+' px':e.op==='click'?'No click point recorded':''
   const bounds=e.box?'Bounds · '+e.box.join(', ')+' px':'No target bounds'
   info.replaceChildren()
   add(info,'b',(index+1)+' / '+events.length+' · '+phrase(e))
   add(info,'small',[point,bounds].filter(Boolean).join('  /  '))
   time.textContent='+'+e.elapsed_ms+' ms';time.dateTime='PT'+e.elapsed_ms/1000+'S'
   previous.setAttribute('aria-disabled',String(index===0))
   next.setAttribute('aria-disabled',String(index===last))
   for(const [i,b] of buttons.entries()){
    b.tabIndex=i===index?0:-1
    if(i===index)b.setAttribute('aria-current','step')
    else b.removeAttribute('aria-current')
   }
   update()
  }
  function update(){
   play.textContent=playing?'Pause':index===last?'Replay':'Play'
   play.setAttribute('aria-label',name+' '+play.textContent.toLowerCase())
   play.disabled=speed.disabled=last===0
  }
  function seek(to){
   if(!events[to])return
   pause()
   index=to;base=events[to].elapsed_ms;display()
  }
  list.onkeydown=e=>{
   if(e.altKey||e.ctrlKey||e.metaKey||e.shiftKey)return
   const to={ArrowLeft:index-1,ArrowRight:index+1,Home:0,End:last}[e.key]
   if(!Number.isInteger(to))return
   e.preventDefault();seek(to);buttons[index].focus()
  }
  // Advance only at recorded times. Equal timestamps retain array order
  // and remain individually accessible through the manual controls.
  const now=()=>base+(performance.now()-started)*rate
  function tick(){
   if(!playing)return
   if(document.hidden||!section.isConnected)return pause()
   const t=now()
   let changed=false
   while(index<last&&events[index+1].elapsed_ms<=t){index++;changed=true}
   if(changed)display()
   if(index===last)return pause()
   timer=setTimeout(tick,Math.max(0,Math.ceil((events[index+1].elapsed_ms-now())/rate)))
  }
  function start(){
   if(playing||document.hidden)return
   if(index===last)seek(0)
   started=performance.now();playing=true;update();tick()
  }
  function pause(){
   clearTimeout(timer)
   if(playing)base=now()
   playing=false;update()
  }
  speed.onchange=()=>{
   const resume=playing
   pause();rate=Number(speed.value)
   if(resume)start()
  }
  display()
  return pause
 }
 window.labReplay=(container,report)=>{
  if(report?.replay_version!==1||!hex(report.anchor?.run,32))return
  const open=button(container,'Replay recorded steps',async()=>{
   if(!open.isConnected||document.querySelector('dialog[open]')||typeof busy!=='undefined'&&busy)return
   const dialog=add(document.body,'dialog','','labReplay')
   dialog.setAttribute('aria-label','Recorded browser steps')
   const head=add(dialog,'div','','lrTitle')
   add(head,'h2','Recorded steps')
   const close=button(head,'Close',()=>dialog.close())
   const msg=add(dialog,'p','Checking saved evidence…','lrNote')
   msg.setAttribute('role','status')
   const active=()=>dialog.open&&open.isConnected&&open.getClientRects().length>0
   const pauses=[]
   const suspend=()=>{if(document.hidden)pauses.forEach(pause=>pause())}
   dialog.onclose=()=>{
    pauses.forEach(pause=>pause())
    document.removeEventListener('visibilitychange',suspend)
    dialog.remove()
    if(open.isConnected&&!document.querySelector('dialog[open]'))open.focus({preventScroll:true})
   }
   dialog.showModal()
   close.focus()
   try{
    const response=await invoke('lab_replay',{run:report.anchor.run})
    if(!active())return dialog.close()
    validate(report,response)
    const images=await Promise.all(response.seats.map(s=>decode(s,active)))
    if(!active())return dialog.close()
    const pair=document.createElement('div')
    pair.className='lrPair'
    for(const [i,s] of response.seats.entries())pauses.push(seatView(pair,s,images[i]))
    msg.textContent='Verified recording · Screenshots precede each action. Times start separately in each browser. Arrows mark recorded click points only.'
    dialog.append(pair)
    document.addEventListener('visibilitychange',suspend)
   }catch{
    if(!active())return dialog.close()
    msg.textContent='Unable to verify this recording. Reopen the original evidence or run the checks again.'
   }
  },'labReplayOpen')
  open.setAttribute('aria-haspopup','dialog')
  return open
 }
})()
