// SPDX-License-Identifier: MIT
// Keep editor handoffs independent of Work's model requests and ordinary
// delivery. Only the native process can select a path or launch an editor.
'use strict'
{
 const dialog=$('compareDialog'),open=$('compareEditor'),approve=$('compareApprove')
 const hex=(s,n=64)=>typeof s==='string'&&s.length===n&&/^[0-9a-f]+$/.test(s)
 const valid=(a,count,run)=>a?.v===1&&hex(run,32)&&a.run===run&&a.count===count&&receiptFields(a)
 let source=null,editable=false,pending=null,saved=null,sequence=0,tick=null,stamp=0
 const fields=()=>({source:source?.plan_hash,find:$('workFind').value,replace:$('workReplace').value})
 const note=s=>text('compareNote',s)
 const stopTimer=()=>{if(tick!==null)clearInterval(tick);tick=null}
 function disarm(){
  sequence++;pending=null;approve.disabled=true;stopTimer()
  text('compareExpiry','')
 }
 function discard(){
  disarm()
  if(dialog.open)dialog.close()
  $('compareDiff').replaceChildren()
  $('compareDetails').querySelector('pre').textContent=''
  text('compareName','')
  text('compareEditorStatus','')
 }
 function reset(){
  discard()
  saved=null;source=null;editable=false
  $('compareReturn').hidden=$('compareHistory').hidden=true
  $('compareHistory').open=false;$('compareHistory').querySelector('div').replaceChildren()
  text('compareFile','')
  note('Optional VS Code review. The original stays unchanged.')
 }
 function sync(next,canEdit,locked){
  if(source&&(!next||source.plan_hash!==next.plan_hash))reset()
  source=next;editable=canEdit
  const inputs=fields()
  $('compareCode').disabled=locked||!canEdit||!source||!hex(inputs.source)||!inputs.find
  for(const id of ['compareFolder','compareRead','compareProof'])$(id).disabled=locked||!saved
  if(dialog.open&&(!editable||current!=='work'))discard()
  if(dialog.open){
   approve.disabled=locked||!pending||Date.now()>=pending.expires_utc_ms
   open.disabled=locked
   $('compareBack').disabled=locked
  }
 }
 function showChange(change){
  const box=$('compareDiff')
  const rows=change.split('\n').map(s=>{
   const line=make('div',s||' ')
   if(s.startsWith('+'))line.className='insert'
   if(s.startsWith('-'))line.className='remove'
   return line
  })
  box.replaceChildren(...rows)
  box.scrollTop=0
 }
 async function prepare(){
  if(!source||!editable||busy||current!=='work')return
  disarm()
  const req={...fields(),open:open.checked},currentId=sequence,stop=stopGeneration
  const match=()=>currentId===sequence&&stop===stopGeneration&&dialog.open&&current==='work'&&
   JSON.stringify(req)===JSON.stringify({...fields(),open:open.checked})
  stamp=stop
  text('compareEditorStatus',req.open?'Checking the editor on this PC…':'Checking the selected file…')
  await action('Checking comparison',async()=>{
   try{
    let capability=''
    if(req.open){
     const status=await invoke('code_status')
     if(!match())return
     if(status?.ready!==true){
      text('compareEditorStatus','Couldn’t verify VS Code here. Uncheck the editor to prepare two local text copies.')
      return
     }
     capability='A separate VS Code window may take focus and use its own network services. Extensions will be disabled. Windows will ask for approval.'
    }
    if(!match())return
    const p=await invoke('code_preview',req)
    if(!match())return
    if(!p||!hex(p.run,32)||!hex(p.approval)||p.name!==source.name||p.open!==req.open||
       !hex(p.original_hash)||p.original_hash!==source.digest||!hex(p.proposed_hash)||p.proposed_hash===source.digest||
       JSON.stringify(p.files)!=='["Before.txt","Proposed.txt"]'||typeof p.diff!=='string'||!p.diff||
       p.diff.length>131072||!Number.isSafeInteger(p.expires_utc_ms)||p.expires_utc_ms<=Date.now()||
       p.expires_utc_ms>Date.now()+301000)throw Error('The comparison changed. Start again.')
    pending=p
    text('compareName',p.name+'   →   '+p.files.join('  /  '))
    showChange(p.diff)
    text('compareEditorStatus',capability||'These copies stay local. No editor will open.')
    $('compareDetails').querySelector('pre').textContent='Original\n'+p.original_hash+'\nProposed\n'+p.proposed_hash+'\nApproval\n'+p.approval
    approve.textContent=p.open?'Approve and open…':'Save copies'
    const clock=()=>{
     if(!match()||pending!==p){disarm();return}
     const seconds=Math.max(0,Math.ceil((p.expires_utc_ms-Date.now())/1000))
     if(!seconds){disarm();text('compareExpiry','Expired. Prepare a new comparison.');return}
     text('compareExpiry','Review within '+Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0'))
    }
    tick=setInterval(clock,1000);clock()
   }catch(e){
    if(match())text('compareEditorStatus',typeof e==='string'?e:'The comparison could not be checked. Review the original file.')
   }
  })
  if(stop!==stopGeneration)discard()
  else if(match())sync(source,editable,!!busy||scanning)
 }
 $('compareCode').onclick=()=>{
  if(!source||!editable||busy||dialog.open)return
  discard()
  open.checked=false
  $('compareDetails').open=false
  dialog.showModal()
  prepare()
 }
 $('compareBack').onclick=discard
 dialog.addEventListener('cancel',e=>{e.preventDefault();if(!busy)discard()})
 open.onchange=prepare
 for(const field of ['workFind','workReplace'])$(field).addEventListener('input',()=>{
  if(dialog.open)discard()
  sync(source,editable,!!busy||scanning)
 })
 approve.onclick=async()=>{
  const p=pending
  if(busy||!dialog.open||!p||open.checked!==p.open||stamp!==stopGeneration||Date.now()>=p.expires_utc_ms)return
  discard()
  const sourceKey=source?.plan_hash,seq=sequence,stop=stopGeneration
  await action('Saving comparison',async()=>{
   try{
    const h=await invoke('code_approve',{approval:p.approval})
    if(!h||h.run!==p.run||h.open!==p.open||!valid(h.anchor,p.open?4:3,h.run)||
       h.status!==(p.open?'launch_requested':'copies_verified'))throw Error()
    const proof=evidence('Text comparison · '+p.name,h.anchor)
    if(stop!==stopGeneration||seq!==sequence||source?.plan_hash!==sourceKey){
     note('Copies were saved. Check Saved files and Receipts before retrying.');return
    }
    saved={...h,proof,hash:p.proposed_hash}
    $('compareReturn').hidden=false
    $('compareHistory').hidden=true
    $('compareHistory').querySelector('div').replaceChildren()
    text('compareFile',p.name+' · Comparison copies')
    note(h.open?'Copies verified. A VS Code window was requested. Check that it opened.':'Both copies were verified. No editor was opened.')
   }catch(e){
    note(typeof e==='string'?e:'Could not verify the comparison. Check Saved files before retrying.')
   }
  })
 }
 $('compareFolder').onclick=()=>{if(saved&&!busy)reveal('code-'+saved.run)}
 $('compareProof').onclick=()=>{if(saved&&!busy)openReceipt(saved.proof)}
 $('compareRead').onclick=async()=>{
  const before=saved,stop=stopGeneration
  if(busy||!before)return
  await action('Checking saved edits',async()=>{
   try{
    const r=await invoke('code_collect',{run:before.run})
    if(!r||!valid(r.anchor,2,r.run)||r.run===before.run||r.anchor.public_key!==before.anchor.public_key||
       !hex(r.digest)||r.changed!==(r.digest!==before.hash)||r.file!=='Reviewed.txt'||
       typeof r.content!=='string'||r.content.length>262144||new TextEncoder().encode(r.content).length!==r.bytes||
       r.bytes>262144)throw Error()
    const proof=evidence('Comparison · Saved revision',r.anchor)
    if(before!==saved||stop!==stopGeneration)return
    const section=make('section'),controls=line('','actions left')
    const state=r.changed?'Saved edits captured':'No change to the proposal'
    section.append(make('b',state),make('pre',r.content),make('small','SHA-256  '+r.digest))
    addButton(controls,'Open revision ↗',()=>reveal('code-'+r.run))
    addButton(controls,'Receipt',()=>openReceipt(proof))
    section.append(controls)
    const box=$('compareHistory')
    const list=box.querySelector('div');list.prepend(section)
    while(list.childElementCount>5)list.lastElementChild.remove()
    box.hidden=false;box.open=true
    note(state+'. Reviewed.txt is separate from your original file and your team plan.')
    box.scrollIntoView({block:'nearest'})
   }catch(e){
    note(typeof e==='string'?e:'Could not verify the saved text. Your original remains unchanged.')
   }
  })
 }
 window.codeReview={sync,reset}
}
