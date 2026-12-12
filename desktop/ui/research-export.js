// SPDX-License-Identifier: MIT
// A preview only reads the signed local collection. Writing requires a second
// action bound to its original run, selection and reviewed plan hash.
'use strict'
{
 const files=['Study.pdf','Briefing.pptx','Evidence.xlsx']
 const steps={render:'Rendering',verified:'Bytes verified',failed:'Failed'}
 const plain=s=>s.replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�')
 const sha=s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
 const short=(s,n)=>typeof s==='string'&&!!s.trim()&&Array.from(s).length<=n
 const note=s=>make('p',s,'rxNote')
 const same=(a,b)=>Array.isArray(a)&&a.length===b.length&&a.every((id,i)=>id===b[i])
 // Only the latest local export can be rendered. Keep an opaque run id,
 // never the deck, DOM or collection, outside the conversation.
 let latestDeck=null
 const validTotal=n=>Number.isInteger(n)&&n>=1&&n<=20
 function validSlides(result,source){
  const a=result?.anchor,list=result?.files
  return a?.v===1&&typeof a.run==='string'&&/^[a-f0-9]{32}$/.test(a.run)&&
   a.run!==source.anchor.run&&a.run!==source.source_run&&receiptFields(a)&&
   a.public_key===source.anchor.public_key&&result.source_run===source.anchor.run&&
   result.source_hash===source.files.find(f=>f.name==='Briefing.pptx').hash&&
   result.folder==='slides-'+a.run&&result.width===1600&&result.height===900&&
   Array.isArray(list)&&validTotal(list.length)&&a.count===list.length+4&&
   list.every((file,i)=>file?.name==='Slide-'+String(i+1).padStart(2,'0')+'.png'&&
    sha(file.hash)&&Number.isSafeInteger(file.bytes)&&file.bytes>0&&file.bytes<=8388608)&&
   new Set(list.map(f=>f.hash)).size===list.length
 }
 // The native reader verifies the pinned manifest, chain and actual PNG.
 // Before handing those bytes to WebView, also match the exact selected file,
 // header, dimensions and digest. Never resolve filenames into paths or URLs.
 async function checkedSlide(r,slide,data){
  const file=r.files[slide-1],a=data?.anchor
  if(!file||!receiptFields(a)||!['v','count','run','nonce','final_hash','public_key'].every(k=>a[k]===r.anchor[k])||
     data.source_run!==r.source_run||data.source_hash!==r.source_hash||data.slide!==slide||data.total!==r.files.length||
     data.width!==1600||data.height!==900||!['name','bytes','hash'].every(k=>file[k]===data.file?.[k])||
     typeof data.image!=='string'||data.image.length!==4*Math.ceil(file.bytes/3))throw Error()
  const raw=atob(data.image)
  if(raw.length!==file.bytes||btoa(raw)!==data.image||!raw.startsWith('\x89PNG\r\n\x1a\n'))throw Error()
  const bytes=new Uint8Array(raw.length)
  for(let i=0;i<raw.length;i++)bytes[i]=raw.charCodeAt(i)
  const digest=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),b=>b.toString(16).padStart(2,'0')).join('')
  if(digest!==file.hash)throw Error()
  const view=new DataView(bytes.buffer),seen=new Set()
  let palette=0,pixels=0
  for(let i=8;i+12<=raw.length;){
   const n=view.getUint32(i),tag=raw.slice(i+4,i+8),j=i+8
   if(n>raw.length-i-12)throw Error()
   if(i===8){
    if(tag!=='IHDR'||n!==13||view.getUint32(j)!==1600||view.getUint32(j+4)!==900||
       bytes[24]!==8||![2,3,6].includes(bytes[25])||bytes[26]||bytes[27]||bytes[28])throw Error()
   }else if(tag==='IDAT'){
    if(bytes[25]===3&&!palette)throw Error()
    pixels+=n
   }else if(tag==='IEND'){
    if(n||!pixels||i+12!==raw.length)throw Error()
    return 'data:image/png;base64,'+data.image
   }else{
    if(seen.has(tag)||pixels)throw Error()
    seen.add(tag)
    if(tag==='PLTE'){
     if(bytes[25]!==3||n<3||n>768||n%3)throw Error()
     palette=n/3
    }else if(!({sRGB:!palette&&n===1&&bytes[j]<=3,pHYs:n===9&&bytes[j+8]<=1,
      gAMA:!palette&&n===4&&view.getUint32(j)!==0,cHRM:!palette&&n===32,
      bKGD:palette?n===1&&bytes[j]<palette:n===6&&!bytes[j]&&!bytes[j+2]&&!bytes[j+4]})[tag])throw Error()
   }
   i+=n+12
  }
  throw Error()
 }
 // One local read at a time, including across close/reopen. There is no
 // persistent thumbnail cache. Changing slides discards the previous image.
 let pendingSlide=null
 function inspectSlides(r,parent,trigger){
  if(busy||!parent.open||!trigger.isConnected||document.querySelector('.rxViewer[open]'))return
  const viewer=make('dialog','','rxViewer'),header=line('','rxBar'),title=make('h2','Slide inspection')
  const frame=line('','rxFrame'),controls=line('','rxBar'),jump=make('select'),msg=make('p','','rxNote')
  const digest=make('details','','rxFileInfo'),filename=make('summary'),hash=make('code')
  viewer.setAttribute('aria-label','Inspect PowerPoint images')
  msg.setAttribute('role','status')
  header.append(title)
  const back=addButton(header,'Back',()=>viewer.close())
  const prev=addButton(controls,'Previous',()=>load(index-1))
  jump.setAttribute('aria-label','Choose slide')
  r.files.forEach((_,i)=>jump.add(new Option('Slide '+(i+1)+' of '+r.files.length,String(i+1))))
  controls.append(jump)
  const next=addButton(controls,'Next',()=>load(index+1))
  const zoom=addButton(controls,'Actual size',()=>{
   const full=frame.classList.toggle('rxFull')
   zoom.textContent=full?'Fit':'Actual size'
   frame.scrollTo(0,0)
   if(full)frame.focus()
  })
  const retry=addButton(controls,'Check again',()=>load(index))
  frame.tabIndex=0;frame.setAttribute('role','region')
  frame.setAttribute('aria-label','Slide image. Use arrow keys to pan at actual size.')
  digest.append(filename,hash)
  viewer.append(header,controls,frame,msg,digest)
  document.body.append(viewer)
  let index=1,img=null,reading=false,revision=0
  const active=()=>viewer.open&&parent.open&&trigger.isConnected&&current==='chat'
  function clear(){
   img?.removeAttribute('src');img=null;frame.replaceChildren()
   frame.classList.remove('rxFull');zoom.textContent='Actual size'
   frame.scrollTo(0,0);digest.hidden=true;digest.open=false
  }
  function sync(){
   prev.disabled=reading||index<=1;next.disabled=reading||index>=r.files.length
   jump.disabled=reading;zoom.disabled=!img||reading;retry.hidden=!!img||reading
  }
  async function load(slide){
   if(!active()||reading||!validTotal(slide)||slide>r.files.length)return
   const seq=++revision
   reading=true;index=slide;jump.value=String(slide)
   clear();sync()
   msg.textContent='Checking the saved slide against its receipt…'
   const fresh=()=>active()&&revision===seq
   async function read(){
    if(!fresh())return
    const data=await invoke('powerpoint_slide',{run:r.anchor.run,slide})
    if(!fresh())return
    const src=await checkedSlide(r,slide,data)
    if(!fresh())return
    img=new Image()
    img.alt='Rendered PowerPoint slide '+slide+' of '+r.files.length
    img.src=src
    await img.decode()
    if(!fresh())return
    if(img.naturalWidth!==1600||img.naturalHeight!==900)throw Error()
    frame.append(img)
    const f=r.files[slide-1]
    filename.textContent=f.name+' · '+f.bytes.toLocaleString()+' bytes'
    hash.textContent='SHA-256 · '+f.hash
    digest.hidden=false
    msg.textContent='Slide '+slide+' matches the signed file · 1600 × 900. Check layout and content yourself.'
   }
   const task=(pendingSlide||Promise.resolve()).then(read)
   const settled=task.catch(()=>{})
   pendingSlide=settled
   try{await task}
   catch{
    if(fresh()){
     clear()
     msg.textContent='Slide '+slide+' could not be verified. Check the original export or try again. No image is shown.'
    }
   }finally{
    if(pendingSlide===settled)pendingSlide=null
    if(fresh()){reading=false;sync()}
    else if(viewer.open)viewer.close()
   }
  }
  jump.onchange=()=>load(Number(jump.value))
  viewer.onkeydown=e=>{
   if(e.ctrlKey||e.altKey||e.metaKey||e.shiftKey||e.target===jump||
      e.target===frame&&frame.classList.contains('rxFull'))return
   const target={ArrowLeft:index-1,ArrowRight:index+1,Home:1,End:r.files.length}[e.key]
   if(Number.isInteger(target)){e.preventDefault();if(target!==index)load(target)}
  }
  const leave=()=>{if(viewer.open)viewer.close()}
  parent.addEventListener('close',leave)
  viewer.onclose=()=>{
   revision++;clear();viewer.remove();parent.removeEventListener('close',leave)
   if(parent.open&&trigger.isConnected)trigger.focus({preventScroll:true})
  }
  viewer.showModal();back.focus();load(1)
 }
 function slidesOutput({report,receipt},dialog){
  const section=make('section','','rxSlides')
  const files=make('details'),bar=line('','rxBar')
  files.append(make('summary','Checked PNG files · '+report.files.length))
  for(const file of report.files){
   files.append(note(file.name+' · '+file.bytes.toLocaleString()+' bytes'),make('code','SHA-256 · '+file.hash))
  }
  const inspect=addButton(bar,'Inspect slides',()=>inspectSlides(report,dialog,inspect),'primary')
  inspect.setAttribute('aria-haspopup','dialog')
  addButton(bar,'Open images ↗',()=>reveal(report.folder))
  addButton(bar,'Slides receipt',()=>{dialog.close();openReceipt(receipt)})
  section.append(make('b','Rendered with PowerPoint'),note('1600 × 900 per image. Inspect the images to check slide layout.'),files,bar)
  return section
 }
 function slidesOffer(item,dialog,render){
  const box=make('section','','rxSlides')
  box.append(make('b','Slide images'),note('Close desktop PowerPoint first. After Windows confirmation, a new hidden session reads Briefing.pptx and saves 1600 × 900 PNGs in a separate folder. PowerPoint may show prompts or use its own services.'))
  addButton(box,'Render slides with PowerPoint',()=>render(item,box))
  return box
 }
 function validPlan(p,r,ids){
  return p?.run===r.run&&same(p.ids,ids)&&p.topic===r.query&&sha(p.hash)&&
   p.date===new Date(r.retrieved_utc_ms).toISOString().slice(0,10)&&
   Array.isArray(p.findings)&&p.findings.length<=6&&p.findings.every(f=>short(f?.title,70)&&short(f.text,280)&&
    Array.isArray(f.citations)&&f.citations.length&&f.citations.length<=5&&f.citations.every(id=>ids.includes(id)))&&
   Array.isArray(p.cautions)&&p.cautions.length<=4&&p.cautions.every(s=>short(s,200))
 }
 function validExport(result,plan){
  const a=result?.anchor
  return a?.v===1&&a.count===11&&typeof a.run==='string'&&/^[a-f0-9]{32}$/.test(a.run)&&a.run!==plan.run&&
   receiptFields(a)&&result.source_run===plan.run&&result.plan_hash===plan.hash&&
   result.folder==='research-'+a.run&&Array.isArray(result.files)&&result.files.length===3&&
   files.every(name=>result.files.some(f=>f?.name===name&&sha(f.hash)&&Number.isSafeInteger(f.bytes)&&f.bytes>0))
 }
 function approvedSources(r,ids){
  return ids.map(id=>r.sources.find(s=>s.id===id))
 }
 function citations(sources,heading){
  const detail=make('details','','rxCites')
  detail.append(make('summary',heading+' · '+sources.length))
  for(const s of sources){
   const row=line('')
   row.append(make('b','['+s.id+'] '+plain(s.title)),note(plain(s.authors)+' · '+s.year+' · '+s.provider),
    make('code',s.url))
   if(s.kind==='abstract')row.append(make('blockquote',plain(s.excerpt)))
   else row.append(note('Metadata only'))
   detail.append(row)
  }
  return detail
 }
 function output(item,dialog,render){
  const {result,receipt,slides}=item
  const box=make('section','','rxResult')
  box.append(make('h3','Files saved'),note('All three files passed readback. The signed record covers the export. It does not establish that publication claims are true.'))
  for(const name of files){
   const f=result.files.find(file=>file.name===name),detail=make('details')
   detail.append(make('summary',name+' · '+f.bytes.toLocaleString()+' bytes'),make('code','SHA-256 · '+f.hash))
   box.append(detail)
  }
  box.append(make('code',result.folder))
  const actions=line('','rxBar')
  addButton(actions,'Open folder ↗',()=>reveal(result.folder),'primary')
  addButton(actions,'Export receipt',()=>{dialog.close();openReceipt(receipt)})
  box.append(actions)
  if(slides)box.append(slidesOutput(slides,dialog))
  else if(render&&latestDeck===result.anchor.run)box.append(slidesOffer(item,dialog,render))
  return box
 }
 window.attachResearchActions=(area,r,getSavedIds,link=null)=>{
  const all=r.sources.map(s=>s.id),history=[]
  const open=addButton(area,'Export…',()=>{
   const active=()=>current==='chat'&&open.isConnected&&!open.closest('[hidden]')&&(!link||link.active())
   if(link&&history.length){
    if(!busy&&current==='chat'&&open.isConnected&&!document.querySelector('dialog[open]'))openReceipt(history[0].receipt)
    return
   }
   if(busy||scanning||!active()||document.querySelector('dialog[open]'))return
   const dialog=make('dialog','','researchExport')
   dialog.setAttribute('aria-label','Export research')
   const head=line('','rxBar'),heading=make('h2','Export research')
   head.append(heading)
   const close=addButton(head,'Close',()=>dialog.close())
   const intro=note(plain(r.query)),body=line('','rxBody'),message=line('','rxMessage')
   message.setAttribute('role','status')
   dialog.append(head,intro,body,message)
   let pending=false,writing=false,bookmarks=false,revision=0
   const focus=target=>{dialog.scrollTop=0;target.focus({preventScroll:true})}
   function ids(){
    const selected=!link&&bookmarks?getSavedIds():all
    return selected.filter((id,i)=>all.includes(id)&&(!i||id>selected[i-1]))
   }
   function choices(warning=''){
    if(writing)return
    revision++;pending=false;message.textContent=warning
    const count=getSavedIds().length
    if(!count)bookmarks=false
    const select=make('select')
    select.setAttribute('aria-label','Sources to export')
    select.add(new Option('All sources · '+all.length,'all'))
    select.add(new Option('Bookmarked · '+count,'saved'))
    select.options[1].disabled=!count
    select.disabled=!!link
    select.value=bookmarks?'saved':'all'
    const scope=note('')
    function changed(){
     bookmarks=select.value==='saved'
     const sources=approvedSources(r,ids()),abstracts=sources.filter(s=>s.kind==='abstract').length
     scope.textContent=abstracts+' with abstract excerpts · '+(sources.length-abstracts)+' metadata only. Filters and review marks do not change this selection.'
    }
    select.onchange=changed;changed()
    const controls=line('','rxBar')
    const preview=addButton(controls,'Review export',async()=>{
     if(pending||writing||busy||!dialog.open||!preview.isConnected)return
     if(!active())return dialog.close()
     const selected=ids(),seq=revision
     if(!selected.length)return choices('Choose at least one source.')
     pending=true;select.disabled=preview.disabled=true
     message.textContent='Checking local sources…'
     try{
      const plan=await invoke('research_preview',{run:r.run,ids:selected,...(link?{binding:link.binding}:{})})
      if(!dialog.open||seq!==revision)return
      if(!active())return dialog.close()
      if(!same(ids(),selected)||!validPlan(plan,r,selected))throw Error()
      pending=false;review(plan)
     }catch{
      if(dialog.open&&seq===revision)choices('Could not verify the preview. Check your selection or collect fresh sources.')
     }
    },'primary')
    body.replaceChildren(make('h3','Choose sources'),select,scope,note('Prepare a paper, slide deck and workbook locally. Previewing writes no files and makes no network requests.'),controls)
    if(history.length){
     const archive=make('details','','rxHistory')
     archive.append(make('summary','Previous exports · '+history.length))
     archive.firstChild.onclick=e=>{if(writing)e.preventDefault()}
     for(const h of history)archive.append(output(h,dialog,renderSlides))
     body.append(archive)
    }
    focus(link?preview:select)
   }
   function review(plan){
    message.textContent=''
    const sources=approvedSources(r,plan.ids),total=sources.filter(s=>s.kind==='abstract').length
    const title=make('h3','Review before writing')
    title.tabIndex=-1
    body.replaceChildren(title,note(plan.date+' · '+total+' abstract excerpts · '+(sources.length-total)+' metadata only'))
    body.append(citations(sources,'Selected sources'))
    const report=line('','rxReport')
    for(const f of plan.findings){
     const item=make('section')
     item.append(make('h4',plain(f.title)),make('p',plain(f.text)),citations(approvedSources(r,f.citations),'Cited sources'))
     report.append(item)
    }
    if(!plan.findings.length)report.append(note('Source inventory only. No findings were produced.'))
    body.append(report)
    if(plan.cautions.length){
     const cautions=line('','rxCautions')
     cautions.append(make('b','Limits of the evidence'))
     for(const s of plan.cautions)cautions.append(make('p',plain(s)))
     body.append(cautions)
    }
    const outputs=make('ul','','rxFiles')
    for(const name of files)outputs.append(make('li',name))
    body.append(note('Save three new files in a separate local folder. No apps open, and no files are sent.'),outputs)
    if(link)body.append(note('For independent checks, save locators.json next to the original search receipt. It includes the public topic, DOIs, indexes, retrieval time and hashes. No abstract text is stored in that list.'))
    const digest=make('details','','rxApproval')
    digest.append(make('summary','Export plan SHA-256'),make('code',plan.hash))
    body.append(digest)
    const controls=line('','rxBar')
    addButton(controls,'Save three files',()=>write(plan,controls),'primary')
    if(!link)addButton(controls,'Change sources',()=>choices())
    body.append(controls)
    focus(title)
   }
   async function write(plan,controls){
    if(!dialog.open||pending||writing||busy||scanning||!controls.isConnected)return
    if(!active())return dialog.close()
    if(!same(ids(),plan.ids))return choices('The selection changed. Review it again.')
    writing=true;close.disabled=true
    const progress=line('','rxProgress')
    const states=files.map(name=>{
     const row=line('','rxBar'),stage=make('span','Queued')
     row.append(make('b',name),stage);progress.append(row)
     return stage
    })
    const stop=stopGeneration
    const cancel=addButton(progress,'Stop',()=>{
     if(stop!==stopGeneration||!writing)return
     $('stop').click();cancel.disabled=true;message.textContent='Stop requested…'
    })
    controls.replaceWith(progress)
    let unlisten,result
    await action('Exporting research',async()=>{
     message.textContent='Preparing documents on this PC…'
     cancel.focus()
     try{
      unlisten=await window.__TAURI__.event.listen('research-export-step',({payload:e})=>{
       if(!writing||stop!==stopGeneration||e?.source_run!==r.run||!Number.isInteger(e.slot)||
          !states[e.slot]||!Object.hasOwn(steps,e.stage))return
       const el=states[e.slot]
       if(el.dataset.done)return
       el.textContent=steps[e.stage]
       if(e.stage!=='render')el.dataset.done='yes'
      })
      if(stop!==stopGeneration||!active()||!dialog.open||!same(ids(),plan.ids))throw Error()
      const response=await invoke('research_export',{run:r.run,ids:plan.ids,approval:plan.hash})
      if(stop!==stopGeneration||!validExport(response,plan)||response.anchor.public_key!==r.anchor.public_key)throw Error()
      result=response
     }catch{
      message.textContent=stop!==stopGeneration?'Export stopped. Check Saved files for partial output.':
       'Export unconfirmed. Check Saved files before reviewing again.'
     }finally{unlisten?.()}
    })
    writing=false;close.disabled=false
    if(!result)return active()?choices(message.textContent):dialog.close()
    const receipt=evidence('Research export · '+plain(r.query),result.anchor)
    const item={result,receipt}
    history.unshift(item)
    latestDeck=result.anchor.run
    open.textContent='Exports · '+history.length
    if(!active()||!dialog.open)return dialog.close()
    const card=output(item,dialog,link?null:renderSlides)
    message.textContent=''
    body.replaceChildren(card)
    if(link){
     open.textContent='Export receipt'
     if(!link.observe(result,receipt))message.textContent='Files saved separately. The plan link could not be verified.'
    }else addButton(card.querySelector('.rxBar'),'New export',()=>choices())
    focus(card.querySelector('button'))
   }
   async function renderSlides(item,box){
    const source=item.result,run=source.anchor.run
    const eligible=()=>active()&&dialog.open&&box.isConnected&&run===latestDeck&&!item.slides
    if(!eligible()||pending||writing||busy||scanning)return
    writing=true
    const controls=Array.from(dialog.querySelectorAll('button:not(:disabled),select:not(:disabled)'))
    for(const control of controls)control.disabled=true
    const stop=stopGeneration
    message.textContent=''
    const progress=line('','rxProgress'),status=line('Waiting for Windows approval…')
    const elapsed=make('small','','rxWait')
    elapsed.setAttribute('aria-live','off')
    let clock
    function endClock(){
     clearInterval(clock);elapsed.textContent=''
    }
    status.setAttribute('role','status')
    progress.append(status,elapsed)
    const cancel=addButton(progress,'Stop',()=>{
     if(stop!==stopGeneration||!writing)return
     $('stop').click();cancel.disabled=true;status.textContent='Stop requested…';endClock()
    })
    box.replaceChildren(progress)
    let unlisten,report,total=0,seen=0,closed=false,ended=false,warning=''
    await action('Rendering slides',async()=>{
     cancel.focus()
     try{
      unlisten=await window.__TAURI__.event.listen('powerpoint-step',({payload:e})=>{
       if(ended||closed||stop!==stopGeneration||!eligible()||e?.source_run!==run||
          !validTotal(e.total)||!Number.isInteger(e.slide)||(total&&total!==e.total))return
       if(e.stage==='opened'&&e.slide===0&&!total){
        total=e.total;status.textContent='PowerPoint opened · '+total+' slides'
       }else if(e.stage==='rendered'&&e.slide>seen&&e.slide<=e.total){
        total=e.total;seen=e.slide;status.textContent='Rendered slide '+seen+' of '+total
        if(seen===total){
         const since=performance.now()
         status.textContent=total+' of '+total+' rendered · Waiting for PowerPoint to close…'
         elapsed.textContent='Images still need a final check. Closing can take a minute.'
         clock=setInterval(()=>{
          if(ended||closed||stop!==stopGeneration||!eligible()){endClock();return}
          const seconds=Math.floor((performance.now()-since)/1000)
          elapsed.textContent=seconds+' s since the last slide. Images still need a final check.'
         },1000)
        }
       }else if(e.stage==='closed'&&e.slide===0){
        total=e.total;closed=true;endClock();status.textContent='PowerPoint closed · Checking images…'
       }
      })
      if(stop!==stopGeneration||!eligible())return
      const response=await invoke('powerpoint_export',{run})
      if(stop!==stopGeneration||!eligible()||!validSlides(response,source)||
         (total&&response.files.length!==total))return
      report=response
     }catch(e){
      if(typeof e==='string'&&e.startsWith('PowerPoint must be closed'))warning='Close desktop PowerPoint before trying again.'
     }finally{ended=true;endClock();unlisten?.()}
    })
    writing=false
    for(const control of controls)control.disabled=false
    if(!eligible())return dialog.close()
    if(report){
     latestDeck=null
     item.slides={report,receipt:evidence('PowerPoint images · '+plain(r.query),report.anchor)}
    }
    const next=report?slidesOutput(item.slides,dialog):slidesOffer(item,dialog,renderSlides)
    if(!report){
     const issue=note(stop!==stopGeneration?'Rendering stopped. Check PowerPoint and any partial images.':
      warning||'Rendering unconfirmed. Check PowerPoint and any partial images before trying again.')
     issue.setAttribute('role','status')
     next.prepend(issue)
    }
    box.replaceWith(next)
    next.querySelector('button').focus()
   }
   dialog.oncancel=e=>{if(writing)e.preventDefault()}
   dialog.onclose=()=>{
    revision++;dialog.remove()
    if(current==='chat'&&open.isConnected&&!document.querySelector('dialog[open]'))open.focus({preventScroll:true})
   }
   document.body.append(dialog);dialog.showModal();choices()
  },'rsExport')
  open.setAttribute('aria-haspopup','dialog')
 }
}
