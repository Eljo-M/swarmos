// SPDX-License-Identifier: MIT
// Query text only filters the local list. Windows receives one native ID
// after the user picks a specific app, and separately confirms the target.
'use strict'
{
 const aliases=new Map([['vs code','visual studio code'],['vscode','visual studio code'],
  ['ms paint','paint'],['mspaint','paint'],['microsoft paint','paint'],['microsoft word','word'],
  ['microsoft excel','excel'],['mozilla firefox','firefox'],['microsoft powerpoint','powerpoint']])
 const normalized=s=>s.trim().toLowerCase().replace(/\s+/g,' ')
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
 window.runLauncher=async({query},panel)=>{
  const {node,status}=panel
  const root=make('section','','launchPicker'),tools=line('','launchTools'),list=make('ul','','launchOptions')
  const search=make('input'),summary=make('p','','launchSummary'),scope=make('p','','launchScope')
  const alternatives=line('','launchActions')
  let apps=[],loading=false,opening=false,accepted=false
  root.setAttribute('aria-label','Launch an installed Windows app')
  summary.setAttribute('role','status')
  search.type='search';search.maxLength=140;search.autocomplete='off';search.spellcheck=false
  search.setAttribute('aria-label','Filter eligible apps');search.placeholder='Filter eligible apps'
  search.value=typeof query==='string'?query.trim():''
  search.addEventListener('input',filter)
  tools.append(search)
  const refresh=addButton(tools,'Refresh',()=>{
   if(unavailable())return
   action('Looking up apps',read)
  })
  list.setAttribute('aria-label','Choose an app for Windows approval')
  root.append(tools,summary,list,scope,alternatives)
  node.append(root)
  function unavailable(){
   if(busy)summary.textContent='Wait for the current operation to finish.'
   return !!busy||loading||opening||accepted||!root.isConnected
  }
  function freeze(on){
   for(const control of root.querySelectorAll('input,button'))control.disabled=on
   root.setAttribute('aria-busy',String(on))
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
   if(opening||loading||accepted)return
   const value=normalized(search.value),key=aliases.get(value)||value
   const matches=apps.filter(a=>normalized(a.name).includes(key))
   matches.sort((a,b)=>Number(normalized(b.name)===key)-Number(normalized(a.name)===key))
   list.replaceChildren();alternatives.replaceChildren()
   list.hidden=!matches.length
   if(!matches.length){
    summary.textContent=apps.length?'No eligible match. Try another name.':'No eligible Windows apps found.'
    alternativesForMissing()
    return
   }
   summary.textContent=matches.length+(matches.length===1?' eligible app':' eligible apps')+' · Choose one to review in Windows.'
   scope.textContent='Opening may bring the app forward and restore its session. No file or command is passed. Window access needs separate approval.'
   for(const app of matches){
    const item=make('li'),title=line('','launchName')
    const kind=app.kind==='packaged'?'Packaged app':'Desktop app'
    const same=matches.filter(a=>a.name===app.name&&a.kind===app.kind)
    const identity=same.length>1?kind+' '+(same.indexOf(app)+1)+' · ID '+app.id.slice(0,10):kind
    title.append(make('b',app.name),make('small',identity))
    item.append(title)
    const review=addButton(item,'Review launch',()=>{
     if(!list.contains(item)||unavailable())return
     action('Opening Windows app',()=>open(app,review))
    })
    review.setAttribute('aria-label','Review launch of '+app.name+' · '+identity)
    list.append(item)
   }
  }
  async function read(){
   const saved=stopGeneration,restore=document.activeElement===refresh
   loading=true;apps=[]
   list.replaceChildren();list.hidden=true;alternatives.replaceChildren();scope.textContent=''
   status.textContent='Windows · Looking up eligible apps…'
   summary.textContent='Checking the Windows app list on this PC.'
   freeze(true)
   try{
    const entries=await invoke('launch_list')
    if(saved!==stopGeneration)throw Error('Lookup stopped.')
    apps=catalog(entries)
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
