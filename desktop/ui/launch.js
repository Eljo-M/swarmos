// SPDX-License-Identifier: MIT
// Query text only filters or suggests entries. Windows receives native IDs
// after the user reviews their selection. Reads have a separate approval.
'use strict'
{
 const aliases=new Map([['vs code','visual studio code'],['vscode','visual studio code'],
  ['ms paint','paint'],['mspaint','paint'],['microsoft paint','paint'],['microsoft word','word'],
  ['microsoft excel','excel'],['mozilla firefox','firefox'],['microsoft powerpoint','powerpoint'],
  ['chrome','google chrome'],['edge','microsoft edge']])
 const normalized=s=>s.trim().toLowerCase().replace(/\s+/g,' ')
 const nativeHex=(s,n)=>typeof s==='string'&&s.length===n&&/^[0-9a-f]+$/.test(s)
 const plainName=s=>typeof s==='string'&&s.trim()&&s.length<=140&&
  !/[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/.test(s)
 function catalog(items){
  const ids=new Set()
  if(!Array.isArray(items))throw Error('No readable app list.')
  return items.map(({id,name,kind})=>{
   if(typeof id!=='string'||!/^[0-9a-f]{64}$/.test(id)||ids.has(id)||!plainName(name)||
      !['desktop','packaged'].includes(kind))throw Error('Could not confirm the app list.')
   ids.add(id)
   return {id,name,kind}
  })
 }
 window.runLauncher=async({query,apps:requested,arrange=false},panel)=>{
  const {node,status}=panel
  const root=make('section','','launchPicker'),tools=line('','launchTools'),list=make('ul','','launchOptions')
  const search=make('input'),summary=make('p','','launchSummary'),scope=make('p','','launchScope')
  const alternatives=line('','launchActions')
  const tray=make('div','','launchTray')
  const hints=Array.isArray(requested)&&requested.length>=2&&requested.length<=4&&requested.every(plainName)?requested:[]
  let multiple=!!hints.length,chosen=[],reviewPlan=null,missing=[],seed=multiple
  let apps=[],loading=false,opening=false,accepted=false
  root.setAttribute('aria-label','Launch installed Windows apps')
  summary.setAttribute('role','status')
  search.type='search';search.maxLength=140;search.autocomplete='off';search.spellcheck=false
  search.setAttribute('aria-label','Filter eligible apps');search.placeholder='Filter eligible apps'
  search.value=!multiple&&typeof query==='string'?query.trim():''
  search.addEventListener('input',filter)
  tools.append(search)
  const refresh=addButton(tools,'Refresh',()=>{
   if(unavailable()||reviewPlan)return
   action('Looking up apps',read)
  })
  list.setAttribute('aria-label','Choose an app for Windows approval')
  root.append(tools,summary,tray,list,scope,alternatives)
  node.append(root)
  function unavailable(){
   if(busy)summary.textContent='Wait for the current operation to finish.'
   return !!busy||loading||opening||accepted||!root.isConnected
  }
  function freeze(on){
   for(const control of root.querySelectorAll('input,button'))control.disabled=on
   if(!on&&!accepted)for(const control of root.querySelectorAll('[aria-disabled="true"]'))control.disabled=true
   root.setAttribute('aria-busy',String(on))
  }
  function guard(button,blocked){
   button.disabled=blocked
   button.setAttribute('aria-disabled',String(blocked))
  }
  function seedChoices(){
   if(!seed)return
   seed=false
   for(const name of hints){
    const key=aliases.get(normalized(name))||normalized(name)
    const exact=apps.filter(a=>normalized(a.name)===key)
    if(exact.length===1&&!chosen.includes(exact[0]))chosen.push(exact[0])
    else missing.push(name)
   }
  }
  function edit(app){
   if(unavailable()||reviewPlan||!multiple||!apps.includes(app))return
   if(chosen.includes(app))chosen=chosen.filter(a=>a!==app)
   else if(chosen.length<4&&!chosen.some(a=>normalized(a.name)===normalized(app.name)))chosen.push(app)
   filter()
  }
  function modeButton(){
   addButton(tray,multiple?'Choose one instead':'Select multiple apps',()=>{
    if(unavailable()||reviewPlan)return
    multiple=!multiple;chosen=[];missing=[];search.value='';filter()
   })
  }
  function showTray(){
   tray.replaceChildren()
   if(!multiple){modeButton();return}
   const heading=make('div','','launchOrder')
   heading.append(make('b',chosen.length+' of 4 selected'),make('small','Opens in this order'))
   tray.append(heading)
   if(missing.length)tray.append(make('small','Missing, ambiguous or repeated · '+missing.join(', ')))
   const picks=make('div','','launchPicks')
   chosen.forEach((a,i)=>{
    const remove=addButton(picks,(i+1)+'  '+a.name+' ×',()=>edit(a))
    remove.setAttribute('aria-label','Remove '+a.name+' · '+a.id.slice(0,10))
   })
   const actions=line('','launchActions')
   const review=addButton(actions,'Review launches',()=>{
    if(unavailable()||reviewPlan||!tray.contains(review)||chosen.length<2||chosen.length>4)return
    action('Checking selected apps',prepareBatch)
   },'primary')
   guard(review,chosen.length<2||chosen.length>4)
   modeButton()
   tray.append(picks,actions)
  }
  function sameEntries(entries){
   return Array.isArray(entries)&&entries.length===chosen.length&&entries.every((a,i)=>
    a?.id===chosen[i].id&&a.name===chosen[i].name&&a.kind===chosen[i].kind)
  }
  function resumeSelection(){
   reviewPlan=null;tools.hidden=false;filter()
   status.textContent='Windows · Launch only'
  }
  async function prepareBatch(){
   const generation=stopGeneration
   opening=true;freeze(true)
   try{
    const p=await invoke('launch_batch_preview',{ids:chosen.map(a=>a.id)})
    if(generation!==stopGeneration||!root.isConnected||current!=='chat'||!sameEntries(p?.entries)||
     !nativeHex(p.run,32)||!nativeHex(p.approval,64)||
     !Number.isSafeInteger(p.expires_utc_ms)||p.expires_utc_ms<=Date.now()||p.expires_utc_ms>Date.now()+90000)
     throw Error('The app list changed. Review it again.')
    reviewPlan=p
    tools.hidden=list.hidden=true;tray.replaceChildren();alternatives.replaceChildren()
    status.textContent='Windows · Review '+chosen.length+' launches'
    summary.textContent='Windows may bring each app forward, restore windows and connect to signed-in services.'
    const order=make('ol','','launchReview')
    for(const a of chosen){
     const item=make('li')
     item.append(make('b',a.name),make('small',a.kind+' · ID '+a.id.slice(0,12)))
     order.append(item)
    }
    tray.append(order)
    if(missing.length)tray.append(make('small','Only the apps listed above will be requested. Check your manual choices before continuing.'))
    scope.textContent='Launch only. No arguments or files. Already requested apps can remain open if stopped. Window inspection needs separate approval.'
    const send=addButton(alternatives,'Continue to Windows',()=>{
     if(unavailable()||reviewPlan!==p||current!=='chat')return
     if(generation!==stopGeneration||Date.now()>=p.expires_utc_ms){
      resumeSelection();summary.textContent='Launch review expired. Review the selection again.';return
     }
     action('Reviewing installed apps',()=>runBatch(p))
    },'primary')
    addButton(alternatives,'Edit selection',()=>{if(!unavailable()&&reviewPlan===p)resumeSelection()})
    send.setAttribute('aria-label','Continue to Windows approval for '+chosen.length+' apps')
   }catch(error){
    summary.textContent='Review unavailable. No launches requested. Refresh the app list.'
    throw error
   }finally{opening=false;freeze(false)}
  }
  async function runBatch(p){
   opening=true;freeze(true);reviewPlan=null
   const labels={accepted:'Request accepted',unknown:'Check the desktop',blocked:'Blocked',not_requested:'Skipped'}
   try{
    const done=await invoke('launch_batch_run',{approval:p.approval})
    const a=done?.anchor
    if(done?.approval!==p.approval||!sameEntries(done.results)||a?.v!==1||a.run!==p.run||
       a.count!==chosen.length+1||!receiptFields(a))throw Error('Unconfirmed launch record.')
    let count=0,halted=false
    const order=make('ol','','launchReview')
    for(const row of done.results){
     if(!Object.hasOwn(labels,row.status)||halted!==(row.status==='not_requested'))throw Error('Unexpected launch sequence.')
     if(row.status==='accepted')count++
     else halted=true
     const item=make('li')
     item.append(make('b',row.name),make('small',labels[row.status]))
     order.append(item)
    }
    const receipt=evidence('Windows launch requests · '+chosen.length,a)
    accepted=true
    root.replaceChildren(summary,order,scope,alternatives)
    status.textContent=halted?'Windows · Launch sequence stopped':'Windows · Launch requests accepted'
    summary.textContent=count+' of '+chosen.length+' requests accepted. Visible windows are unconfirmed.'
    scope.textContent='Choose two to four visible windows on one display. Moving windows and comparing controls need separate approval.'
    alternatives.replaceChildren()
    addButton(alternatives,'Choose windows to arrange',()=>{if(!busy)window.openAccess({arrange:true})},arrange?'primary':'')
    addButton(alternatives,'Choose windows to compare',()=>{if(!busy)window.openAccess({compare:true})})
    addButton(alternatives,'Launch receipt',()=>openReceipt(receipt))
   }catch(error){
    opening=false;resumeSelection()
    status.textContent='Windows · Launch unconfirmed'
    summary.textContent='Check the desktop before requesting another launch. No automatic retry.'
    throw error
   }finally{opening=false;freeze(false)}
  }
  function inspect(box,name){
   addButton(box,'Inspect this window',()=>{
    if(!busy)window.openAccess({query:name})
   })
  }
  function alternativesForMissing(){
   scope.textContent='Only supported apps appear here. If the app is already open, look for its window. You can also choose a tool in Work.'
   addButton(alternatives,'Find an open window',()=>{
    if(!unavailable())window.openAccess({query:search.value.trim()})
   })
   addButton(alternatives,'Connections in Work',()=>{
    if(unavailable())return
    tab('work')
    const target=$($('workEditor').hidden?'workEdit':'manageMcp')
    target.scrollIntoView({block:'nearest'});target.focus({preventScroll:true})
   })
  }
  function filter(){
   if(opening||loading||accepted||reviewPlan)return
   const value=normalized(search.value),key=aliases.get(value)||value
   const matches=apps.filter(a=>normalized(a.name).includes(key))
   matches.sort((a,b)=>Number(normalized(b.name)===key)-Number(normalized(a.name)===key))
   list.replaceChildren();alternatives.replaceChildren()
   showTray()
   list.hidden=!matches.length
   if(!matches.length){
    summary.textContent=apps.length?'No eligible match. Try another name.':'No eligible Windows apps found.'
    alternativesForMissing()
    return
   }
   summary.textContent=matches.length+(matches.length===1?' eligible app':' eligible apps')+(multiple?' · Choose two to four different apps.':' · Choose one to review in Windows.')
   scope.textContent='Opening may bring the app forward and restore its session. No file or command is passed. '+
    (arrange&&multiple?'Choose windows and approve a layout separately after launch.':'Window access needs separate approval.')
   for(const app of matches){
    const item=make('li'),title=line('','launchName')
    const kind=app.kind==='packaged'?'Packaged app':'Desktop app'
    const same=matches.filter(a=>a.name===app.name&&a.kind===app.kind)
    const identity=same.length>1?kind+' '+(same.indexOf(app)+1)+' · ID '+app.id.slice(0,10):kind
    title.append(make('b',app.name),make('small',identity))
    item.append(title)
    if(multiple){
     const picked=chosen.includes(app)
     const toggle=addButton(item,picked?'Remove':'Add',()=>{if(list.contains(item))edit(app)})
     toggle.setAttribute('aria-pressed',String(picked))
     toggle.setAttribute('aria-label',(picked?'Remove ':'Add ')+app.name+' · '+identity)
     guard(toggle,!picked&&(chosen.length>=4||chosen.some(a=>normalized(a.name)===normalized(app.name))))
     list.append(item)
     continue
    }
    const review=addButton(item,'Review launch',()=>{
     if(!list.contains(item)||unavailable()||multiple||reviewPlan)return
     action('Opening Windows app',()=>open(app,review))
    })
    review.setAttribute('aria-label','Review launch of '+app.name+' · '+identity)
    list.append(item)
   }
  }
  async function read(){
   const saved=stopGeneration,restore=document.activeElement===refresh
   loading=true;apps=[];chosen=[];missing=[];reviewPlan=null;tray.replaceChildren()
   list.replaceChildren();list.hidden=true;alternatives.replaceChildren();scope.textContent=''
   status.textContent='Windows · Looking up eligible apps…'
   summary.textContent='Checking the Windows app list on this PC.'
   freeze(true)
   try{
    const entries=await invoke('launch_list')
    if(saved!==stopGeneration)throw Error('Lookup stopped.')
    apps=catalog(entries)
    seedChoices()
    status.textContent='Windows · Launch only'
    loading=false;filter()
   }catch(error){
    status.textContent='Windows · App list unavailable'
    summary.textContent='No launch requested. Refresh to try again.'
    alternativesForMissing()
    throw error
   }finally{
    loading=false;freeze(false)
    if(restore&&current==='chat'&&document.activeElement===document.body)refresh.focus({preventScroll:true})
   }
  }
  async function open(app,review){
   opening=true;freeze(true)
   status.textContent='Windows · Review '+app.name
   summary.textContent='Check the exact app in the Windows approval prompt.'
   try{
    const done=await invoke('launch_app',{id:app.id})
    if(done?.status!=='accepted'||done.name!==app.name||typeof done.anchor?.run!=='string'||
       !done.anchor.run||!Number.isSafeInteger(done.anchor.count)||done.anchor.count<1)
     throw Error('Could not confirm this launch. Check the desktop before trying again.')
    accepted=true
    const receipt=evidence('Launch request · '+app.name,done.anchor)
    const exact=s=>aliases.get(normalized(s))||normalized(s)
    if(exact(query)===exact(app.name))panel.observe?.(query,done.anchor,receipt,'Launch accepted','review',
     app.name+' · '+app.kind+' · ID '+app.id.slice(0,12)+'\nWindows accepted the launch request. Check that the intended app opened.')
    status.textContent='Windows · Launch request accepted'
    status.classList.add('complete')
    root.replaceChildren(make('h3',app.name),summary,scope,alternatives)
    summary.textContent='Windows accepted the request to open '+app.name+'.'
    scope.textContent='A visible window and actions inside the app are still unconfirmed. Inspect the window separately to choose a control.'
    alternatives.replaceChildren()
    inspect(alternatives,app.name)
    addButton(alternatives,'Launch receipt',()=>openReceipt(receipt))
   }catch(error){
    status.textContent='Windows · Launch unconfirmed'
    summary.textContent='Check your desktop before retrying. Refresh the list if the app changed.'
    throw error
   }finally{
    opening=false;freeze(false)
    if(current==='chat'&&document.activeElement===document.body&&root.isConnected){
     const next=accepted?alternatives.querySelector('button'):review
     next.focus({preventScroll:true})
    }
   }
  }
  await read()
  if(current==='chat'&&status.isConnected)status.scrollIntoView({block:'start'})
 }
}
