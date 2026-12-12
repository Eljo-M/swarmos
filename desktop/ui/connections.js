// SPDX-License-Identifier: MIT
// Approval and routing only. The native side resolves signed source IDs,
// checks the selected display, launches Office and verifies saved files.
'use strict'
{
 const checked=id=>$(id).checked
 const option=(select,value,label)=>{const item=make('option',label);item.value=value;select.append(item)}
 const normalize=s=>typeof s==='string'?s.replace(/\r\n?/g,'\n'):''
 const selectedDisplay=()=>displayReady()?(targetDisplay||displays[0]):null
 const displayKey=d=>d?layoutKey([d]):''
 const apps=['Excel','Word']
 const labels={ready:'Available',running:'Already open · Close first',missing:'Not detected'}
 const source=()=>$('officeSource').value
 const activeWork=()=>window.availableOfficeWork?.()
 let ready=null,checking=false,table='',live=true,plan=null,expiryTimer=0,active=null
 let sourceRun='',reading=0,reconciled=null
 function refreshInputs(){
  const work=activeWork()
  if(sourceRun!==(work?.anchor.run||'')){
   sourceRun=work?.anchor.run||''
   $('officeProduct').replaceChildren()
   for(const entry of work?.results||[])option($('officeProduct'),String(entry.slot),entry.role+' · '+entry.file)
  }
  const choices=$('officeSource').options
  choices[1].disabled=!hostTurn
  choices[2].disabled=!work
  if(source()==='chat'&&!hostTurn||source()==='work'&&!work)$('officeSource').value='manual'
 }
 function inputs(){
  const manual=source()==='manual',chat=source()==='chat'?hostTurn:null
  const work=source()==='work'?activeWork():null
  const review=source()==='reconcile'?reconciled:null
  const item=work?.results.find(r=>String(r.slot)===$('officeProduct').value)
  const excel=checked('officeExcel'),word=checked('officeWord')
  const numbers=manual?table:review?.table||chat?.analysis?.summary||work?.results.find(r=>r.tool==='table')?.text||''
  const brief=normalize(manual?$('officeBrief').value:review?.brief||chat?.answer||item?.text)
  const request={excel,word,live,chat:chat?.id??null,run:work?.anchor.run??null,
   slot:word&&item?item.slot:null,brief:manual&&word?brief:'',display:selectedDisplay(),...(review?{reconcile:review.run}:{})}
  return {manual,numbers,brief,request}
 }
 function issue({numbers,brief,request:r}){
  if(checking)return 'Checking installed apps…'
  if(!ready)return 'Could not check Office. Select Check apps to retry.'
  if(!apps.some(app=>ready[app]==='ready'))return apps.some(app=>ready[app]==='running')?
   'Close the Office app you want to use, then check again.':'Excel and Word desktop apps were not detected.'
  if(!r.excel&&!r.word)return 'Select Excel, Word or both.'
  if(!r.display)return 'Choose a display before previewing files.'
  if(r.excel&&!numbers)return source()==='manual'?'Choose and review a CSV for Excel.':'This source has no reviewed table. Select another source or use a CSV.'
  if(r.word&&!brief.trim())return 'Choose or enter text for the Word document.'
  if(r.word&&brief.length>16000)return 'The Word brief exceeds 16,000 UTF-16 units. Choose a shorter text.'
  return null
 }
 function syncOffice(){
  const frozen=!!busy||checking||scanning
  for(const node of $('office').querySelectorAll('button,select,input,textarea'))node.disabled=frozen
  for(const app of apps){
   const box=$('office'+app)
   box.disabled=frozen||ready?.[app]!=='ready'
   text(app.toLowerCase()+'Status',checking?'Checking…':labels[ready?.[app]]||'Unknown')
  }
  const values=inputs(),{manual,numbers,brief,request:r}=values
  $('officeManual').hidden=!manual
  $('officeCsv').hidden=!r.excel
  $('briefField').hidden=!r.word
  $('officeProductField').hidden=!(source()==='work'&&r.word)
  const preview=[r.excel&&numbers,!manual&&r.word&&brief].filter(Boolean).join('\n\n')
  $('officeInput').hidden=!preview
  text('officeInputTitle',manual?'Reviewed figures':r.reconcile?'Reconciliation · Blank amounts for duplicates':source()==='chat'?'Selected reply and figures':'Selected Work content')
  if($('officeExcerpt').textContent!==preview)text('officeExcerpt',preview)
  text('officeModeHelp',live?'Open new app windows on the chosen display when possible. Office may take focus. No simulated keyboard or mouse input.':
   'Create files in the background, then reopen them read-only to check the results. A display is still required.')
  $('officeLive').setAttribute('aria-pressed',String(live))
  $('officeBackground').setAttribute('aria-pressed',String(!live))
  const status=issue(values)
  text('officeStatus',status||'Review the contents and destination before anything opens.')
  $('previewOffice').disabled=frozen||!!status
  $('approveOffice').disabled=frozen||!plan||plan.expires_utc_ms<=Date.now()||!r.display
 }
 async function check(){
  if(checking||busy)return
  checking=true;ready=null;syncOffice()
  const call=++reading
  try{
   const result=await invoke('office_status')
   if(call!==reading)return
   if(!apps.every(app=>Object.hasOwn(labels,result?.[app.toLowerCase()])))throw Error()
   ready={Excel:result.excel,Word:result.word}
  }catch{ready=null}
  finally{
   if(call===reading){
    checking=false
    for(const app of apps)if(ready?.[app]!=='ready')$('office'+app).checked=false
    syncOffice()
   }
  }
 }
 function clearPlan(){
  clearTimeout(expiryTimer);plan=null
  $('officePlan').replaceChildren()
  if($('officeConfirm').open)$('officeConfirm').close()
  $('approveOffice').disabled=true
 }
 window.leaveOffice=()=>{
  clearPlan();reading++;checking=false
 }
 window.enterOffice=()=>{
  refreshInputs();syncOffice();check()
 }
 window.openOffice=(from,slot)=>{
  tab('pc')
  if(from==='manual')$('officeSource').value='manual'
  if(from==='chat'&&hostTurn||from==='work'&&activeWork())$('officeSource').value=from
  if(from==='work'&&Number.isInteger(slot))$('officeProduct').value=String(slot)
  syncOffice()
 }
 window.clearReconcileOffice=()=>{
  if(!reconciled)return
  clearPlan()
  if(source()==='reconcile')$('officeSource').value='manual'
  $('officeSource').querySelector('option[value="reconcile"]')?.remove()
  reconciled=null;syncOffice()
 }
 window.stageReconcileOffice=payload=>{
  if(busy||!payload)return
  window.clearReconcileOffice()
  reconciled={...payload}
  option($('officeSource'),'reconcile','Latest reconciliation · '+payload.run.slice(0,10))
  $('officeSource').value='reconcile'
  $('officeExcel').checked=$('officeWord').checked=false
  live=false
  window.openOffice()
 }
 window.officeFigures=value=>{
  table=value
  if(current==='pc'&&value){$('officeSource').value='manual';$('officeExcel').checked=ready?.Excel==='ready'}
  syncOffice()
 }
 $('officeRefresh').onclick=check
 $('officeCsv').onclick=()=>$('attach').click()
 $('officeSource').onchange=()=>{refreshInputs();syncOffice()}
 for(const id of ['officeProduct','officeExcel','officeWord'])$(id).onchange=syncOffice
 $('officeBrief').oninput=syncOffice
 $('officeLive').onclick=()=>{live=true;syncOffice()}
 $('officeBackground').onclick=()=>{live=false;syncOffice()}
 function drawPlan(p,request){
  const box=$('officePlan')
  const name=$('display').selectedOptions[0]?.textContent||'Selected display'
  box.replaceChildren(line((p.live?'Live':'Background')+' · '+name),line($('officeModeHelp').textContent))
  if(request.excel)box.append(make('b','Excel · Table.xlsx'),make('pre',p.table))
  if(request.word)box.append(make('b','Word · Brief.docx'),make('pre',p.brief))
  box.append(make('b','New files on this PC'),make('pre',[p.folder,...p.files].join('\n')),
   line('SwarmOS saves new documents and checks them. Press Esc to stop. Completed files may remain.'))
  text('officeExpiry','One-time approval expires at '+new Date(p.expires_utc_ms).toLocaleTimeString())
  expiryTimer=setTimeout(()=>{
   if(!plan)return
   text('officeExpiry','This preview expired. Return to editing and preview again.')
   $('approveOffice').disabled=true
  },Math.min(2147483647,p.expires_utc_ms-Date.now()+1))
  $('officeConfirm').showModal()
 }
 $('previewOffice').onclick=async()=>{
  if($('previewOffice').disabled||busy)return
  clearPlan()
  const {request:before,numbers,brief}=inputs()
  const stop=stopGeneration
  await action('Preparing Office preview',async()=>{
   if(!await refreshDisplays(true)||JSON.stringify(before)!==JSON.stringify(inputs().request))
    throw Error('The display or source changed. Review your choices and try again.')
   const p=await invoke('office_preview',{request:before})
   if(current!=='pc'||stop!==stopGeneration||JSON.stringify(before)!==JSON.stringify(inputs().request))return
   if(!/^[0-9a-f]{64}$/.test(p?.approval)||!Number.isSafeInteger(p.expires_utc_ms)||p.expires_utc_ms<=Date.now()||
    p.live!==before.live||displayKey(p.display)!==displayKey(before.display)||!p.folder||!Array.isArray(p.files)||
    p.files.length!==Number(before.excel)+Number(before.word)||
    before.excel!==!!p.table||before.word!==!!p.brief||
    before.reconcile&&(before.excel&&p.table!==numbers||before.word&&p.brief!==brief))throw Error('Office preview could not be verified. Review your selections again.')
   plan={...p,request:JSON.stringify(before)}
   drawPlan(p,before)
  })
 }
 $('cancelOffice').onclick=clearPlan
 $('officeConfirm').oncancel=clearPlan
 const steps={open:'Opening',uncover:'Uncover the window · waiting',show:'Showing',populate:'Writing',save:'Saving'}
 const stream=window.__TAURI__.event.listen('office-step',({payload:e})=>{
  if(!active||!e||![0,1].includes(e.slot)||!Number.isSafeInteger(e.elapsed_ms)||e.elapsed_ms<0||
     !Object.hasOwn(steps,e.stage)||!active.has(e.app))return
  const row=active.get(e.app)
  if(e.elapsed_ms<row.ms)return
  row.ms=e.elapsed_ms
  row.state.textContent=steps[e.stage]
  const coords=[e.x,e.y].every(Number.isSafeInteger)?' ('+e.x+', '+e.y+')':''
  $('hostDetails').hidden=false
  $('hostLog').prepend(line(e.elapsed_ms+' ms · '+e.app+' · '+steps[e.stage]+coords,'entry'))
 }).then(()=>true,()=>false)
 $('approveOffice').onclick=async()=>{
  if(!plan||busy||!$('officeConfirm').open||$('approveOffice').disabled)return
  const p=plan,stopAt=stopGeneration
  clearPlan()
  await action('Controlling Windows',async()=>{
   resetActivity();text('pcResult','Checking display and approval…')
   try{
    if(!await stream||!await refreshDisplays(true)||p.request!==JSON.stringify(inputs().request)||
      Date.now()>=p.expires_utc_ms||stopAt!==stopGeneration||current!=='pc')
      throw Error('Office preflight stopped. Review the display and create a new preview.')
    active=new Map()
    for(const [app,file] of [['Excel','Table.xlsx'],['Word','Brief.docx']]){
     if(!checked('office'+app))continue
     const row=line('','savedFile '+(app==='Excel'?'mint':'sky')),state=make('small','Waiting')
     row.append(line('','pointer'),make('b',file),state)
     $('runOutputs').append(row);active.set(app,{row,state,ms:-1})
    }
    text('pcResult','Creating Office files · Esc to stop')
    const observe=active.size===1&&source()!=='reconcile'?window.taskQueue?.capture('office',[...active.keys()][0]):null
    const done=await invoke('office_run',{approval:p.approval})
    const proof=evidence('Microsoft Office · '+[...active.keys()].join(' and '),done.anchor)
    observe?.(done.anchor,proof,[...active.keys()][0]+' file checked','review',
     (p.live?'Live':'Background')+' · '+p.display.id+'\n'+p.folder+' / '+p.files[0]+'\n'+done.message)
    for(const file of active.values())fileStatus(file,'Verified',true)
    text('pcResult',done.message)
    $('pcReceipt').hidden=false;$('pcReceipt').onclick=()=>openReceipt(proof)
    $('pcOpen').hidden=false;text('pcOpen','Open Office files ↗');$('pcOpen').onclick=()=>reveal(done.folder)
   }catch(error){
    for(const file of active?.values()||[])fileStatus(file,'Unconfirmed')
    text('pcResult','Office run incomplete · Check local files')
    throw error
   }finally{active=null}
  })
  if(current==='pc')check()
 }
 // The key only exists in its password field until the explicit IPC call.
 // No key, raw provider response or backend error is added to the library UI.
 const saved=new Set(),sessions=new Set()
 const provider=()=>$('onlineProvider').value
 const key=$('onlineKey'),model=$('onlineId')
 let connecting=false,savedLoaded=false
 function cloudStatus(value){text('onlineStatus',value)}
 function syncCloud(){
  const name=provider(),stored=saved.has(name),reuse=stored&&checked('useSaved')
  const blocked=connecting||!!busy||scanning
  for(const el of $('onlineModels').querySelectorAll('button,input,select'))el.disabled=blocked
  $('showRoles').disabled=$('showServers').disabled=$('showOnline').disabled=$('showLocal').disabled=blocked
  window.endpointUI?.sync(blocked)
  window.roleUI?.sync(blocked)
  $('forgetKey').hidden=!stored&&!sessions.has(name)
  $('lockOnline').hidden=!sessions.size
  $('useSavedField').hidden=!stored
  $('rememberField').hidden=reuse
  key.disabled=blocked||reuse
  key.placeholder=reuse?'Using saved key':sessions.has(name)?'Leave blank for current session':'Enter provider key'
  $('rememberKey').disabled=blocked||!key.value
  const available=reuse||!!key.value.trim()||sessions.has(name)
  $('fetchModels').disabled=blocked||!available
  $('connectOnline').disabled=blocked||!available||!model.value.trim()
 }
 window.syncConnections=()=>{syncCloud();syncOffice()}
 function clearKey(){
  key.value=''
  $('rememberKey').checked=false
 }
 function updateProvider(){
  clearKey()
  $('useSaved').checked=saved.has(provider())&&!sessions.has(provider())
  model.value=selected?.provider===provider()?selected.label:''
  $('availableModels').replaceChildren()
  cloudStatus('')
  syncCloud()
 }
 async function chooseSource(online,servers=false,roles=false){
  if(window.endpointUI?.pending())return
  $('localModels').hidden=online||servers||roles;$('onlineModels').hidden=!online;$('serverModels').hidden=!servers
  $('roleModels').hidden=!roles
  $('showRoles').setAttribute('aria-pressed',String(roles))
  $('showLocal').setAttribute('aria-pressed',String(!online&&!servers&&!roles));$('showOnline').setAttribute('aria-pressed',String(online))
  $('showServers').setAttribute('aria-pressed',String(servers))
  window.endpointUI?.source(servers)
  clearKey()
  if(roles)window.roleUI?.open()
  $('picker').scrollTop=0
  if(!online)return
  if(!savedLoaded&&!connecting){
   connecting=true;syncCloud()
   try{
    const names=await invoke('online_saved')
    saved.clear()
    for(const name of names)if(onlineModel({provider:name}))saved.add(name)
    savedLoaded=true
   }catch{savedLoaded=false}
   finally{connecting=false}
  }
  updateProvider()
  if(!savedLoaded)cloudStatus('Could not check saved Windows keys. You can still use a session key.')
 }
 window.openModelPicker=()=>{
  if(window.roleUI?.current())return chooseSource(false,false,true)
  if(onlineModel(selected))$('onlineProvider').value=selected.provider
  chooseSource(onlineModel(selected),!!window.endpointUI?.has(selected?.id))
 }
 $('showLocal').onclick=()=>chooseSource(false)
 $('showServers').onclick=()=>chooseSource(false,true)
 $('showRoles').onclick=()=>chooseSource(false,false,true)
 $('showOnline').onclick=()=>chooseSource(true)
 $('picker').addEventListener('close',clearKey)
 $('onlineProvider').onchange=updateProvider
 $('useSaved').onchange=()=>{clearKey();syncCloud()}
 key.oninput=()=>{if(!key.value)$('rememberKey').checked=false;syncCloud()}
 model.oninput=syncCloud
 function removeModels(name){
  const matches=m=>onlineModel(m)&&(!name||m.provider===name)
  for(const [id,m] of catalog)if(matches(m))catalog.delete(id)
  if(matches(selected))chooseModel(null)
  listModels()
 }
 async function connect(listing){
  if(connecting||busy||scanning)return
  const name=provider(),useSaved=saved.has(name)&&checked('useSaved')
  const id=model.value.trim()
  if(!listing&&!id)return
  if(!useSaved&&!key.value.trim()&&!sessions.has(name))return
  if(!listing&&key.value&&id===key.value){model.value='';clearKey();syncCloud();cloudStatus('Enter a model ID, separate from your key.');return}
  const save=!useSaved&&!!key.value&&checked('rememberKey')
  if(save&&saved.has(name)&&!confirm('Replace the saved '+name+' key on this Windows account?'))return
  connecting=true;syncCloud()
  cloudStatus(listing?'Contacting '+name+' for model IDs…':'Configuring '+name+'…')
  try{
   const call=invoke(listing?'online_models':'online_connect',{provider:name,key:useSaved?'':key.value.trim(),
     save,useSaved,...listing?{}:{model:id}})
   clearKey()
   const response=await call
   if(save)saved.add(name)
   sessions.add(name)
   $('useSaved').checked=false
   if(listing){
    if(!Array.isArray(response)||response.some(item=>typeof item!=='string'))throw Error()
    $('availableModels').replaceChildren()
    for(const item of response)option($('availableModels'),item,item)
    cloudStatus(response.length?response.length+' model IDs found. Choose or type an exact ID.':'No models returned. You can type an exact ID.')
   }else{
    if(response?.provider!==name||!response?.id||response.label!==id)throw Error()
    if(!$('picker').open)return
    catalog.set(response.id,response);chooseModel(response);listModels()
    $('picker').close();$(current==='work'?'workGoal':'prompt').focus()
   }
  }catch{
   savedLoaded=false
   cloudStatus(listing?'Could not list models. Check the provider, key and network connection.':'Could not configure this model. Check the provider, exact text model ID and key.')
  }finally{
   clearKey();connecting=false;syncCloud()
   if(listing&&$('picker').open)model.focus()
  }
 }
 $('fetchModels').onclick=()=>connect(true)
 $('connectOnline').onclick=()=>connect(false)
 async function disconnect(all){
  if(connecting||busy||scanning)return
  const name=provider()
  if(!all&&saved.has(name)&&!confirm('Forget the saved '+name+' key and disconnect its session on this PC?'))return
  clearKey();connecting=true;syncCloud()
  try{
   if(all){
    await invoke('online_lock');sessions.clear()
   }else{
    await invoke('online_forget',{provider:name})
    sessions.delete(name);saved.delete(name)
   }
   removeModels(all?null:name);updateProvider()
   cloudStatus(all?'Online sessions disconnected. Saved keys remain on this PC.':name+' key forgotten.')
  }catch{cloudStatus('Could not confirm the change. Check your Windows account and try again.')}
  finally{connecting=false;syncCloud()}
 }
 $('forgetKey').onclick=()=>disconnect(false)
 $('lockOnline').onclick=()=>disconnect(true)
 window.syncConnections()
}
