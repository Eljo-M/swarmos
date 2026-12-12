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
 function output(result,receipt,dialog){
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
  return box
 }
 window.attachResearchActions=(area,r,getSavedIds)=>{
  const all=r.sources.map(s=>s.id),history=[]
  const open=addButton(area,'Export…',()=>{
   const active=()=>current==='chat'&&open.isConnected&&!open.closest('[hidden]')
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
    const selected=bookmarks?getSavedIds():all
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
      const plan=await invoke('research_preview',{run:r.run,ids:selected})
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
     for(const h of history)archive.append(output(h.result,h.receipt,dialog))
     body.append(archive)
    }
    focus(select)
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
    const digest=make('details','','rxApproval')
    digest.append(make('summary','Export plan SHA-256'),make('code',plan.hash))
    body.append(digest)
    const controls=line('','rxBar')
    addButton(controls,'Save three files',()=>write(plan,controls),'primary')
    addButton(controls,'Change sources',()=>choices())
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
    history.unshift({result,receipt})
    open.textContent='Exports · '+history.length
    if(!active()||!dialog.open)return dialog.close()
    const card=output(result,receipt,dialog)
    message.textContent=''
    body.replaceChildren(card)
    addButton(card.querySelector('.rxBar'),'New export',()=>choices())
    focus(card.querySelector('button'))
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
