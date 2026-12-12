// SPDX-License-Identifier: MIT
// Staging the form makes no request. Each launch has its own WebCrypto ID,
// one native review, and independent child receipts. No model or tool calls.
'use strict'
{
 const names={photos:'Pictures',research:'Papers'}
 const quiet=s=>make('p',s,'brNote')
 const plain=s=>String(s??'').replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�').trim()
 const validID=s=>typeof s==='string'&&/^[a-f0-9]{32}$/.test(s)
 const int=(v,max,min=1)=>Number.isSafeInteger(v)&&v>=min&&v<=max
 const validAnchor=a=>a?.v===1&&validID(a.run)&&receiptFields(a)&&int(a.count,65536)
 const limit=tool=>tool==='photos'?12:60
 const capacity=j=>j.tool==='photos'?j.count:2
 const requestID=()=>[...crypto.getRandomValues(new Uint8Array(16))].map(n=>n.toString(16).padStart(2,'0')).join('')
 const links=(parent,title,a)=>{
  const item=make('details','','brReceipt')
  item.append(make('summary',title+' · '+a.count+' signed records'),quiet(receiptLabel(a)),make('pre',JSON.stringify(a,null,2)))
  parent.append(item)
  evidence(title,a)
  return item
 }
 function photoOK(p,slot,workers){
  return window.galleryView?.photoOK(p,slot)&&int(p.slot,11,0)&&p.agent===slot%workers&&
   p.file===String(slot+1).padStart(2,'0')+'.jpg'&&/^[a-f0-9]{64}$/.test(p.hash)&&
   [p.author,p.license,p.title,p.source].every(v=>typeof v==='string')&&
   p.preview.length<=5_600_000&&/^data:image\/jpeg;base64,\/9j\/[A-Za-z0-9+/]+=*$/.test(p.preview)
 }
 function thumb(p){
  const image=make('img')
  image.alt=plain(p.title)||'Picture '+(p.slot+1)
  image.src=p.preview;image.decoding='async'
  return image
 }
 function photosView(host,job,active,progress,index,tones){
  const grid=line('','brGrid'),canvas=make('canvas')
  const phases={search:'Shared search',target:'Selecting',fetch:'Fetching',retry:'Retrying',ready:'Preview',failed:'Unavailable'}
  const used=new Set()
  let session,run='',stopped=false
  const rows=Array.from({length:job.count},(_,slot)=>{
   const card=line('','brImage'),head=line('','brImageHead'),mark=make('i'),agent=make('span','Picture '+(slot+1))
   const body=line('','brFrame'),phase=make('span','Waiting'),row={slot,agent,card,mark,body,phase}
   const fetch=addButton(body,'Fetch',()=>pick(row,row.ticket),'brPick')
   fetch.hidden=true;fetch.setAttribute('aria-label','Fetch picture '+(slot+1))
   row.fetch=fetch
   head.append(mark,agent);body.append(phase);card.append(head,body);grid.append(card)
   return row
  })
  grid.dataset.count=String(rows.length)
  canvas.setAttribute('aria-hidden','true');grid.append(canvas);host.append(grid)
  function retire(row){
   clearTimeout(row.timer);session?.release(row)
   row.ticket='';row.fetch.hidden=true;row.phase.hidden=false
  }
  function report(label){
   const n=rows.filter(r=>r.stage==='ready').length
   progress(n?n+' of '+job.count+' previews':rows.some(r=>r.ticket)?'Selecting':label)
  }
  function pick(row,ticket){
   if(stopped||!active()||!ticket||row.ticket!==ticket)return
   retire(row)
   row.phase.textContent='Selected';report(row.phase.textContent)
   invoke('gallery_pick',{run,slot:row.slot,ticket}).catch(()=>{
    if(!stopped&&active()&&row.stage==='target'&&!row.ticket){
     row.phase.textContent='Unconfirmed';report(row.phase.textContent)
    }
   })
  }
  const owner=host.closest('details')
  const visible=()=>owner.open&&!document.hidden&&grid.getClientRects().length>0&&grid.checkVisibility?.()!==false
  const flush=()=>{if(!visible())for(const r of rows)pick(r,r.ticket)}
  owner.addEventListener('toggle',flush)
  function update(e,workers){
   const row=rows[e.slot]
   if(stopped||!active()||!int(e.slot,job.count-1,0)||e.agent!==e.slot%workers||!Object.hasOwn(phases,e.stage)||
      run&&run!==e.run||row.stage==='failed'||row.stage==='ready')return
   if(e.stage==='target'&&(!validID(e.ticket)||used.has(e.ticket)))return
   if(e.stage==='ready'&&!photoOK(e.photo,e.slot,workers))return
   if(!session)session=galleryView.dispatch(grid,canvas,rows,pick)
   run=e.run;retire(row)
   row.worker=e.agent;row.color=tones[e.agent];row.card.style.setProperty('--worker',row.color)
   row.agent.textContent='Agent '+(index+1)+'.'+(e.agent+1);row.stage=e.stage
   row.phase.textContent=phases[e.stage]
   if(e.stage==='target'){
    used.add(e.ticket);row.ticket=e.ticket
    row.phase.hidden=true;row.fetch.hidden=false
    // A collapsed or background surface has no visible path. Each real
    // ticket still goes through the same one-use selection handler.
    if(!visible())pick(row,e.ticket)
    else{
     row.timer=setTimeout(()=>pick(row,e.ticket),1300)
     session.aim(row,e.ticket)
    }
   }
   if(e.stage==='ready')row.body.replaceChildren(thumb(e.photo))
   report(row.phase.textContent)
   return true
  }
  function dispose(){
   if(stopped)return
   stopped=true;owner.removeEventListener('toggle',flush)
   for(const row of rows)retire(row)
   session?.stop();session=null
   canvas.width=canvas.height=0
   grid.remove()
  }
  return {update,dispose}
 }
 function finishedPhotos(box,data,workers,tones){
  const photos=data.photos,grid=line('','brGrid brSaved'),buttons=line('','brBar')
  grid.dataset.count=String(photos.length)
  const targets=[]
  for(const photo of photos){
   const cell=line('','brImage'),image=thumb(photo),caption=make('small',plain(photo.title))
   const frame=line('','brFrame')
   frame.append(image);caption.title=caption.textContent;cell.append(frame,caption);grid.append(cell)
   // syncChat re-enables chat buttons after Stop. A verified child can
   // show the preview, but its actions require a matching final receipt.
   targets.push(()=>{
    const opener=make('button','','brFrame')
    opener.onclick=()=>{if(!busy)galleryView.preview(data,photos,photo.slot,opener)}
    opener.setAttribute('aria-label','Preview '+image.alt)
    opener.append(image);frame.replaceWith(opener)
   })
  }
  if(photos.length)box.append(grid,quiet('JPEG previews saved locally. Check attribution and license before reuse.'))
  else box.append(quiet('No pictures were confirmed.'))
  box.append(buttons)
  return ()=>{
   for(const enable of targets)enable()
   if(photos.length)addButton(buttons,'Open folder ↗',()=>{if(!busy)reveal(data.folder)})
   if(data.timeline_version===1)window.attachGalleryReplay?.(buttons,data,tones,workers)
  }
 }
 function finishedPapers(box,data){
  const list=make('ol','','brPapers'),buttons=line('','brBar'),bookmarks=new Set()
  box.append(quiet(data.abstracts+' abstract excerpts · '+data.metadata_only+' metadata only. Publication claims remain unchecked.'))
  if(!data.sources.length){box.append(quiet('No indexed records found.'));return}
  for(const s of data.sources){
   const item=make('li'),title=make('h4',plain(s.title)),byline=quiet(plain(s.authors)+' · '+s.year+' · '+s.provider)
   title.dir=byline.dir='auto'
   item.append(title,byline)
   if(s.kind==='abstract'){
    const excerpt=make('blockquote',plain(s.excerpt))
    excerpt.dir='auto';item.append(excerpt)
   }else item.append(quiet('Metadata only'))
   const foot=line('','brBar'),doi=make('code',s.url)
   const save=addButton(foot,'Bookmark',()=>{
    if(bookmarks.has(s.id))bookmarks.delete(s.id);else bookmarks.add(s.id)
    save.setAttribute('aria-pressed',String(bookmarks.has(s.id)))
    save.textContent=bookmarks.has(s.id)?'Bookmarked':'Bookmark'
   })
   save.setAttribute('aria-pressed','false')
   const info=make('details')
   info.append(make('summary','DOI and index details'),doi,make('pre',s.locator+'\nSHA-256 · '+s.digest))
   foot.append(info);item.append(foot);list.append(item)
  }
  list.tabIndex=0;list.setAttribute('aria-label','Papers in this search')
  box.append(list,buttons)
  return ()=>window.attachResearchActions?.(buttons,data,()=>[...bookmarks])
 }
 function lane(root,job,index,active,offset,memberState){
  const item=make('details','','brLane'),summary=make('summary'),counter=make('span',String(index+1),'brIndex')
  const topic=make('strong',job.query),meta=make('span',names[job.tool]+' · '+job.count,'brMeta')
  const state=make('span','Waiting','brState'),body=line('','brBody')
  topic.dir='auto';topic.title=job.query
  const strip=make('span','','brStrip')
  strip.setAttribute('aria-hidden','true')
  summary.append(counter,topic,strip,meta,state);item.append(summary,body);root.append(item)
  item.open=index===0||root.dataset.count==='2'
  let step,workers=0,run='',finished=false,result,enable
  const progress=s=>{state.textContent=s;memberState.textContent=s}
  const photos=job.tool==='photos'
  const tones=photos?galleryView.tones.slice(offset).concat(galleryView.tones.slice(0,offset)):null
  const providers=new Map()
  body.append(quiet('Waiting for approval and available workers.'))
  function start(n){
   if(finished||workers||!int(n,capacity(job)))return
   workers=n;body.replaceChildren();item.dataset.state='live'
   meta.textContent=names[job.tool]+' · '+workers+(workers===1?' worker':' workers')
   progress('Starting')
   if(photos)step=photosView(body,job,active,progress,index,tones)
   else{
    const labels=line('','brProviders')
    for(const provider of ['Crossref','OpenAlex']){
     const label=line('Waiting')
     const cell=line('')
     cell.append(make('b',provider),label)
     labels.append(cell);providers.set(provider,label)
    }
    body.append(labels)
   }
  }
  function update(d){
   if(!workers||finished||!validID(d?.run)||run&&run!==d.run)return
   if(photos){if(!step.update(d,workers))return}
   else{
    const label=providers.get(d.provider)
    if(!label||label.dataset.done||!['fetch','read','failed'].includes(d.stage)||!int(d.count,100,0))return
    label.textContent=d.stage==='fetch'?'Searching':d.stage==='read'?d.count+' index records':'Unavailable'
    if(d.stage!=='fetch')label.dataset.done='yes'
    const returned=[...providers.values()].filter(n=>n.dataset.done).length
    progress(returned===2?'Checking results':returned?'1 of 2 returned':'Collecting')
   }
   run=d.run
  }
  function valid(r,cap){
   if(!r||r.index!==index||r.tool!==job.tool||!int(r.workers,Math.min(cap,capacity(job)))||workers&&r.workers!==workers)return false
   const d=r.data
   if(!d)return d===null&&typeof r.error==='string'&&!!r.error.trim()
   if(r.error!=null||!validAnchor(d.anchor)||run&&run!==d.anchor.run)return false
   if(!photos)return !!window.researchValid?.(d,job.query,job.count,run)
   return d.query===job.query&&d.count===job.count&&d.folder==='photos-'+d.anchor.run&&Array.isArray(d.photos)&&
    d.photos.length<=job.count&&new Set(d.photos.map(p=>p?.hash)).size===d.photos.length&&
    d.photos.every((p,i)=>p?.slot<job.count&&(!i||p.slot>d.photos[i-1].slot)&&photoOK(p,p.slot,r.workers))
  }
  function finish(r){
   if(finished)return
   finished=true;result=r
   step?.dispose();step=null;body.replaceChildren()
   const d=r?.data
   if(!d){
    progress(r?'Unavailable':'Unconfirmed')
    item.dataset.state='issue'
    body.append(quiet(r?'No confirmed results. Review the topic and retry this search.':'No confirmed result received.'))
    return
   }
   const n=photos?d.photos.length:d.abstracts
   const full=n===job.count&&d.complete!==false
   progress(n+' of '+job.count+(photos?' saved':' abstracts'))
   item.dataset.state=full?'returned':'issue'
   meta.textContent=names[job.tool]+' · '+r.workers+(r.workers===1?' worker':' workers')
   enable=photos?finishedPhotos(body,d,r.workers,tones):finishedPapers(body,d)
   if(photos)for(const photo of d.photos.slice(0,3))strip.append(thumb(photo))
   links(body,names[job.tool]+' · '+job.query,d.anchor)
  }
  return {start,update,valid,finish,
   jump(){
    item.open=true
    summary.focus({preventScroll:true})
    summary.scrollIntoView({block:'start'})
   },
   get terminal(){return finished},
   get complete(){return ['returned','confirmed'].includes(item.dataset.state)},
   get result(){return result},
   get workers(){return workers},
   approve(){if(this.complete)item.dataset.state='confirmed';enable?.();enable=null}
  }
 }
 function navigation(host,lanes,jobs){
  const ready=lanes.filter(row=>row.result?.data)
  if(ready.length<2)return
  const bar=line('','brJump')
  bar.setAttribute('role','group')
  bar.setAttribute('aria-label','Jump to results')
  for(const row of ready){
   const {index,tool,data}=row.result,name=names[tool]
   const count=tool==='photos'?data.photos.length:data.sources.length
   const duplicate=ready.some(l=>l!==row&&l.result.tool===tool)
   const topic=jobs[index].query
   const title=(duplicate?(index+1)+' · ':'')+name
   const button=addButton(bar,title,row.jump)
   button.append(make('span',String(count)))
   button.setAttribute('aria-label','Jump to '+title+' · '+topic+' · '+count+' results')
   button.title=topic
  }
  host.prepend(bar)
 }
 // Native final results must agree with any already displayed child report.
 function equal(a,b){
  if(a===b)return true
  if(!a||!b||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false
  const keys=Object.keys(a)
  return keys.length===Object.keys(b).length&&keys.every(k=>Object.hasOwn(b,k)&&equal(a[k],b[k]))
 }
 async function execute(request,host,status){
  const {id,jobs}=request,stamp=stopGeneration
  const cap=Math.min(request.workers||12,jobs.reduce((n,j)=>n+capacity(j),0))
  // Match the reviewed native allocation without using a projected worker
  // count as a progress observation. Only a real start event sets activity.
  const allocations=jobs.map(()=>1)
  let spare=cap-jobs.length
  while(spare>0)for(const [i,j] of jobs.entries())if(spare&&allocations[i]<capacity(j)){
   allocations[i]++;spare--
  }
  const active=()=>!ended&&stamp===stopGeneration&&host.isConnected
  let ended=false,unsubscribe,parent
  const members=$('members'),prior=[...members.children],was=$('howMany').textContent
  members.replaceChildren();text('howMany','Review required')
  const lanes=jobs.map((j,i)=>{
   member('read'+i,names[j.tool]+' · '+(i+1),j.query,['mint','lilac','sky','peach'][i],'Waiting')
   const offset=allocations.slice(0,i).reduce((n,v)=>n+v,0)
   return lane(host,j,i,active,offset,$('statusread'+i))
  })
  const roster=members.firstElementChild
  function restoreRoster(){
   if(members.firstElementChild===roster){members.replaceChildren(...prior);text('howMany',was)}
  }
  function stopping(){
   if(ended||stamp===stopGeneration)return
   restoreRoster()
   for(const row of lanes)row.finish()
   status.textContent='Stop requested. Sent searches may have reached their providers.'
  }
  function progress(){
   const running=lanes.reduce((n,l)=>n+(l.terminal?0:l.workers),0)
   const answered=lanes.filter(l=>l.terminal).length
   if(members.firstElementChild===roster)text('howMany',running?cap+' worker limit':'Checking results')
   status.textContent=answered+' of '+jobs.length+' searches returned'+(running?' · '+running+' worker'+(running===1?'':'s')+' assigned':'')
  }
  function event({payload:e}){
   if(!active()||e?.id!==id||!int(e.index,jobs.length-1,0)||jobs[e.index].tool!==e.tool)return
   const row=lanes[e.index]
   if(row.terminal||e.workers!=null&&e.workers!==allocations[e.index])return
   if(e.stage==='start'){
    if(e.workers!==allocations[e.index]||lanes.reduce((n,l)=>n+(l.terminal?0:l.workers),0)+e.workers>cap)return
    row.start(e.workers);progress()
   }else if(e.stage==='update')row.update(e.detail)
   else if(e.stage==='finish'&&e.result?.workers===allocations[e.index]&&row.valid(e.result,cap)){
    row.finish(e.result);progress()
   }
  }
  function agreed(r){
   const a=r?.anchor
   if(r?.id!==id||r.workers!==cap||!validAnchor(a)||a.count!==2+2*jobs.length||
     !Array.isArray(r.results)||r.results.length!==jobs.length)return false
   const nonces=new Set([a.nonce]),runs=new Set([a.run])
   return lanes.every((row,i)=>{
    const outcome=r.results[i],child=outcome?.data?.anchor
    if(outcome?.workers!==allocations[i]||!row.valid(outcome,r.workers)||row.result&&!equal(row.result,outcome))return false
    if(child){
     if(child.public_key!==a.public_key||nonces.has(child.nonce)||runs.has(child.run))return false
     nonces.add(child.nonce);runs.add(child.run)
    }
    return true
   })
  }
  $('stop').addEventListener('click',stopping)
  try{
   unsubscribe=await window.__TAURI__.event.listen('read-step',event)
   if(!active()||current!=='chat')return false
   const r=await invoke('parallel_read',{request})
   if(!active()||!agreed(r))return false
   parent=r
   lanes.forEach((row,i)=>row.finish(r.results[i]))
   const receipt=links(host,'Search plan',r.anchor)
   addButton(receipt,'Open plan records ↗',()=>{if(!busy)reveal('reads-'+r.anchor.run)})
   for(const row of lanes)row.approve()
   navigation(host,lanes,jobs)
   return true
  }catch{return false}
  finally{
   ended=true
   $('stop').removeEventListener('click',stopping)
   unsubscribe?.()
   for(const row of lanes)row.finish()
   restoreRoster()
   if(parent){
    const count=lanes.filter(l=>l.complete).length
    status.classList.toggle('complete',count===jobs.length)
    status.textContent=count===jobs.length?'All requested results returned':count+' of '+jobs.length+' targets met · Check incomplete searches'
   }else{
    const stopped=stamp!==stopGeneration,child=lanes.some(l=>l.result?.data)
    status.textContent=(stopped?'Stopped. Sent searches may have reached their providers. ':'')+(child?'Individual results only. The full plan was not confirmed.':
     'No confirmed results. Check Windows approval before trying again.')
   }
  }
 }
 function validTopic(q,photos){
  if(Array.from(q).length<(photos?1:2)||Array.from(q).length>(photos?88:120)||q.split(' ').length>(photos?12:16)||
    !/^[\p{L}\p{N}][\p{L}\p{N} '’\-]*$/u.test(q)||!/\p{L}/u.test(q)||/\d{6}|  /.test(q)||
    q.split(' ').some(w=>Array.from(w).length>(photos?48:40)||!photos&&['AND','OR','NOT'].includes(w)))return false
  const denied=photos?['porn','nsfw','nude','nudes']:['credential','ghp','email','localhost','clipboard','inbox','my']
  denied.push('password','passphrase','credentials','apikey','bearer','secret','private','token','sk','ssn','mailto')
  return !q.toLowerCase().split(/[^\p{L}\p{N}]+/u).some(w=>denied.includes(w))
 }
 window.prepareParallelRead=({jobs=[],workers=0},panel)=>{
  const {node,status}=panel
  status.setAttribute('role','status')
  if(!Array.isArray(jobs)||!int(jobs.length,4)||!int(workers,12,0)||jobs.some(j=>typeof j?.tool!=='string'||!Object.hasOwn(names,j.tool)||typeof j.query!=='string')){
   status.textContent='Choose one to four public searches. No search started.'
   return
  }
  // The composer can still show its previous draft size after submit.
  // Only reset a single idle row; never overwrite another task's roster.
  const idle=$('members').firstElementChild
  if(!busy&&idle&&!idle.nextElementSibling&&idle.lastElementChild?.textContent==='Idle'&&
    /^\d+ workers?$/.test($('howMany').textContent)){
   const solo=$('mode').value==='single',n=$('size').value
   text('howMany',solo?'Solo':$('recommend').checked?'Recommended':n+(n==='1'?' agent':' agents'))
  }
  let pending=false
  const group=make('section','','batchRead'),form=line('','brPlan'),head=line('','brBar')
  group.setAttribute('aria-label','Public searches')
  const cap=make('select'),team=make('label','Workers','brLimit')
  cap.add(new Option('Auto','0'))
  for(let i=1;i<=12;i++)cap.add(new Option(String(i),String(i)))
  cap.value=String(workers);team.append(cap)
  head.append(make('h3','Search plan'),team)
  const rows=line('','brRows'),summary=quiet(''),scope=quiet(''),controls=line('','brBar'),error=line('','brError')
  error.setAttribute('role','alert')
  const add=addButton(controls,'+ Add search',()=>{if(!pending&&!busy&&fields.length<4)addRow({tool:'photos',query:'',count:1}).focus()})
  const submit=addButton(controls,'Review in Windows…',start,'primary')
  const fields=[]
  function refresh(){
   error.textContent=''
   add.hidden=fields.length===4
   let pictures=0,papers=0,needed=0
   const services=new Set()
   fields.forEach(({number,remove,query,type,count},i)=>{
    const photos=type.value==='photos',n=count.valueAsNumber
    number.textContent=String(i+1)
    remove.hidden=fields.length===1
    remove.setAttribute('aria-label','Remove search '+(i+1))
    type.setAttribute('aria-label','Search type '+(i+1))
    query.setAttribute('aria-label','Public topic '+(i+1))
    count.setAttribute('aria-label',(photos?'Pictures':'Abstract target')+' for search '+(i+1))
    count.max=String(limit(type.value))
    services.add(photos?'Wikimedia Commons receives picture topics. Previews are saved on this PC.':'Crossref and OpenAlex receive paper topics and search sizes. Abstract excerpts only.')
    if(!int(n,limit(type.value)))return
    if(photos)pictures+=n;else papers+=n
    needed+=photos?n:2
   })
   scope.textContent=[...services].join(' ')+' Windows asks once before any search. Leave out private details.'
   const totals=[]
   if(pictures)totals.push(pictures+(pictures===1?' picture':' pictures'))
   if(papers)totals.push(papers+(papers===1?' abstract requested':' abstracts requested'))
   const n=Math.min(needed,Number(cap.value)||12)
   if(n)totals.push('Up to '+n+(n===1?' worker':' workers')+' across all searches')
   summary.textContent=totals.join(' · ')
  }
  function addRow(job){
   const row=line('','brRow'),number=make('span','','brIndex'),type=make('select')
   for(const [k,v] of Object.entries(names))type.add(new Option(v,k))
   type.value=job.tool
   const query=make('input'),count=make('input')
   query.type='text';query.value=job.query;query.autocomplete='off';query.placeholder='Public topic'
   count.type='number';count.min='1';count.step='1';count.value=String(job.count)
   const remove=make('button','×','brRemove')
   const f={number,remove,type,query,count}
   row.append(number,type,query,count,remove)
   rows.append(row);fields.push(f)
   for(const input of [type,query,count])input.oninput=refresh
   remove.onclick=()=>{
    if(pending||busy||fields.length<2)return
    const i=fields.indexOf(f)
    if(i===-1)return
    fields.splice(i,1);row.remove();refresh()
    fields[Math.min(i,fields.length-1)].query.focus()
   }
   refresh();return query
  }
  cap.onchange=refresh
  for(const job of jobs)addRow(job)
  function warn(message,field){error.textContent=message;field.focus()}
  function edit(){
   if(pending||busy||!group.isConnected||current!=='chat')return
   status.textContent='Review public searches';status.classList.remove('complete')
   form.hidden=false;refresh()
   fields[0].query.focus({preventScroll:true})
   form.scrollIntoView({block:form.clientHeight>$('stream').clientHeight?'start':'nearest'})
  }
  async function start(){
   if(pending||busy||scanning||form.hidden||current!=='chat'||!group.isConnected)return
   const picked=[],seen=new Set(),totals={photos:0,research:0}
   for(const f of fields){
    const query=f.query.value.trim(),count=f.count.valueAsNumber,tool=f.type.value
    const photos=tool==='photos',key=tool+' '+query.toLowerCase()
    if(!Object.hasOwn(names,tool)||!validTopic(query,photos))
     return warn('Use a public topic with letters, short numbers, spaces, apostrophes or hyphens. Leave out links and private details.',f.query)
    if(seen.has(key))return warn('This search is already in the plan. Change the topic or remove the duplicate.',f.query)
    if(!int(count,limit(tool)))return warn('Choose between 1 and '+limit(tool)+(photos?' pictures.':' abstracts.'),f.count)
    totals[tool]+=count
    if(totals[tool]>limit(tool))return warn('The whole plan can include up to 12 pictures and 60 abstracts.',f.count)
    seen.add(key);picked.push({tool,query,count})
   }
   if(totals.photos&&!window.galleryView?.dispatch||totals.research&&!window.researchValid)
    return warn('Search controls are unavailable. Reopen the application.',submit)
   const request={id:requestID(),workers:Number(cap.value),jobs:picked}
   const host=line('','brRun')
   host.dataset.count=String(picked.length)
   pending=true;form.hidden=true;form.after(host)
   status.textContent='Waiting for Windows approval…'
   status.classList.remove('complete')
   await action('Reading public sources',async()=>{
    text('scope','Public topics only · No files, credentials or conversation history attached.')
    await execute(request,host,status)
   })
   pending=false
   if(!group.isConnected)return
   const toolbar=line('','brBar')
   const revise=addButton(toolbar,'Edit searches',()=>{
    if(pending||busy)return
    for(const lane of host.querySelectorAll('details'))lane.open=false
    toolbar.remove();edit()
   })
   host.append(toolbar)
   if(current==='chat'&&[document.body,submit].includes(document.activeElement)){
    ;(host.querySelector('.brJump button, summary')||revise).focus({preventScroll:true})
   }
  }
  form.append(head,rows,summary,scope,error,controls)
  group.append(form);node.append(group);edit()
 }
}
