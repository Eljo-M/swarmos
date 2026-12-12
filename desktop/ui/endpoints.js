// SPDX-License-Identifier: MIT
// The backend owns credentials, the connection generation, model identity and approvals.
'use strict'
;(() => {
 const presets={
  ollama:[11434,'Ollama','Use a running Ollama server on this PC. Only locally installed text models appear.'],
  unsloth:[8888,'Unsloth Studio','Start Studio with --disable-tools and load a text model. A server that forces tools on can override the app’s request. Use an inference-only Studio key.'],
  lmstudio:[1234,'LM Studio','Start the developer server and load a model in LM Studio before checking.'],
  llamacpp:[8080,'llama.cpp','Connect to llama-server on this PC. Use the port shown at startup.'],
  openai:[1234,'OpenAI-compatible','Use a local server that supports the OpenAI models and chat APIs. Use Online for cloud keys.']
 }
 const sessions=new Map(),members=new Map()
 const kind=$('serverKind'),port=$('chatPort'),key=$('serverKey'),filter=$('serverFilter'),status=$('serverStatus')
 const locked=()=>pending||!!busy||scanning
 let pending=false
 const nameOf=({kind,port})=>presets[kind][1]+' · '+port
 const serverID=({kind,port})=>kind+':'+port
 const okPort=s=>/^[1-9]\d{3,4}$/.test(s)&&Number(s)>=1024&&Number(s)<=65535
 const tokenOK=(k,t)=>!t?k!=='unsloth':k!=='ollama'&&/^[a-zA-Z0-9_.+~=/\-]{16,1024}$/.test(t)&&
  (k==='unsloth'?t.startsWith('sk-unsloth-'):!/^(?:sk-|AIza|gh[pousr]_|github_pat_|xox[baprs]-)/i.test(t))
 function notify(message,failed=false){
  status.textContent=message
  status.classList.toggle('epIssue',failed)
 }
 function resetKey(){key.value=''}
 function sync(blocked=locked()){
  blocked=blocked||pending
  for(const node of $('serverModels').querySelectorAll('select,input,button'))node.disabled=blocked||node.dataset.unavailable==='true'
  $('ollamaServer').disabled=$('unslothServer').disabled=blocked
  $('serverSessions').setAttribute('aria-busy',String(pending))
 }
 function preset(){
  resetKey();notify('')
  const [number,,hint]=presets[kind.value]
  port.value=String(number)
  $('serverSecret').hidden=kind.value==='ollama'
  key.required=kind.value==='unsloth'
  $('serverKeyLabel').textContent=key.required?'Inference key':'Server token · Optional'
  key.placeholder=key.required?'sk-unsloth-…':'Only if required by the server'
  text('serverHelp',hint)
  sync()
 }
 function direct(name){
  if(locked())return
  $('showServers').click()
  kind.value=name;preset()
  ;(key.required?key:port).focus()
 }
 const messages=new Set([
  'Approval declined or interrupted.',
  'The server refused access. Check its API token and inference permissions.',
  'The local model server did not return a usable response. Check its port and API.',
  'No compatible text models. Check the selected server and its model library.',
  'Enter a separate session token issued by this server. Never enter a cloud API key.',
  'Disconnect an unused model server first.',
  'Too many text models. Narrow the server catalog first.',
  'Server metadata was unsafe, ambiguous or incompatible.'
 ])
 const validLabel=s=>typeof s==='string'&&/^[A-Za-z0-9][A-Za-z0-9_./:+() -]{0,179}$/.test(s)&&s.trim()===s&&
  !/(?:\.\.|\/\/|localhost:|127\.0\.0\.1:|  |[/:]$|sk-unsloth-)/i.test(s)
 function matches(ids,old){
  const expected=new Set(old?.models.map(m=>m.id))
  return Array.isArray(ids)&&ids.length===expected.size&&ids.every(id=>expected.delete(id))
 }
 function valid(p,k,n,authenticated,old){
  if(!p||p.kind!==k||p.port!==n||p.credentialed!==authenticated||!matches(p.removed,old)||
    !Array.isArray(p.models)||p.models.length<1||p.models.length>256||
    !Array.isArray(p.facts)||p.facts.length!==p.models.length)return false
  const unique=new Set()
  return p.models.every((m,i)=>{
   const f=p.facts[i]
   if(!m||!f||typeof m.id!=='string'||!/^[a-f0-9]{64}$/.test(m.id)||unique.has(m.id)||catalog.has(m.id)||
      !validLabel(m.label)||m.provider!==(k==='ollama'?'Ollama API':'Local API')||m.parts!==1||
      !Number.isSafeInteger(m.bytes)||m.bytes<0||m.bytes>2**50||f.id!==m.id||
      ![f.loaded,f.vision,f.tools].every(v=>v===null||typeof v==='boolean')||
      !(f.quant===null||typeof f.quant==='string'&&/^[\w.\-]{0,32}$/.test(f.quant))||
      !(f.context===null||Number.isSafeInteger(f.context)&&f.context>0&&f.context<=1e8))return false
   unique.add(m.id);return true
  })
 }
 function forget(session){
  if(!session)return
  sessions.delete(serverID(session))
  for(const m of session.models){
   members.delete(m.id);catalog.delete(m.id)
   if(selected?.id===m.id)chooseModel(null)
  }
 }
 function pick(m){
  if(locked()||!members.has(m.id))return
  resetKey()
  chooseModel(m);listModels();$('picker').close()
  const field=$('revisionEditor').hidden?'workGoal':'revisionFeedback'
  $(current==='work'?field:'prompt').focus()
 }
 function render(){
  const host=$('serverSessions'),q=filter.value.toLowerCase().trim()
  host.replaceChildren()
  filter.hidden=members.size<5
  if(filter.hidden)filter.value=''
  let shown=0
  for(const s of sessions.values()){
   const section=make('section','','epSession')
   const header=line('','epTitle')
   const ident=line(nameOf(s))
   ident.append(make('small',s.credentialed?'Token in memory':'No token'))
   header.append(ident)
   const remove=addButton(header,'Disconnect',()=>change(s))
   remove.setAttribute('aria-label','Disconnect '+nameOf(s))
   section.append(header)
   const list=line('','epChoices')
   for(const [i,m] of s.models.entries()){
    if(!filter.hidden&&q&&!(nameOf(s)+' '+m.label).toLowerCase().includes(q))continue
    const f=s.facts[i],needsLoad=['unsloth','lmstudio'].includes(s.kind)&&f.loaded!==true
    const active=m.id===selected?.id
    const b=addButton(list,'',()=>pick(m))
    b.dataset.unavailable=String(needsLoad)
    b.setAttribute('aria-pressed',String(active))
    const caption=line(m.label)
    const detail=[f.quant,f.context?f.context.toLocaleString('en-US')+' context':'',
     f.loaded===null?'Load state unknown':f.loaded?'Loaded':'Not loaded'].filter(Boolean).join(' · ')
    caption.append(make('small',detail))
    const action=needsLoad?'Load in '+presets[s.kind][1]:active?'Selected':'Use'
    b.append(caption,make('span',action))
    shown++
   }
   if(list.childElementCount)section.append(list)
   host.append(section)
  }
  if(!shown&&members.size)host.prepend(line('No matching models.','epNone'))
  sync()
 }
 async function change(disconnect){
  if(locked())return
  const k=disconnect?.kind||kind.value,n=disconnect?.port||Number(port.value)
  if(!disconnect&&!okPort(port.value)){
   resetKey();notify('Enter a port between 1024 and 65535.',true);port.focus();return
  }
  if(!disconnect&&!tokenOK(k,key.value)){
   resetKey();notify(k==='unsloth'?'Enter an inference-only Studio key.':'Use a local server token, or leave it blank. Cloud keys belong in Online.',true)
   key.focus();return
  }
  const id=serverID({kind:k,port:n}),old=sessions.get(id)
  if(disconnect&&old!==disconnect)return
  const authenticated=!!key.value
  pending=scanning=true;syncChat();sync()
  notify(disconnect?'Disconnecting…':'Waiting for Windows approval and the server catalog…')
  try{
   const call=disconnect?invoke('endpoint_disconnect',{kind:k,port:n}):
    invoke('endpoint_probe',{kind:k,port:n,key:key.value})
   resetKey()
   const response=await call
   if(disconnect?!matches(response,old):!valid(response,k,n,authenticated,old)){
    forget(old)
    notify('The connection could not be verified. Rescan On this PC to reset local servers.',true)
    return
   }
   forget(old)
   filter.value=''
   if(disconnect)notify(nameOf(old)+' disconnected.')
   else{
    sessions.set(id,response)
    for(const m of response.models){members.set(m.id,response);catalog.set(m.id,m)}
    const count=response.models.length
    notify(count+' model'+(count===1?'':'s')+' found on '+nameOf(response)+'. Choose one below.')
   }
  }catch(e){
   const message=String(e?.message||e)
   notify(messages.has(message)?message:disconnect?'Could not disconnect. Rescan to reset local servers.':'Could not list models. Check the server, port and token.',true)
  }finally{
   resetKey();pending=scanning=false
   listModels();render();syncChat()
  }
 }
 $('ollamaServer').onclick=()=>direct('ollama')
 $('unslothServer').onclick=()=>direct('unsloth')
 $('serverCheck').onclick=()=>change()
 kind.onchange=preset
 port.oninput=()=>{resetKey();notify('')}
 for(const e of [port,key])e.onkeydown=ev=>{
  if(ev.key==='Enter'&&!ev.isComposing){ev.preventDefault();change()}
 }
 filter.oninput=render
 $('picker').addEventListener('close',resetKey)
 window.endpointUI={
  has:id=>members.has(id),
  available(id){
   const s=members.get(id)
   return !s||!['unsloth','lmstudio'].includes(s.kind)||s.facts.some(f=>f.id===id&&f.loaded===true)
  },
  describe:id=>members.has(id)?nameOf(members.get(id)):'',
  pending:()=>pending,sync,
  source(open){
   resetKey()
   if(!open)return
   const s=members.get(selected?.id)
   if(s){kind.value=s.kind;preset();port.value=String(s.port)}
   filter.value='';render()
  },
  clear(){
   resetKey()
   for(const s of sessions.values())forget(s)
   filter.value='';notify('');render()
  }
 }
 preset()
})()
