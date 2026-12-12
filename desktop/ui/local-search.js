// SPDX-License-Identifier: MIT
// This turn never calls a model. A picker grants read access for one search
// and a returned run + ID pair can only request a containing-folder reveal.
'use strict'
{
 const modes={
  names:['Filenames','Name contains','Match literal text in filenames without reading file contents.'],
  text:['In documents','Text to find','Read UTF-8 documents up to 1 MiB each. Only matching line numbers and file hashes are shown.'],
  duplicates:['Duplicates','Filter by filename (optional)','Compare files up to 16 MiB each by size and SHA-256. Leave the filter empty to compare all eligible files.']
 }
 const id=s=>typeof s==='string'&&/^[a-f0-9]{32}$/.test(s)
 const sha=s=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s)
 const number=n=>Number.isSafeInteger(n)&&n>=0
 const clean=s=>typeof s==='string'&&s.length>0&&!/[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/.test(s)
 const component=s=>clean(s)&&!/[\\/:]/.test(s)&&!s.startsWith('.')
 const signed=a=>a?.v===1&&id(a.run)&&a.count===2&&sha(a.public_key)&&sha(a.nonce)&&sha(a.final_hash)
 function valid(r,request,run){
  if(!signed(r?.anchor)||r.anchor.run!==r.run||run&&r.run!==run||r.mode!==request.mode||!component(r.folder)||
    ![r.scanned,r.skipped,r.groups,r.workers,r.total].every(number)||r.workers>(request.workers||4)||
    r.total>r.scanned||r.scanned+r.skipped>4096||typeof r.truncated!=='boolean'||
    !Array.isArray(r.hits)||r.hits.length>200||r.hits.length>r.total||(!r.truncated&&r.hits.length!==r.total)||
    (r.total>0&&!r.hits.length)||r.groups*2>r.total)return false
  const seen=new Set(),groups=new Map(),paths=new Set()
  for(const h of r.hits){
   if(!id(h?.id)||seen.has(h.id)||!clean(h.relative)||!h.relative.split('\\').every(component)||paths.has(h.relative)||
      h.relative.split('\\').at(-1)!==h.name||!request.recursive&&h.relative!==h.name||
      ![h.size,h.worker,h.group,h.count].every(number)||!h.worker||h.worker>r.workers||
      !Array.isArray(h.lines)||(r.mode==='names'?h.digest!=='':!sha(h.digest)))return false
   seen.add(h.id);paths.add(h.relative)
   if(r.mode==='text'){
    if(!h.count||h.lines.length!==Math.min(h.count,8)||h.lines.some((n,i)=>!number(n)||!n||n<=(h.lines[i-1]||0)))return false
   }else if(h.count||h.lines.length)return false
   if(r.mode==='duplicates'){
    if(!h.group||h.group>r.groups)return false
    const group=groups.get(h.group)||{digest:h.digest,size:h.size,count:0}
    if(group.digest!==h.digest||group.size!==h.size)return false
    group.count++;groups.set(h.group,group)
   }else if(h.group||r.groups)return false
  }
  return (r.truncated||groups.size===r.groups)&&[...groups.values()].every(group=>group.count>=2)
 }
 let latest=''
 function row(result,h){
  const item=make('li','','findRow'),body=line('','findMeta'),file=make('bdi',h.name)
  body.append(file)
  if(h.relative!==h.name)body.append(make('bdi',h.relative.slice(0,-h.name.length),'findPath'))
  body.append(line([bytes(h.size),'Worker '+h.worker].join(' · '),'findMinor'))
  if(h.lines.length)body.append(line((h.count===1?'Line ':'Lines ')+h.lines.join(', ')+(h.count>8?' + '+(h.count-8)+' more':''),'findLines'))
  if(h.digest){
   const d=make('details')
   d.append(make('summary','SHA-256'),make('code',h.digest));body.append(d)
  }
  const controls=line('','findHandoff'),message=make('small')
  message.setAttribute('role','status')
  const show=addButton(controls,'Show folder',async()=>{
   if(latest!==result.run){message.textContent='Search again to refresh access.';return}
   if(busy){message.textContent='Wait for the current task to finish.';return}
   if(show.getAttribute('aria-disabled')==='true')return
   show.setAttribute('aria-disabled','true')
   await action('Requesting folder',async()=>{
    message.textContent='Requesting Explorer…'
    try{
     const a=await invoke('local_reveal',{run:result.run,id:h.id})
     if(!signed(a)||a.run===result.run||a.public_key!==result.anchor.public_key)throw Error()
     const proof=evidence('Local search · Explorer request',a)
     message.textContent='Explorer requested. '
     addButton(message,'Receipt',()=>openReceipt(proof))
    }catch{message.textContent='Folder request unconfirmed. Search again if the result changed or expired.'}
    finally{show.removeAttribute('aria-disabled')}
   })
  },'findShow')
  show.setAttribute('aria-label','Show containing folder for '+h.relative)
  controls.append(message)
  item.append(body,controls)
  return item
 }
 function render(result,request,view,refine){
  const {folder,total,hits,groups,mode,scanned,skipped,workers,truncated,anchor}=result
  const receipt=evidence('Local search · '+modes[mode][0],anchor)
  const head=line('','findBar')
  head.append(make('bdi',folder))
  addButton(head,'View receipt',()=>openReceipt(receipt))
  addButton(head,'Refine',refine)
  const scope=[modes[mode][0],request.query?'“'+request.query+'”':'All filenames',request.recursive?'Including subfolders':'Top level only'].join(' · ')
  const tally=[scanned+' scanned',skipped+' skipped',workers+(workers===1?' worker':' workers')]
  if(groups)tally.push(groups+(groups===1?' group':' groups'))
  view.append(head,line(scope,'findScope'),line(tally.join(' · '),'findMinor'))
  if(truncated)view.append(line('Search limit reached. Showing '+hits.length+' of '+total+' known matches. Pick a smaller folder for a more complete search.','findLimit'))
  if(!hits.length)view.append(line(mode==='duplicates'?'No matching pairs among checked files.':'No matches among checked files.','findEmpty'))
  if(hits.length){
   view.append(line('Show folder requests Explorer for the containing directory. Access expires after 15 minutes or another search.','findMinor'))
   const list=make('ol','','findList')
   let group=0
   for(const h of hits){
    if(h.group!==group){
     group=h.group
     list.append(make('li','Group '+group+' · Matching SHA-256','findGroup'))
    }
    list.append(row(result,h))
   }
   view.append(list)
  }
  return receipt
 }
 window.prepareLocalSearch=({query='',mode='names'},panel)=>{
  const {node,status}=panel
  const card=make('section','','findPanel'),form=make('form','','findForm'),view=line('','findView')
  status.setAttribute('role','status')
  card.setAttribute('aria-label','Local file search')
  const modesBar=line('','findModes')
  modesBar.setAttribute('role','group')
  modesBar.setAttribute('aria-label','Match by')
  const note=line('','findMinor'),caption=make('span'),input=make('input'),label=make('label','','findTerm')
  input.type='search';input.maxLength=160;input.autocomplete='off';input.spellcheck=false
  input.value=typeof query==='string'?query:''
  label.append(caption,input)
  const settings=line('','findSettings'),recursive=make('input'),recLabel=make('label')
  recursive.type='checkbox'
  recLabel.append(recursive,'Include subfolders')
  const workers=make('select'),workerLabel=make('label')
  for(let i=0;i<=4;i++)workers.add(new Option(i?String(i):'Auto',String(i)))
  workers.value=String($('mode').value==='single'?1:$('recommend').checked?0:Math.min(4,Number($('size').value)||1))
  workerLabel.append('Workers',workers)
  settings.append(recLabel,workerLabel)
  const button=make('button','Choose folder & search','primary')
  button.type='submit'
  const choices=new Map()
  const update=key=>{
   mode=Object.hasOwn(modes,key)?key:'names'
   const [,hint,description]=modes[mode]
   for(const [name,b] of choices)b.setAttribute('aria-pressed',String(mode===name))
   caption.textContent=hint;note.textContent=description
   input.required=mode!=='duplicates'
   input.setCustomValidity('')
  }
  for(const [key,[name]] of Object.entries(modes)){
   const b=addButton(modesBar,name,()=>update(key))
   b.type='button';choices.set(key,b)
  }
  input.oninput=()=>input.setCustomValidity('')
  const limits=make('details')
  limits.append(make('summary','Limits & exclusions'),
   line('Case-insensitive literal matches. Up to 4,096 entries, six subfolder levels, 128 MiB total reads and 200 displayed results. Text supports TXT, MD, Markdown, RST, CSV, TSV, TeX, SRT, VTT, AsciiDoc and Org.','findMinor'),
   line('Skips hidden, system, linked and offline files, cloud placeholders and recognized sensitive names. Select a folder safe to inspect. Signed receipts store hashes, not filenames or document text.','findMinor'))
  const footer=line('','findBar')
  footer.append(limits,button)
  form.append(modesBar,note,label,settings,footer)
  const progress=line('','findProgress')
  progress.setAttribute('aria-hidden','true')
  function edit(){
   view.replaceChildren();progress.replaceChildren()
   form.hidden=false
   status.classList.remove('complete')
   status.textContent='Local files · Read only · No model or upload'
   if(current==='chat'&&card.isConnected){input.focus({preventScroll:true});status.scrollIntoView({block:'start'})}
  }
  form.onsubmit=async e=>{
   e.preventDefault()
   if(busy||form.hidden||!card.isConnected)return
   const term=input.value.trim()
   if(term.length>160||!term&&mode!=='duplicates'){
    input.setCustomValidity('Enter 1–160 characters.');input.reportValidity();return
   }
   const request={mode,query:term,recursive:recursive.checked,workers:Number(workers.value)}
   await action('Searching files',async()=>{
    let release,run=''
    status.textContent='Choose a local folder in Windows…'
    for(const control of form.elements)control.disabled=true
    const lanes=new Map()
    latest=''
    try{
     release=await window.__TAURI__.event.listen('local-find-step',({payload:p})=>{
      if(!card.isConnected||busy!=='Searching files'||!id(p?.run)||p.stage!==mode||run&&run!==p.run||
       !number(p.worker)||!p.worker||p.worker>(request.workers||4)||typeof p.relative!=='string')return
      run=p.run
      status.textContent='Checking local files…'
      if(!lanes.has(p.worker)){
       const lane=line('','findLane')
       progress.append(lane);lanes.set(p.worker,lane)
      }
      const relative=p.relative&&p.relative.split('\\').every(component)?p.relative:''
      lanes.get(p.worker).textContent='Worker '+p.worker+' · '+(relative||'Checked file')
     })
     const result=await invoke('local_find',{request})
     if(result===null){status.textContent='Folder selection canceled. No search started.';return}
     if(!valid(result,request,run)){status.textContent='Could not verify the local search results. Try again.';return}
     latest=result.run
     form.hidden=true
     const record=render(result,request,view,edit)
     if(request.mode==='names')panel.observe?.(request.query,result.anchor,record,
      result.truncated?'Limited search':result.total+' matches',!result.truncated&&result.total>0,
      result.folder+' · '+request.query+'\n'+(request.recursive?'Including subfolders':'Top level only')+' · '+result.scanned+' checked')
     status.textContent='Local files · '+result.total+(result.total===1?' match':' matches')+(result.truncated?' · Limited results':'')
     status.classList.add('complete')
     if(current==='chat'&&status.isConnected)status.scrollIntoView({block:'start'})
    }catch(error){
     status.textContent=typeof error==='string'&&/^(Choose a |Windows could not read the selected folder|Local search stopped)/.test(error)?
      error:'Search interrupted. Choose an accessible local folder and try again.'
    }finally{
     for(const control of form.elements)control.disabled=false
     progress.replaceChildren()
     release?.()
    }
   })
  }
  update(mode);card.append(form,progress,view);node.append(card);edit()
 }
}
