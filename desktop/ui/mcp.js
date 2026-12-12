// SPDX-License-Identifier: MIT
// Server descriptions are untrusted text. Nothing here interprets a tool reply
// as markup, an instruction, an executable path or the target of another job.
'use strict'
{
 const panel=$('workConnections'),manage=$('manageMcp')
 const servers=new Map()
 const field=(tag,id,title,placeholder='')=>{
  const node=make(tag)
  node.id=id;node.setAttribute('aria-label',title)
  if(tag!=='select'){
   node.autocomplete='off';node.spellcheck=false;node.placeholder=placeholder
  }
  return node
 }
 const group=(title,control)=>{
  const label=make('label',title)
  label.htmlFor=control.id
  const wrap=line('','connectorField')
  wrap.append(label,control)
  return wrap
 }
 const option=(select,value,title)=>{const el=make('option',title);el.value=value;select.append(el)}
 const set=(node,msg)=>{node.textContent=msg}
 const msg=line('','connectorStatus')
 msg.setAttribute('role','status')
 const list=line('','connectorList')
 const title=line('','connectorTitle')
 title.append(make('b','MCP connections'))
 addButton(title,'Done',()=>{toggle(false);manage.focus()})
 const summary=line('Assign a tool directly in a task, or offer it to the planner. Review each call before it runs. Connections last until you close SwarmOS.','connectorHelp')
 const grid=line('','connectorGrid')
 const name=field('input','mcpName','Connection name','e.g. Design desk')
 name.maxLength=48
 const transport=field('select','mcpTransport','Connect through')
 option(transport,'http','Server URL')
 option(transport,'stdio','Installed program')
 const version=field('select','mcpVersion','MCP version')
 option(version,'legacy','2025 · Initialize')
 option(version,'modern','2026 · Discover')
 const endpoint=field('input','mcpEndpoint','Server URL','http://127.0.0.1:…/mcp')
 endpoint.maxLength=512
 const args=field('textarea','mcpArgs','Launch arguments','[]')
 args.maxLength=4096;args.rows=2
 const urlField=group('Server URL',endpoint)
 const argField=group('Launch arguments · JSON array',args)
 grid.append(group('Name',name),group('Transport',transport),group('MCP version',version))
 const warning=line('','connectorHelp')
 const bar=line('','connectorBar')
 const connect=addButton(bar,'Review connection',discover,'primary')
 panel.append(title,summary,list,grid,urlField,argField,warning,bar,msg)
 manage.setAttribute('aria-controls',panel.id)
 manage.setAttribute('aria-expanded','false')
 const isLocal=()=>transport.value==='stdio'
 function refresh(){
  argField.hidden=!isLocal();urlField.hidden=isLocal()
  set(warning,isLocal()?
   'Choose a trusted MCP server .exe. It runs with your Windows permissions. Leave out keys and passwords.':
   'Streamable HTTP on this PC or public HTTPS. Use an address without keys, passwords or query parameters.')
  set(connect,isLocal()?'Choose program…':'Review connection')
 }
 transport.onchange=()=>{refresh();set(msg,'')}
 refresh()
 function remember(c,map=servers){
  if(!c?.id||!c.label||!c.destination||!c.version||!/^[a-f0-9]{64}$/i.test(c.pin)||
   !Array.isArray(c.tools)||!c.tools.length||map.has(c.id)||
   c.tools.some(t=>!/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(t?.name||'')||t.input_schema?.type!=='object')||
   new Set(c.tools.map(t=>t.name)).size!==c.tools.length)throw Error('The MCP catalog is incomplete.')
  map.set(c.id,c)
 }
 function catalog(){
  updateOffers()
  list.replaceChildren()
  set(manage,'Connections'+(servers.size?' · '+servers.size:''))
  for(const c of servers.values()){
   const entry=line('','connectorEntry')
   const details=make('details')
   const intro=make('summary',c.label+' · '+c.tools.length+' tool'+(c.tools.length===1?'':'s'))
   details.append(intro,make('pre',c.destination),make('small',c.version+' · '+c.tools.map(t=>t.name).join(', ')))
   if(c.skipped)details.append(line(c.skipped+' unsupported tool schemas excluded.'))
   entry.append(details)
   const remove=addButton(entry,'Disconnect',()=>action('Closing connection',async()=>{
    await invoke('mcp_remove',{id:c.id})
    servers.delete(c.id)
    catalog();window.mcpRefresh()
    set(msg,c.label+' disconnected. Choose a new server for affected tasks.')
   }))
   remove.setAttribute('aria-label','Disconnect '+c.label)
   list.append(entry)
  }
 }
 function toggle(open,focus=false){
  panel.hidden=!open
  manage.setAttribute('aria-expanded',String(open))
  if(open&&focus){name.focus();panel.scrollIntoView({block:'nearest'});loadCatalog()}
 }
 manage.onclick=()=>toggle(panel.hidden,true)
 function discover(){
  if(busy)return
  const request={transport:transport.value,label:name.value.trim(),modern:version.value==='modern',
    endpoint:isLocal()?'':endpoint.value.trim(),args:[]}
  if(!request.label){set(msg,'Give this connection a name.');name.focus();return}
  if(!isLocal()&&!request.endpoint){set(msg,'Enter the exact MCP URL.');endpoint.focus();return}
  if(isLocal()){
   try{
    request.args=JSON.parse(args.value.trim()||'[]')
    if(!Array.isArray(request.args)||!request.args.every(v=>typeof v==='string'))throw Error()
   }catch{set(msg,'Enter a JSON list of strings or leave it blank.');args.focus();return}
  }
  action('Checking MCP tools',async()=>{
   set(msg,'Waiting for approval and a tool list…')
   try{
    const result=await invoke('mcp_discover',{request})
    remember(result)
    catalog()
    name.value='';endpoint.value='';args.value=''
    set(msg,result.label+' is ready. Choose Connected app in a task.')
    window.mcpRefresh()
   }catch(e){
    set(msg,typeof e==='string'?e:'Connection failed. Check the server or try another MCP version.')
   }
  })
 }
 // Reloading a WebView restores only this process's in-memory catalog on demand.
 // It never starts a local program or contacts a server.
 async function loadCatalog(){
  if((panel.hidden&&!offerPanel.open)||busy)return
  try{
   const items=await invoke('mcp_catalog')
   if(!Array.isArray(items)||busy)return
   const next=new Map()
   for(const item of items)remember(item,next)
   const different=next.size!==servers.size||items.some(c=>JSON.stringify(servers.get(c.id))!==JSON.stringify(c))
   if(!different)return
   servers.clear()
   for(const [id,c] of next)servers.set(id,c)
   catalog();window.mcpRefresh()
  }catch{set(msg,'Unable to read the current session. Try again.')}
 }
 function populate(select,items,empty){
  select.replaceChildren()
  option(select,'',empty)
  for(const [key,title] of items)option(select,key,title)
 }
 // Offers are one-use suggestions, never bindings or approval. Full catalog
 // snapshots stay here. Only IDs, names and kinds go to the native broker,
 // which replaces each tool with an alias before calling the model.
 const kinds={lookup:'Look up',read:'Read',create:'Create',update:'Update',export:'Export',notify:'Notify',other:'Other'}
 const offerPanel=make('details'),offerTitle=make('summary')
 offerPanel.id='mcpOffers'
 const offerList=line('','offerList'),offerGrid=line('','connectorPick')
 const choice=field('select','offerTool','Tool to offer'),purpose=field('select','offerKind','Tool purpose')
 const offerTarget=line('','connectorTarget'),offerNote=line('','connectorStatus')
 offerNote.setAttribute('role','status')
 populate(purpose,Object.entries(kinds),'Choose purpose')
 const offerHelp=line('For the next plan, the model sees only a tool alias and your chosen purpose alongside the goal. Names, destinations, schemas and arguments stay out of the planning prompt. You review each call separately.','connectorHelp')
 const openConnections=addButton(offerGrid,'Add connection',()=>toggle(true,true))
 const offerForm=line('','connectorPick')
 offerForm.append(group('Connected tool',choice),group('Purpose',purpose))
 const offerButton=addButton(offerForm,'Offer tool',()=>{
  if(busy)return
  const item=choices[choice.value]
  if(!item||!Object.hasOwn(kinds,purpose.value)){
   set(offerNote,'Choose a tool and purpose first.')
   ;(item?purpose:choice).focus()
   return
  }
  if(offers.length>=6||offers.some(o=>o.connection===item.connection&&o.tool===item.tool))return
  offers.push({...item,kind:purpose.value})
  updateOffers();window.mcpRefresh()
  set(offerNote,'Added tool_'+offers.length+' for the next proposal.')
  ;(offerForm.hidden?offerTitle:choice).focus()
 })
 offerButton.id='offerAdd'
 openConnections.id='offerConnect'
 offerPanel.append(offerTitle,offerHelp,offerList,offerForm,offerTarget,offerGrid,offerNote)
 $('workGoal').after(offerPanel)
 let offers=[],choices=[],generation=0
 const fingerprint=c=>JSON.stringify(c)
 function validChoice(o){
  const c=servers.get(o.connection)
  return c&&fingerprint(c)===o.identity&&c.tools.some(t=>t.name===o.tool)
 }
 function showTarget(){
  const row=choices[choice.value]
  set(offerTarget,row?servers.get(row.connection).destination:'')
 }
 choice.onchange=showTarget
 function updateOffers(){
  generation++
  const previous=offers.length
  offers=offers.filter(validChoice)
  set(offerNote,previous!==offers.length?'An offered tool changed. Choose it again.':'')
  set(offerTitle,'Tool suggestions · '+(offers.length?offers.length+' for next plan':'Off'))
  offerList.replaceChildren()
  for(const [i,o] of offers.entries()){
   const entry=line('','offerEntry'),detail=line('')
   const server=servers.get(o.connection),alias='tool_'+(i+1)
   detail.append(make('b',alias+' · '+kinds[o.kind]),line(server.label+' / '+o.tool),
     line(server.destination,'connectorTarget'))
   entry.append(detail)
   addButton(entry,'Remove',()=>{
    if(busy||offers[i]!==o)return
    offers.splice(i,1);updateOffers();window.mcpRefresh();choice.focus()
   }).setAttribute('aria-label','Remove '+alias)
   offerList.append(entry)
  }
  choices=[]
  for(const c of servers.values()){
   const identity=fingerprint(c)
   for(const tool of c.tools)if(!offers.some(o=>o.connection===c.id&&o.tool===tool.name))
    choices.push({connection:c.id,tool:tool.name,identity})
  }
  populate(choice,choices.map((o,i)=>[String(i),servers.get(o.connection).label+' / '+o.tool]),'Choose tool')
  purpose.value='';showTarget()
  offerForm.hidden=!choices.length||offers.length===6
  offerGrid.hidden=!!servers.size
 }
 offerPanel.ontoggle=()=>{if(offerPanel.open)loadCatalog()}
 updateOffers()
 window.clearMcpOffers=()=>{
  if(offers.length||choice.value||purpose.value){
   offers=[]
   updateOffers()
  }
  offerPanel.open=false
 }
 window.mcpOfferCount=()=>offers.length
 window.mcpProposal=()=>{
  const version=generation
  const selected=offers.map(({connection,tool,kind})=>({connection,tool,kind}))
  return {selected,apply(jobs,suggestions=[]){
   const invalid=()=>{throw Error('A suggested tool did not match your selections. Review the connections and plan again.')}
   const slots=new Set(),used=new Set()
   if(!Array.isArray(suggestions)||suggestions.length>selected.length||
      (selected.length&&(!suggestions.length||version!==generation))||
      jobs.filter(j=>j.tool==='mcp').length!==suggestions.length)invalid()
   for(const s of suggestions){
    if(!s||Object.keys(s).sort().join()!=='connection,kind,offer,slot,tool'||
       !Number.isInteger(s.slot)||slots.has(s.slot)||jobs[s.slot]?.tool!=='mcp'||
       !Number.isInteger(s.offer)||used.has(s.offer))invalid()
    const o=offers[s.offer]
    if(!o||!validChoice(o)||o.connection!==s.connection||o.tool!==s.tool||o.kind!==s.kind)invalid()
    slots.add(s.slot);used.add(s.offer)
    const job=jobs[s.slot]
    job.connectionChoice={id:o.connection,identity:o.identity}
    job.suggestion={tool:o.tool,alias:'tool_'+(s.offer+1),purpose:kinds[o.kind]}
   }
   if(selected.length)window.clearMcpOffers()
  }}
 }
 const json=v=>JSON.stringify(v,null,2)
 function toolForm(parent,tool,input,save){
  const schema=tool.input_schema
  const properties=Object.entries(schema.properties||{})
  if(!properties.length||properties.length>12||
    !properties.every(([,p])=>['boolean','integer','number','string'].includes(p.type)))return
  const form=line('','connectorValues')
  let value
  try{value=JSON.parse(input.value)}catch{return}
  if(!value||Array.isArray(value)||typeof value!=='object')return
  for(const [key,p] of properties){
   const required=schema.required?.includes(key)
   const id=input.id+'-'+key
   const label=key+(required?' *':'')
   const items=p.enum||(p.type==='boolean'?[false,true]:null)
   const control=field(items?'select':'input',id,label,p.type)
   if(items){
    option(control,'','Choose…')
    items.forEach((v,i)=>option(control,String(i),String(v)))
    control.value=Object.hasOwn(value,key)?String(items.indexOf(value[key])):''
   }else{
    if(['integer','number'].includes(p.type)){
     control.type='number';control.step=p.type==='integer'?'1':'any'
     if(p.minimum!=null)control.min=p.minimum
     if(p.maximum!=null)control.max=p.maximum
    }
    if(Object.hasOwn(value,key))control.value=String(value[key])
   }
   control.oninput=()=>{
    if(control.value==='')delete value[key]
    else if(items)value[key]=items[Number(control.value)]
    else if(control.type==='number')value[key]=control.valueAsNumber
    else value[key]=control.value
    input.value=json(value);save()
   }
   if(required)control.setAttribute('aria-required','true')
   form.append(group(label,control))
  }
  parent.append(form)
  return true
 }
 window.mcpLane=(job,index,lane,changed)=>{
  if(job.tool!=='mcp')return
  const groupId='connector'+index
  const holder=line('','connectorSettings')
  const top=line('','connectorPick')
  const app=field('select',groupId+'App','Connection for task '+(index+1))
  const tool=field('select',groupId+'Tool','MCP tool for task '+(index+1))
  populate(app,[...servers.values()].map(c=>[c.id,c.label]),servers.size?'Choose connection':'No connections')
  const nested=line('','connectorParams')
  const renderTool=()=>{
   nested.replaceChildren()
   const connection=servers.get(app.value)
   const selected=connection?.tools.find(t=>t.name===tool.value)
   if(!selected){delete job.binding;return}
   const current=job.binding
   const input=field('textarea',groupId+'Args','JSON arguments for task '+(index+1))
   input.className='connectorJson';input.rows=4;input.maxLength=8192
   input.value=current&&current.connection===app.value&&current.tool===tool.value?current.arguments:'{}'
   const save=()=>{
    job.binding={connection:app.value,tool:tool.value,arguments:input.value}
    changed()
   }
   if(!job.suggestion||current)job.binding={connection:app.value,tool:tool.value,arguments:input.value}
   input.addEventListener('input',save)
   const schema=make('details')
   schema.append(make('summary','Server description and schema · untrusted'),
     make('pre',(selected.description||'No description')+'\n\n'+json(selected.input_schema)))
   const raw=make('details')
   raw.append(make('summary','JSON arguments'),input)
   const help=make('small','The tool receives only these arguments. Never enter passwords or keys.')
   if(job.rawArgs||!toolForm(nested,selected,input,save))raw.open=true
   input.addEventListener('input',()=>{
    job.rawArgs=true
    nested.querySelector('.connectorValues')?.remove()
   },{once:true})
   const destination=line(connection.destination,'connectorTarget')
   nested.prepend(destination)
   if(job.suggestion){
    nested.prepend(make('b','Suggested · '+job.suggestion.alias+' · '+job.suggestion.purpose,'offerBadge'))
    if(!selected.input_schema.required?.length&&!current){
     const empty=addButton(nested,'Use empty arguments {}',()=>{
      if(input.value.trim()!=='{}')return
      save();empty.remove()
     })
     input.addEventListener('input',()=>empty.remove(),{once:true})
     nested.querySelector('.connectorValues')?.addEventListener('input',()=>empty.remove(),{once:true})
    }
   }
   nested.append(help,raw,schema)
  }
  const renderApp=()=>{
   const c=servers.get(app.value)
   populate(tool,c?.tools.map(t=>[t.name,t.name])||[],'Choose tool')
   tool.disabled=!c;tool.dataset.unavailable=String(!c)
   if(job.binding&&job.binding.connection===app.value)tool.value=job.binding.tool
   else if(job.suggestion)tool.value=job.suggestion.tool
   renderTool()
  }
  const previous=job.connectionChoice
  const current=servers.get(previous?.id)
  if(!current||previous.identity!==fingerprint(current)){
   delete job.connectionChoice;delete job.binding;delete job.rawArgs;delete job.suggestion
  }
  app.value=job.connectionChoice?.id||''
  app.onchange=()=>{
   const c=servers.get(app.value)
   delete job.binding;delete job.rawArgs;delete job.suggestion
   job.connectionChoice=c?{id:c.id,identity:fingerprint(c)}:null
   renderApp();changed()
  }
  tool.onchange=()=>{delete job.binding;delete job.rawArgs;delete job.suggestion;renderTool();changed()}
  top.append(group('Connection',app),group('Tool',tool))
  addButton(top,'+ Connect',()=>toggle(true,true))
  holder.append(top,nested);lane.append(holder)
  renderApp()
 }
 // The backend checks duplicates, numeric precision, schema and approval.
 // Check the exact lane-to-call mapping again before displaying consent.
 const equal=(a,b)=>{
  if(a===b)return true
  if(!a||!b||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false
  const keys=Object.keys(a)
  return keys.length===Object.keys(b).length&&keys.every(k=>Object.hasOwn(b,k)&&equal(a[k],b[k]))
 }
 window.mcpReview=(summaries,box,bindings)=>{
  const seen=new Set()
  for(const call of summaries){
   const server=servers.get(call.connection)
   const wanted=bindings.find(b=>b.slot===call.slot)
   if(!server||!wanted||wanted.connection!==call.connection||wanted.tool!==call.tool||
     !equal(JSON.parse(wanted.arguments),call.arguments)||
     !Number.isInteger(call.slot)||seen.has(call.slot)||call.label!==server.label||
     call.destination!==server.destination||call.catalog_hash!==server.pin||
     server.version!==call.version||!server.tools.some(t=>t.name===call.tool))
    throw Error('A connection changed. Reconnect and review this plan again.')
   seen.add(call.slot)
   const row=line('','reviewJob connectorReview')
   row.append(make('b','Task '+(call.slot+1)+' → '+call.label+' · '+call.tool),
    make('pre',call.destination),make('pre',json(call.arguments)),
    make('small','MCP '+call.version+' · One call · Catalog '+server.pin.slice(0,12)))
   box.append(row)
  }
  box.append(line('A connected app may send information, change files or incur charges. You’ll approve each call in Windows before work begins. A stop cannot undo actions already received.','risk'))
 }
}
