'use strict'
const catalog=new Map()
const onlineModel=m=>!!m&&['OpenAI','Anthropic','Gemini','OpenRouter'].includes(m.provider)
const chatTurns=new WeakMap()
let hostTurn=null
let selected=null,scanning=false,turns=0,activeTurn=null
const line=(v,c)=>make('div',v,c)
const modelTitle=m=>m.label.replace(/^Qwen3\.5-4B-Q4_K_M$/i,'Qwen 3.5 · 4B').replace(/^Qwen2\.5-0\.5B-Instruct-Q4_K_M$/i,'Qwen 2.5 · 0.5B')
const info=m=>[window.endpointUI?.describe(m.id)||m.provider,m.bytes?(m.bytes>1e9?(m.bytes/1e9).toFixed(1)+' GB':Math.round(m.bytes/1e6)+' MB'):'',m.parts>1?m.parts+' parts':''].filter(Boolean).join('  ·  ')
function chooseModel(m){
 window.roleUI?.primary(m)
 selected=m
 text('selected',m?modelTitle(m):'Select a model')
 text('provider',m?.provider||'');$('provider').hidden=!m
 text('modelName',m?modelTitle(m):'Model library')
 text('modelInfo',m?info(m):'Choose a GGUF or server')
 $('chooseModel').title=m?m.label+' · '+info(m):'Select a model'
 syncChat()
}
function listModels(){
 window.roleUI?.reconcile()
 $('choices').replaceChildren()
 for(const m of catalog.values()){
 if(onlineModel(m)||window.endpointUI?.has(m.id))continue
 const b=addButton($('choices'),'',()=>{
  chooseModel(m);$('picker').close()
  const field=$('revisionEditor').hidden?'workGoal':'revisionFeedback'
  $(current==='work'?field:'prompt').focus()
 })
 b.append(line(m.label),make('small',info(m)))
 b.setAttribute('aria-pressed',String(m.id===selected?.id))
 }
 text('count',catalog.size||'')
 const total=[...catalog.values()].filter(m=>m.provider.startsWith('Ollama')).length
 text('ollamaInfo',total?total+' Ollama entries':'No Ollama models found yet')
}
async function inventory(mode){
 if(busy||scanning)return
 scanning=true;syncChat();text('catalogStatus','Reading catalog…')
 try{
 const items=await invoke('inventory',{mode,port:mode==='server'?Number($('chatPort').value):0})
 if(mode==='scan'){
  window.endpointUI?.clear()
  for(const [id,m] of catalog)if(!onlineModel(m))catalog.delete(id)
 }
 for(const m of items)catalog.set(m.id,m)
 const small=items.find(m=>m.provider==='Bundled'&&/^qwen2\.5-0\.5b-instruct-q4_k_m$/i.test(m.label))
 const large=items.find(m=>m.provider==='Bundled'&&/^qwen3\.5-4b-q4_k_m$/i.test(m.label)&&m.bytes===2740937888)
 const machine=large&&!selected?await window.refreshCompute?.():null
 const recommended=large&&machine?.recommend_4b?large:small
 chooseModel(catalog.get(selected?.id)||recommended||null)
 listModels()
 text('catalogStatus',items.length?'':'No compatible entries. Select the first shard for a split GGUF.')
 }catch(e){text('catalogStatus',String(e))}
 finally{scanning=false;syncChat()}
}
for(const b of document.querySelectorAll('[data-source]'))b.onclick=()=>inventory(b.dataset.source)
$('library').onclick=$('swap').onclick=$('chooseModel').onclick=()=>{listModels();window.openModelPicker?.();$('picker').showModal()}
$('close').onclick=()=>$('picker').close()
$('inspectGuest').onclick=()=>{tab('seats');$('guest').open=true}
$('startDesks').onclick=()=>{$('mode').value='desks';sizing();tab('chat');$('prompt').focus()}
$('startAudit').onclick=()=>tab('files')
let displays=[],targetDisplay=null,readingDisplays=false,mustSelect=false
const displayReady=()=>!readingDisplays&&(!!targetDisplay||(!mustSelect&&displays.length===1))
const layoutKey=list=>JSON.stringify(list.map(d=>[d.id,d.x,d.y,d.width,d.height,d.primary,d.dpi]))
function selectDisplay(){
 targetDisplay=displays.find(d=>d.id===$('display').value)||null
 if(targetDisplay)mustSelect=false
 updateDisplay()
 syncChat()
}
function updateDisplay(){
 const d=targetDisplay||(!mustSelect&&displays.length===1?displays[0]:null)
 for(const button of $('displayMap').children)button.setAttribute('aria-pressed',String(button.value===d?.id))
 text('displayHint',!d?mustSelect?'Display setup changed. Choose a display again.':'Choose where to run Windows actions.':
  d.width+' × '+d.height+' available · '+Math.round(100*d.dpi/96)+'% scale')
 text('calcTarget',d&&!targetDisplay?'Use Standard Calculator at zero or let SwarmOS open it. Opening it may take focus.':'Open Standard Calculator at zero on the selected display before approving.')
}
function drawDisplays(){
 const select=$('display'),map=$('displayMap')
 select.replaceChildren();map.replaceChildren()
 if(displays.length!==1||mustSelect){
  const placeholder=make('option','Choose a display…')
  placeholder.value='';placeholder.disabled=true;placeholder.selected=!targetDisplay
  select.append(placeholder)
 }
 map.hidden=displays.length<2
 const x=Math.min(...displays.map(d=>d.x)),y=Math.min(...displays.map(d=>d.y))
 const w=Math.max(...displays.map(d=>d.x+d.width))-x,h=Math.max(...displays.map(d=>d.y+d.height))-y
 for(const [i,d] of displays.entries()){
  const n=/DISPLAY(\d+)$/i.exec(d.id)?.[1]||String(i+1)
  const label='Display '+n+(d.primary?' · Main':'')
  const option=make('option',label)
  option.value=d.id;option.selected=d.id===targetDisplay?.id
  select.append(option)
  if(map.hidden)continue
  const button=addButton(map,n,()=>{select.value=d.id;selectDisplay()})
  button.title=label+' · '+d.width+' × '+d.height+' at ('+d.x+', '+d.y+')'
  button.setAttribute('aria-label',button.title);button.value=d.id
  Object.assign(button.style,{left:100*(d.x-x)/w+'%',top:100*(d.y-y)/h+'%',width:100*d.width/w+'%',height:100*d.height/h+'%'})
 }
 updateDisplay()
}
async function refreshDisplays(preflight=false){
 if(readingDisplays||(busy&&!preflight))return false
 readingDisplays=true;syncChat()
 try{
  const next=await invoke('displays')
  if(!Array.isArray(next)||!next.length||next.some(d=>typeof d.id!=='string'||!d.id||
     ![d.x,d.y,d.width,d.height,d.dpi].every(Number.isFinite)||d.width<=0||d.height<=0||d.dpi<=0)
     ||new Set(next.map(d=>d.id)).size!==next.length)throw Error('No usable display.')
  next.sort((a,b)=>a.x-b.x||a.y-b.y||a.id.localeCompare(b.id))
  const changed=displays.length&&layoutKey(next)!==layoutKey(displays)
  if(changed){targetDisplay=null;mustSelect=true}
  else targetDisplay=next.find(d=>d.id===targetDisplay?.id)||null
  displays=next;drawDisplays()
  return !changed
 }catch{
  mustSelect=mustSelect||!!displays.length
  displays=[];targetDisplay=null
  $('displayMap').replaceChildren();$('displayMap').hidden=true
  $('display').replaceChildren(make('option','No display available'))
  text('displayHint','Could not read Windows displays. Check your monitors and refresh.')
  return false
 }finally{readingDisplays=false;syncChat()}
}
window.refreshDisplays=refreshDisplays
$('display').onchange=selectDisplay
$('refreshDisplays').onclick=()=>refreshDisplays()
// Keep the draft advisory and dispatch on the same local decision. A
// clarification is never a partial task, even if no model is selected.
function checkGoal(prompt){
 if(!prompt.trim())return null
 try{return window.goalGuard?.check(prompt.trim())||null}
 catch{return {kind:'clarify',title:'Check this request',detail:'Please edit the request and try again.',choices:[]}}
}
function intentLabel(route){
 if(!route)return ''
 switch(route.kind){
  case 'clarify':case 'restricted':return 'Review your request · Nothing will run or be sent'
  case 'lab':return 'Build & test · Review your brief before generating or running any code'
  case 'queue':return selected?'Plan several tasks · Review each action separately':'Arrange tasks manually · Review each action separately'
  case 'parallel':return route.jobs.length+' public searches · Review topics and worker limits before sharing'
  case 'gallery':{
   const n=window.taskIntent.workers(route,$('mode').value,$('recommend').checked,$('size').value)
   return n+(n===1?' image worker':' image workers')+' · Wikimedia Commons · Review search before sharing the subject'
  }
  case 'web':return 'Review exact public links · WSL reads text without running page scripts'
  case 'research':return 'Research library · Review the topic before searching public indexes'
  case 'reconcile':return 'Compare a statement and ledger · Choose two files before any local read'
  case 'local':return 'Local search · Pick a folder before reading any files'
  case 'sources':return 'English Wikipedia · Review the search before sharing the subject'
  case 'launch':return route.arrange?route.apps.length+' Windows apps · Review launches, then choose windows to arrange':route.apps?route.apps.length+' Windows apps · Review launches before selecting windows':'Installed Windows apps · Choose and approve before launch'
  case 'connect':return 'Choose a connection and review permissions first'
  case 'arrange':return 'Choose two to four open windows · Preview positions and approve before moving or resizing'
  case 'readers':return 'Compare visible controls · Choose two to four windows and approve one read-only scan'
  case 'notepad':case 'calculator':case 'access':return 'Use this PC · Review before making any change'
  case 'work':return 'Plan files in Work · Review tasks before saving'
  case 'files':return 'Review selected files · Keep originals in place'
  case 'limit':return route.message
  default:return ''
 }
}
let pictureSizing=false,regularCount=2
function syncRoute(route){
 const slider=$('size'),rec=$('recommend').checked,solo=$('mode').value==='single'
 if((route?.kind==='gallery'||route?.kind==='parallel')&&!busy){
  const many=route.kind==='parallel'
  if(!pictureSizing)regularCount=Number(slider.value)
  pictureSizing=true
  slider.max=String(route.count)
  slider.style.setProperty('--size-steps',route.count)
  const n=window.taskIntent.workers(route,$('mode').value,rec,slider.value)
  if(rec)slider.value=String(n)
  text('sizeValue',String(n))
  text('sizeHelp',many?(n===1?'search worker':'search workers'):(n===1?'image worker':'image workers'))
  text('howMany',n+(n===1?' worker':' workers'))
  slider.setAttribute('aria-valuetext',many?String(n)+' workers across '+route.jobs.length+' searches':String(n)+' image workers, '+route.count+' pictures')
  slider.title=$('recommend').title=many?'Limit the total number of active workers across all searches.':'Each available worker handles one picture at a time. One Index search is shared.'
 }else if(!busy&&pictureSizing){
  pictureSizing=false;slider.max='4';slider.value=String(regularCount)
  slider.style.removeProperty('--size-steps')
  if($('members').childElementCount===1&&['statusCoordinator','statusAssistant'].some(id=>$(id)?.textContent==='Idle'))
   text('howMany',solo?'Solo':rec?'Recommended':regularCount+(regularCount===1?' agent':' agents'))
  const range=$('mode').value==='auto'?'0–4':'2–4'
  text('sizeValue',rec?range:slider.value);text('sizeHelp','+ coordinator')
  slider.setAttribute('aria-valuetext',rec?'Recommended, '+range+' agents':slider.value)
  slider.title=$('recommend').title='Choose a fixed number of specialists or let your model decide.'
 }
 if(!pictureSizing&&!busy&&rec)text('sizeValue',$('mode').value==='auto'?'0–4':'2–4')
 if(!$('welcome').hidden){
  const description=solo?'Chat directly with your selected model.':
      $('mode').value==='auto'?'Type your own task or choose a tool. Plan work for multiple deliverables.':'Your model assigns roles and divides the work.'
  text('explain',!selected&&!scanning?'Choose a model to chat, or try a search or Windows action. Local work needs no SwarmOS account.':description)
 }
}
function toolCard(panel,route,prompt){
 const title=route.kind==='limit'?route.message:'This action needs a specific tool and your approval.'
 const body=line('','body'),actions=line('','actions left')
 panel.status.textContent=route.kind==='limit'?'Adjust the request':'Choose how to proceed'
 body.append(make('p',title))
 if(route.kind==='connect'){
  body.append(make('p','No account was opened and nothing was sent or changed. Choose an app and tool for this task, or inspect a window that’s already open.'))
  addButton(actions,'Choose connection',()=>window.openMcpConnections(prompt))
  addButton(actions,'Inspect an open app',()=>window.openAccess({action:prompt}))
 }
 addButton(actions,'Edit request',()=>{
  if($('prompt').value.trim()&&$('prompt').value!==prompt&&!confirm('Replace the draft with this request?'))return
  $('prompt').value=prompt;syncChat();$('prompt').focus()
 })
 panel.node.append(body,actions);scrollEnd()
}
async function directTask(route,prompt,panel,workerCount){
 const generation=stopGeneration
 if(!panel.node.isConnected)return
 if(route.kind==='parallel'){
  if(window.prepareParallelRead)window.prepareParallelRead({jobs:route.jobs,workers:workerCount},panel)
  else {panel.status.textContent='Search planning is unavailable. Nothing was sent.';$('prompt').value=prompt}
  syncChat();return
 }
 if(route.kind==='web'){window.prepareWebReader(route,panel);syncChat();return}
 if(route.kind==='research'){window.prepareResearch(route,panel);syncChat();return}
 if(route.kind==='reconcile'){window.prepareReconcile(panel);syncChat();return}
 if(route.kind==='local'){window.prepareLocalSearch(route,panel);syncChat();return}
 if(route.kind==='limit'||route.kind==='connect'){toolCard(panel,route,prompt);return}
 const label={gallery:'Finding pictures',sources:'Finding sources',launch:'Looking up apps'}[route.kind]
 if(!label)return
 let started=false,failed=false
 await action(label,async()=>{
  started=true
  try{
   if(route.kind==='gallery'){
    text('howMany',workerCount+' image '+(workerCount===1?'worker':'workers'))
    $('members').replaceChildren()
    for(let i=0;i<workerCount;i++)member('photo'+i,'Agent '+(i+1),route.query,['mint','lilac','sky','peach'][i%4],'Waiting')
    const result=await window.runGallery({query:route.query,count:route.count,workers:workerCount},panel)
    if(generation!==stopGeneration||!panel.node.isConnected)return
    for(let i=0;i<workerCount;i++){
     const count=result.photos.filter(p=>p.slot%workerCount===i).length
     text('statusphoto'+i,count?count+' saved':'No result')
    }
   }else if(route.kind==='sources'){
    await window.runSources({query:route.query},panel)
   }else if(route.kind==='launch'){
    await window.runLauncher({query:route.query,apps:route.apps,arrange:route.arrange},panel)
   }
  }catch(err){
   failed=true
   if(route.kind==='gallery')for(let i=0;i<workerCount;i++)text('statusphoto'+i,'Stopped')
   if(panel.node.isConnected)offerRecovery(panel,prompt,generation!==stopGeneration,err)
  }
 })
 if(!panel.node.isConnected)return
 if(!started&&!$('prompt').value)$('prompt').value=prompt
 if(route.kind==='gallery'&&generation!==stopGeneration)retireTeam(true)
 syncChat()
 if(failed)focusTurn(panel)
}
function stageTask(route){
 if(!route)return false
 switch(route.kind){
  case 'lab':window.buildLab?.open(route.goal);return true
  case 'work':$('planWork').click();return true
  case 'files':tab('files');$('pick').focus();return true
  case 'notepad':window.openNotepad({text:route.text});return true
  case 'calculator':tab('pc');$('expr').value=route.expr;$('expr').scrollIntoView({block:'center'});$('expr').focus();return true
  case 'access':window.openAccess({query:route.query,action:route.action});return true
  case 'arrange':window.openAccess({arrange:true});return true
  case 'readers':window.openAccess({compare:true});return true
  default:return false
 }
}
function syncChat(){
 const frozen=!!busy||scanning
 $('actionsMenu').disabled=!!busy
 for(const b of document.querySelectorAll('#chat button:not(.assignmentPick),#chat select,#library,#swap,#newchat,#picker [data-source],#choices button'))b.disabled=frozen
 for(const b of document.querySelectorAll('#pc button,#pc input,#panels button,#panels input,#sizing input'))b.disabled=frozen
 const blocked=frozen||!displayReady()
 $('display').disabled=frozen||readingDisplays||!displays.length||(displays.length===1&&!mustSelect)
 $('refreshDisplays').disabled=frozen||readingDisplays
 for(const b of $('displayMap').children)b.disabled=frozen||readingDisplays
 $('launchNotes').disabled=blocked||!hostTurn
 $('launchProject').disabled=blocked||!projectReady(hostTurn)
 for(const b of document.querySelectorAll('#calc button'))b.disabled=blocked
 $('sizing').hidden=$('mode').value==='single'
 $('cancel').hidden=$('stop').hidden
 $('cancel').disabled=false
 $('send').hidden=!$('cancel').hidden
 const review=checkGoal($('prompt').value)
 const route=review||window.taskIntent.parse($('prompt').value)
 syncRoute(route)
 const needsModel=!selected&&!route&&!!$('prompt').value.trim()
 $('send').disabled=frozen||!$('prompt').value.trim()
 $('send').setAttribute('aria-label',review?'Review your request':needsModel?'Choose a model for this draft':'Send message')
 $('prompt').disabled=!!busy
 const desks=$('mode').value==='desks'
 const api=selected?.provider.endsWith('API'),cloud=selected&&onlineModel(selected)
 const scope=[cloud?'Cloud · '+selected.provider+' receives the current request without chat history. Charges may apply.':api?'Prompts go to your server and may leave this device.':'',desks?'Send writes agent contributions to WSL editors and saves copies on Windows.':''].filter(Boolean).join(' ')
 text('scope',scope||($('mode').value==='auto'?'Ask a question or give a task. Review actions before they run.':'Local chat · Choose which replies to save on this PC.'))
 $('send').title='Send · Enter'+(scope?' · '+scope:'')
 const destinations=desks?(api?'Send to your server · Save in WSL and on Windows':'Send also saves WSL and Windows copies via '+guest().distro):api?'Send to your server · Prompts may leave this device':'Enter to send   ·   Shift + Enter for a new line'
 $('hint').dataset.busy=String(!!busy)
 text('hint',busy||(cloud?'Cloud · '+selected.provider+' · No chat history'+(desks?' · Saves to WSL and Windows':' · Windows asks before sending'):destinations))
 text('planWork',review?'Review choices':route&&route.kind!=='work'?'Plan files':'Plan work')
 if(route&&!busy){
  const tip=intentLabel(route)
  text('scope',tip);text('hint',tip);$('send').title=tip
 }else if(needsModel&&!frozen){
  const tip='Enter to choose a model · Your draft stays here'
  text('hint',tip);$('send').title=tip
 }
 window.roleUI?.hint(route)
 window.syncDock?.()
 window.syncReconcile?.()
 window.syncStudioReview?.()
 if(current==='lab')window.buildLab?.sync()
 window.syncWork?.()
 window.syncConnections?.()
 window.taskQueue?.sync()
}
window.syncChat=syncChat
// Keep stop available while the disabled composer is idle. The same entry
// receives focus and drafts in compact and expanded modes. No draft is copied.
{
 const dock=$('dock'),prompt=$('prompt')
 const controls=addButton(dock,'Controls',()=>{
  sync(true)
  const target=$('sizing').hidden?$('attach'):$('recommend')
  ;(target.disabled?prompt:target).focus({preventScroll:true})
 })
 controls.type='button';controls.id='composerControls'
 controls.setAttribute('aria-controls','sizing tools')
 controls.setAttribute('aria-label','Show model and agent controls')
 controls.title='Show model and agent controls'
 let expanded=false,lastTurn
 function sync(open=false){
  const running=!$('cancel').hidden,turn=$('messages').lastElementChild
  if(!turn||turn!==lastTurn||running)expanded=false
  lastTurn=turn
  if((open||prompt.value)&&!running)expanded=true
  const folded=turn&&!expanded&&$('welcome').hidden&&!prompt.value&&!busy&&!scanning
  dock.dataset.shape=running?'running':folded?'folded':'full'
  controls.hidden=!folded
  controls.setAttribute('aria-expanded',String(!folded&&!running))
 }
 window.syncDock=sync
 prompt.addEventListener('focus',()=>sync(true))
 dock.addEventListener('keydown',e=>{
  if(e.key!=='Escape'||e.isComposing||busy||scanning||prompt.value||!lastTurn||
     document.querySelector('dialog[open]'))return
  if(e.target!==prompt)return
  expanded=false;sync(false)
  if(!controls.hidden){e.preventDefault();controls.focus({preventScroll:true})}
 })
}
$('cancel').onclick=()=>$('stop').click()
let assignments=[]
function member(id,name,task,color,stateText,pick){
 const row=make(pick?'button':'div','','member '+color)
 if(pick){row.type='button';row.classList.add('assignmentPick');row.onclick=pick}
 const card=make('span');card.append(make('b',name),make('small',task));card.title=task
 const state=make('small',stateText);state.id='status'+id
 row.append(make('span','','pointer'),card,state)
 $('members').append(row)
 return row
}
function team(){
 assignments=[]
 const solo=$('mode').value==='single',auto=$('mode').value==='auto'&&$('recommend').checked
 const range=auto?'0–4':'2–4'
 text('sizeValue',$('recommend').checked?range:$('size').value)
 text('howMany',solo?'Solo':$('recommend').checked?'Recommended':$('size').value+($('size').value==='1'?' agent':' agents'))
 const description=$('recommend').checked?'Automatic · '+range+' agents. Adjust the scale for a fixed count.':'Fixed count. Check Recommended to let the model choose.'
 $('size').setAttribute('aria-valuetext',$('recommend').checked?'Recommended, '+range+' agents':$('size').value)
 $('size').title=$('recommend').title=description+' Coordinator is additional.'
 text('explain',solo?'Chat directly with the model you choose.':auto?'Your model can answer directly or assemble a team for the task.':'Your model assigns each agent a role and divides the work.')
 $('prompt').placeholder=solo?'Message your model…':'Ask your swarm anything…'
 $('members').replaceChildren()
 if(solo)member('Assistant','Assistant','Direct reply','sky','Idle')
 else member('Coordinator','Coordinator','Plans and combines work','coordinator','Idle')
 syncChat()
}
function sizing(){
 $('size').classList.toggle('manual',!$('recommend').checked)
 team()
}
$('size').oninput=()=>{$('recommend').checked=false;sizing()}
$('size').onclick=()=>{if($('recommend').checked){$('recommend').checked=false;sizing()}}
$('recommend').onchange=sizing
$('mode').onchange=sizing
$('prompt').oninput=syncChat
window.draftTask=(prefix,fixed=false)=>{
 if(busy||scanning)return
 const input=$('prompt')
 tab('chat')
 if(fixed&&input.value.trim()&&input.value.trim()!==prefix.trim()){
  notice('Your draft is still here. Send or clear it before choosing another task.');input.focus();return
 }
 const next=fixed||!input.value.startsWith(prefix)?prefix+(fixed?'':input.value):input.value
 if(next.length>input.maxLength){notice('Your draft is too long to add this starter.');input.focus();return}
 input.value=next;input.focus();syncChat()
}
for(const b of document.querySelectorAll('[data-prompt]'))b.onclick=()=>window.draftTask(b.dataset.prompt,b.hasAttribute('data-fixed'))
$('homeConnections').onclick=()=>window.openMcpConnections($('prompt').value)
// An empty local queue never submits the composer draft or contacts a model.
window.startManualQueue=()=>{
 if(busy||scanning||!window.prepareQueue)return
 const count=$('mode').value==='single'?1:$('recommend').checked?0:Number($('size').value)
 tab('chat')
 const node=line('','turn'),work=line('','contributions'),status=line('','status')
 node.append(status,work)
 $('welcome').hidden=$('starters').hidden=true
 $('messages').append(node)
 turns++
 window.prepareQueue({goal:'',model:null,count},{node,work,status})
 syncChat()
 node.querySelector('.taskQueue summary')?.focus({preventScroll:true})
 node.scrollIntoView({block:'start'})
}
function scrollEnd(){$('stream').scrollTop=$('stream').scrollHeight}
function evidence(name,anchor){
 const d=make('details')
 const status=receiptFields(anchor)?anchor.count+' signed record'+(anchor.count===1?'':'s'):'Receipt details'
 d.append(make('summary',name+' · '+status),make('p',receiptLabel(anchor)),make('pre',JSON.stringify(anchor,null,2)))
 $('chatProof').prepend(d)
 return d
}
function openReceipt(d){
 tab('log');d.open=true
 d.querySelector('summary').focus()
 d.scrollIntoView({block:'start'})
}
function resetChat(){
 const workDrafts=window.hasWorkDrafts?.()
 const labDraft=window.buildLab?.dirty()
 const queued=window.taskQueue?.hasPlans()
 if((turns||$('prompt').value||workDrafts||queued||labDraft)&&!confirm('Start a new chat and clear this conversation'+
  (labDraft?', Build & test draft, edits and browser results':'')+
  (queued?', task queue and unsaved task edits':'')+
  (workDrafts?', Work plan, unsaved draft revisions, feedback, file selections, tool suggestions and task arguments':'')+
  '? Saved files and signed records stay on this PC.'))return
 action('New chat',async()=>{
 await invoke('new_thread');turns=0;clearHost();window.taskQueue?.reset();window.resetWorkSession?.();window.trainingUI?.reset();window.arrangeUI?.reset();window.setWorkFigures?.('');$('messages').replaceChildren()
 window.resetReconcile?.()
 window.buildLab?.reset()
 $('welcome').hidden=$('starters').hidden=false
 $('prompt').value='';$('mode').value='auto';team();tab('chat')
 }).then(()=>$('prompt').focus())
}
$('newchat').onclick=resetChat
document.addEventListener('keydown',e=>{
 if(e.ctrlKey&&e.key.toLowerCase()==='n'&&!$('picker').open){e.preventDefault();$('newchat').click()}
})
$('prompt').onkeydown=e=>{
 if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();$('send').click()}
}
function retireTeam(stopped){
 for(const state of $('members').querySelectorAll('.member>small')){
  if(['Working','Loading','Waiting','Queued','Review','Idle','Searching','Selecting','Fetching','Retrying'].includes(state.textContent)){
   state.textContent=state.textContent==='Queued'?'Not started':stopped?'Stopped':'Interrupted'
   const item=activeTurn?.participants?.get(state.id.slice(6))
   if(item)item.state.textContent=state.textContent
  }
 }
}
// Keep a single slot identity across the assigned task, sidebar and draft.
// Multiple agents can share a role and finish out of order.
function assignmentRow(panel,plan,i,a){
 const key='agent'+(i+1),name=(i+1)+' · '+a.role,color=['mint','lilac','sky','peach'][i]
 const task=a.task.startsWith('Independent check')?'App-assisted check · '+a.task:a.task
 const button=make('button','','assignmentPick '+color),state=make('small','Queued')
 const title=make('span');title.append(make('b',name),make('span',task))
 button.type='button'
 button.append(make('span','','pointer'),title,state)
 const pick=()=>{
  if(!button.isConnected)return
  const chosen=panel.follow===key?'':key
  panel.follow=chosen
  for(const [id,item] of panel.participants){
   for(const b of [item.button,item.side])b.setAttribute('aria-pressed',String(id===chosen))
  }
  const detail=panel.work.querySelector('details[data-agent="'+key+'"]')
  if(detail)detail.open=!!chosen
  else if(chosen)plan.open=true
  if(chosen)(detail||button).scrollIntoView({block:'nearest'})
 }
 button.onclick=pick
 const side=member(key,name,task,color,'Queued',pick)
 if(panel.routes&&panel.routeNames?.Worker){
  for(const cell of [title,side.children[1]]){
   const note=make('span','Worker · '+panel.routeNames.Worker,'workerModel')
   note.title='Selected worker model for this assignment'
   cell.append(note)
  }
 }
 for(const b of [button,side]){
  b.setAttribute('aria-pressed','false')
  b.title='Follow this assignment and open its draft when available'
 }
 panel.participants.set(key,{name,button,side,state})
 plan.append(button)
}
function updateAssignment(panel,key,value){
 const item=panel.participants?.get(key)
 if(!item)return
 item.state.textContent=value
 item.side.lastElementChild.textContent=value
 if(value==='Done'||value==='Limited'){
  const detail=panel.work.querySelector('details[data-agent="'+key+'"]')
  if(!detail)return
  if(panel.follow===key)detail.open=true
  for(const b of [item.button,item.side])b.title='Show or hide this draft'
  detail.ontoggle=()=>{
   if(!detail.open&&panel.follow===key){
    panel.follow=''
    for(const b of [item.button,item.side])b.setAttribute('aria-pressed','false')
   }
  }
 }
}
// The clock measures this request's wait in the desktop app, including
// setup and approvals. It makes no claim about inference or completion.
function trackTurn(panel,choice){
 const started=performance.now(),id=panel.requestId,split=panel.routes
 const route=name=>split?catalog.get(split[name])||null:choice
 const names={}
 for(const [key,value] of Object.entries({Planner:route('planner'),Worker:route('worker'),Reviewer:route('reviewer'),Solo:choice,Team:choice})){
  if(value)names[key]=modelTitle(value)
 }
 panel.routeNames=names
 const row=line('','turnLive'),label=make('span'),clock=make('time')
 label.setAttribute('role','status');label.setAttribute('aria-atomic','true')
 clock.setAttribute('aria-live','off');clock.title='Elapsed in this request, including setup and approvals.'
 row.append(label,clock)
 panel.status.after(row)
 function tick(){
  if(id!==panel.requestId||!row.isConnected||panel.generation!==stopGeneration){end();return}
  if(document.hidden)return
  const seconds=Math.floor((performance.now()-started)/1000)
  clock.textContent=Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0')+' elapsed'
  clock.dateTime='PT'+seconds+'S'
 }
 const timer=setInterval(tick,1000)
 function end(){clearInterval(timer);row.remove()}
 const initial=panel.solo?'Solo':split?'Planner':'Team'
 function stage(phase){
  if(!row.isConnected)return
  const items=Array.from(panel.participants?.values()||[])
  const count=state=>items.filter(i=>i.state.textContent===state).length
  const summary=phase==='Worker'&&items.length?
   [count('Working')+' working',count('Queued')+' queued',count('Done')+count('Limited')+' returned'].join(' · '):''
  label.textContent=[phase,names[phase],summary].filter(Boolean).join(' · ')
 }
 tick();stage(initial)
 return {stage,end}
}
// Only report observed setup. A server route has no measured local slots,
// CPU budget or model load, and does not establish the provider was contacted.
function runtimeReady(panel,body,r){
 const remote=body==='Server'||body==='Online'
 if(!remote&&!/^(?:CPU|Vulkan(?:0|[1-9]\d?))$/.test(body))return
 const route=body==='Server'?'Server route':body==='Online'?'Online route':body
 const stages=panel.routes?['Planner','Worker','Reviewer']:[panel.solo?'Solo':'Team']
 const phase=r===undefined&&!panel.routes?stages[0]:r?.phase
 const index=stages.indexOf(phase)
 if(index<0||index<=(panel.lastRuntime??-1))return
 if(r!==undefined&&(!r||r.backend!==body||!Number.isSafeInteger(r.elapsed_ms)||r.elapsed_ms<0||
    !Number.isSafeInteger(r.ready_utc_ms)||r.ready_utc_ms<=0||typeof r.reused!=='boolean'||
    (remote?r.slots!==null||r.cpu_percent!==null||r.reused:
     ![1,2].includes(r.slots)||!Number.isInteger(r.cpu_percent)||r.cpu_percent<10||r.cpu_percent>90||r.cpu_percent%5)))return
 if(!panel.runtimeInfo){
  const d=make('details','','runtimeInfo')
  d.append(make('summary'),make('p','Observed setup time includes prompts. Slots indicate capacity. Server and online routes report no provider hardware or inference time.'))
  panel.work.prepend(d)
  panel.runtimeInfo=d
 }
 panel.lastRuntime=index
 panel.live?.stage(phase)
 panel.runtime=body
 const duration=r?(r.elapsed_ms<1000?r.elapsed_ms+' ms':(r.elapsed_ms/1000).toFixed(1)+' s')+' setup':''
 const slots=r&&!remote?r.slots+(r.slots===1?' slot':' slots'):''
 const row=[phase,route,slots,duration].filter(Boolean).join(' · ')
 const facts=remote?'Route setup only':r?r.cpu_percent+'% CPU cap'+(r.reused?' · Runner reused':''):''
 panel.runtimeInfo.firstChild.textContent=row
 const item=line('','runtimeStage')
 item.append(make('b',phase+' · '+route),make('span',[slots,duration,facts].filter(Boolean).join(' · ')))
 panel.runtimeInfo.lastChild.before(item)
}
$('stop').addEventListener('click',()=>{
 if(busy!=='Thinking'||!activeTurn)return
 activeTurn.live?.end()
 retireTeam(true)
 text('hint','Stop requested')
 activeTurn.status.textContent='Stopping…'
})
const agentEvents=window.__TAURI__.event.listen('agent-progress',({payload})=>{
 if(!activeTurn||busy!=='Thinking'||activeTurn.generation!==stopGeneration||
    !activeTurn.requestId||payload?.request_id!==activeTurn.requestId||!activeTurn.node.isConnected)return
 const {role,stage:state,text:body}=payload
 if(typeof role!=='string'||typeof body!=='string'||typeof state!=='string')return
 if(state==='output_limit'){
  activeTurn.limits?.add(role)
  return
 }
 if(state==='quality'){
  if(role==='Reviewer'&&activeTurn.routes&&!activeTurn.caution&&body.trim()&&
     /^[\x20-\x7e]{1,240}$/.test(body)&&!/[<>]/.test(body))activeTurn.caution=body.trim()
  return
 }
 if(state==='connecting'&&['Worker','Reviewer'].includes(role)&&activeTurn.routes){
  activeTurn.live?.stage(role)
  if(activeTurn.runtimeInfo)activeTurn.runtimeInfo.firstChild.textContent=role+' · Preparing route…'
  const next=role==='Worker'?'workers':'reviewer'
  activeTurn.status.textContent='Connecting '+next+' to '+modelTitle({label:body})+'…'
  text('hint',activeTurn.status.textContent)
  if(role==='Reviewer'&&$('statusReviewer'))text('statusReviewer','Loading')
  return
 }
 if(role==='Runtime'&&state==='ready'){
  runtimeReady(activeTurn,body,payload.runtime)
  return
 }
 if(state==='routing'){
  activeTurn.status.textContent='Checking which tools fit your request…'
  text('hint','Choosing between a reply and a task proposal')
  return
 }
 if(state==='proposal'){if($('statusCoordinator'))text('statusCoordinator','Review');return}
 if(state==='assigned'){
 if(activeTurn.planned||role!=='Coordinator')return
 let jobs
 try{jobs=JSON.parse(body)}catch{return}
 if(!Array.isArray(jobs)||jobs.length>4||jobs.some(a=>typeof a?.role!=='string'||typeof a?.task!=='string'))return
 assignments=jobs
 activeTurn.participants=new Map()
 activeTurn.follow=''
 const n=assignments.length
 if($('recommend').checked)text('sizeValue',n||'Solo')
 text('howMany',n?n+(n===1?' agent':' agents'):'Direct answer')
 text('hint',n?'Starting '+n+(n===1?' agent':' agents')+'…':'Writing a reply…')
 if($('statusCoordinator'))text('statusCoordinator',activeTurn.routes?'Done':'Waiting')
 const planDetails=make('details','','assignments')
 planDetails.append(make('summary',n?'Team plan · '+n+(n===1?' assignment':' assignments'):'Plan · Direct answer'))
 for(const [i,a] of assignments.entries())assignmentRow(activeTurn,planDetails,i,a)
 if(activeTurn.routes){
  const m=catalog.get(activeTurn.routes.reviewer)
  if(m)member('Reviewer','Final review',modelTitle(m),'sky','Queued')
 }
 if(assignments.length){planDetails.open=true;activeTurn.work.append(planDetails)}
 if(assignments.length)activeTurn.live?.stage('Worker')
 activeTurn.planned=true
 return
 }
 const item=activeTurn.participants?.get(role)
 if(role.startsWith('agent')&&(!item||['Done','Limited'].includes(item.state.textContent)))return
 const status=$('status'+role)
 if(status&&['working','done'].includes(state))status.textContent=state==='working'?'Working':
  activeTurn.limits?.has(role)?'Limited':'Done'
 if(item&&body&&state==='done'){
 const detail=make('details');detail.dataset.agent=role
 detail.append(make('summary',item.name),line(body,'body'))
 activeTurn.work.append(detail)
 }
 if(item&&status)updateAssignment(activeTurn,role,status.textContent)
 if(item)activeTurn.live?.stage('Worker')
 else if(role==='Reviewer'&&activeTurn.routes)activeTurn.live?.stage('Reviewer')
 else if(role==='Coordinator'&&activeTurn.planned&&!activeTurn.routes)activeTurn.live?.stage('Team')
 activeTurn.status.textContent=role==='Model'?'Connecting to '+body+'…':role==='Coordinator'&&!activeTurn.planned?'Choosing a team…':role.startsWith('agent')?'Working on assignments…':assignments.length?'Combining contributions…':'Writing a reply…'
 const complete=assignments.filter((_,i)=>['Done','Limited'].includes($('statusagent'+(i+1))?.textContent)).length
 text('hint',role==='Model'?'Connecting to model…':role.startsWith('agent')?complete+' of '+assignments.length+' assignments complete':activeTurn.status.textContent)
})
async function desktops(turn,generation=stopGeneration){
 if(generation!==stopGeneration||busy)return
 tab('seats')
 await action('Running editors',async()=>{
 await listen
 if(generation!==stopGeneration)return
 resetSeats()
 turn.agents.forEach((a,i)=>{roles['agent'+(i+1)]=a.role})
 text('seatIntro','Each agent writes its own response in a separate WSL editor. Windows verifies the saved notes.')
 let reports
 try{reports=await invoke('write_desks',{guest:guest(),id:turn.id})}
 catch(error){if(generation===stopGeneration)throw error}
 if(generation!==stopGeneration){
  text('seatIntro','Stop requested. Some files may have been written. Check Saved files before trying again.')
  return
 }
 summaries=reports
 finishSeats()
 for(const r of summaries)evidence(roles[r.role]+' editor',r.anchor)
 })
}
function originalDraft(parent,draft,value){
 if(typeof draft!=='string'||!draft.trim()||draft===value)return
 const detail=make('details','','originalDraft')
 detail.append(make('summary','Original model draft'),make('pre',draft))
 parent.append(detail)
}
function focusTurn({node,status}){
 if(current!=='chat'||!node.isConnected||document.querySelector('dialog[open]'))return
 const active=document.activeElement
 if(active!==document.body&&active!==$('prompt')&&active!==$('cancel'))return
 status.tabIndex=-1
 status.focus({preventScroll:true})
 const room=$('stream').getBoundingClientRect(),top=status.getBoundingClientRect().top
 const bottom=node.getBoundingClientRect().bottom
 if(bottom-top<=room.height&&bottom>room.bottom)$('stream').scrollTop+=bottom-room.bottom
 else if(top<room.top||bottom>room.bottom)$('stream').scrollTop+=top-room.top-6
}
function offerRecovery(panel,prompt,stopped,error){
 const {node,work,status}=panel
 if(!node.isConnected)return
 const field=$('prompt')
 if(!field.value)field.value=prompt
 const reason=String(error||'')
 const cancelled=stopped||/^(?:canceled|cancelled|stopped|declined)\b/i.test(reason)
 const interrupted=work.querySelectorAll('[data-agent]').length
 const title=cancelled?'Stopped · No final result':'Could not finish this request'
 status.classList.remove('complete')
 status.classList.add('turnIssue')
 status.textContent=title
 const help=line('','turnRecovery')
 let hint='Check the request and your connection before trying again.'
 if(cancelled)hint='Edit the request to try again. A service already contacted may still finish.'
 else if(/credential|secret|password/i.test(reason))hint='Remove credentials and private information before trying again.'
 else if(/deadline|timeout|timed out|did not respond/i.test(reason))hint='The model took too long. Try a shorter request or choose another model.'
 else if(/assignment|team|roster/i.test(reason))hint='Try a more specific request, change the number of agents or choose Solo.'
 else if(/model|gguf|gpu|memory/i.test(reason))hint='Check the selected model and its runtime in Models, then try again.'
 if(interrupted)hint='Partial agent drafts are unconfirmed. '+hint
 help.append(make('p',hint))
 const edit=addButton(help,'Edit request',()=>{
  if(busy||scanning||!node.isConnected)return
  if(field.value&&field.value!==prompt&&!confirm('Replace your current draft with this request?'))return
  field.value=prompt;syncChat();field.focus()
 })
 edit.type='button'
 node.querySelector(':scope > .turnRecovery')?.remove()
 status.after(help)
}
function showTurn(turn,panel){
 chatTurns.set(panel.node,turn)
 panel.node.querySelector(':scope > .turnRecovery')?.remove()
 panel.status.classList.remove('turnIssue')
 if(typeof turn.assignment_note==='string'&&turn.assignment_note.trim()){
  const summary=panel.work.querySelector('.assignments summary')
  const note=line(turn.assignment_note.trim(),'assignment')
  if(summary)summary.after(note)
  else panel.work.prepend(note)
 }
 const reorder=!panel.work.contains(document.activeElement)
 for(const [i,agent] of turn.agents.entries()){
  const key='agent'+(i+1)
  let section=panel.work.querySelector('details[data-agent="'+key+'"]')
  if(!section){
   section=make('details');section.dataset.agent=key
   section.append(make('summary'),line(agent.output,'body'))
  }
  if(reorder||!section.parentNode)panel.work.append(section)
  const limited=panel.limits?.has(key)
  section.querySelector('summary').textContent=(i+1)+' · '+agent.role+(limited?' · Draft reached its model limit':'')
  const output=section.querySelector('.body')
  if(output){
   output.textContent=agent.output
   window.renderReply?.(output,agent.output,'agent')
  }
  originalDraft(section,agent.draft,agent.output)
  updateAssignment(panel,key,limited?'Limited':'Done')
 }
 panel.work.classList.add('completedTeam')
 const submittedPlan=panel.work.querySelector('.assignments')
 if(submittedPlan&&!submittedPlan.contains(document.activeElement))submittedPlan.open=false
 panel.status.textContent=(panel.routes?'Reviewer':turn.agents.length?'Coordinator':'Assistant')+'   ·   '+modelTitle({label:turn.model})
 panel.status.classList.add('complete')
 if(turn.analysis){
 const stats=make('details','','calculated');stats.open=true
 stats.append(make('summary','Calculated in WSL · '+turn.analysis.anchor.final_hash.slice(0,10)),make('pre',turn.analysis.summary))
 panel.node.append(stats)
 }
 const controls=line('','actions left replyActions')
 controls.setAttribute('role','group');controls.setAttribute('aria-label','Reply actions')
 const save=addButton(controls,'Save to Windows',()=>action('Saving notes',async()=>{
 const anchor=await invoke('save_turn',{id:turn.id})
 evidence('Windows notes',anchor)
 save.textContent='Saved · Open folder ↗';save.onclick=()=>reveal('notes-'+anchor.run)

 save.dataset.export='true'
 }))
 prepareHost(turn)
 addButton(controls,'Use in Office',()=>{prepareHost(turn);window.openOffice('chat')})
 addButton(controls,'SwarmOS panels',()=>{prepareHost(turn);tab('panels')})
 if(turn.agents.length)addButton(controls,'Write in WSL',()=>desktops(turn))
 const receipt=evidence('Chat · '+turn.model,turn.anchor)
 addButton(controls,turn.anchor.count+' signed records',()=>openReceipt(receipt))
 if(turn.analysis && turn.prompt.split('CSV with header')[0].trim().length>24 && turn.answer.toLowerCase().startsWith(turn.prompt.split('CSV with header')[0].trim().toLowerCase()))panel.node.append(line('The model repeated the question. Check the figures above.','status'))
 const answerBody=line(turn.answer,'body')
 panel.node.append(answerBody)
 window.renderReply?.(answerBody,turn.answer,'answer')
 if(['Reviewer','Coordinator','Assistant'].some(role=>panel.limits?.has(role))){
  panel.node.append(line('The model reached its output limit. This reply may be incomplete.','answerCheck'))
 }
 if(panel.routes&&panel.caution)panel.node.append(line(panel.caution,'answerCheck'))
 window.roleUI?.credits(panel,turn)
 if(typeof turn.check==='string'&&turn.check.trim())panel.node.append(line(turn.check.trim(),'answerCheck'))
 originalDraft(panel.node,turn.draft,turn.answer)
 if(turn.agents.length)panel.node.append(line('Save to Windows keeps the answer and agent contributions. Office opens a separate review.','exportScope'))
 panel.node.append(controls)
 if(!panel.follow||!panel.node.contains(document.activeElement)&&!$('members').contains(document.activeElement))scrollEnd()
}
function confirmSelected(m){
 if(!m)return false
 if(onlineModel(m)||m.provider==='Bundled'||window.endpointUI?.has(m.id))return true
 return confirm('Send to '+m.label+' ('+info(m)+')? '+(m.provider.endsWith('API')?'The server can forward your messages.':'Only load files you trust. Large models may use substantial RAM.'))
}
async function modelTurn(panel,prompt,mode,discussOnly=false){
 const choice=selected
 if(!choice||busy)throw Error('Choose a model to continue.')
 const routes=window.roleUI?.chatRoutes(mode)
 const requestId=[...crypto.getRandomValues(new Uint8Array(16))].map(n=>n.toString(16).padStart(2,'0')).join('')
 const generation=stopGeneration
 const live=()=>generation===stopGeneration&&panel.node.isConnected
 let result,failed=false
 await action('Thinking',async()=>{
  clearHost()
  if(panel.status.classList.contains('turnIssue')){
   panel.status.classList.remove('turnIssue')
   panel.node.querySelector(':scope > .turnRecovery')?.remove()
   panel.work.replaceChildren();panel.planned=false
   panel.status.textContent='Connecting…'
  }
  panel.generation=generation;panel.requestId=requestId;panel.participants=null;panel.follow=''
  panel.runtimeInfo?.remove();panel.runtimeInfo=null;panel.lastRuntime=-1;panel.solo=mode==='single'
  panel.routes=routes;panel.limits=new Set();panel.caution=''
  if(routes){
   assignments=[]
   $('members').replaceChildren()
   member('Coordinator','Coordinator','Plan · '+modelTitle(choice),'coordinator','Loading')
  }
  activeTurn=panel
  panel.live=trackTurn(panel,choice)
  try{
   await agentEvents
   if(!live())throw Error('Stopped')
   result=await invoke('converse',{model:choice.id,prompt,mode,requestId,...(routes?{routes}:{}),count:mode==='single'||$('recommend').checked?0:Number($('size').value),...(discussOnly?{discussOnly:true}:{})})
   if(!live())throw Error('Stopped')
   if(result?.proposal){
    if(mode!=='auto'||discussOnly||result.proposal.goal!==prompt||result.proposal.model!==choice.label)throw Error('Proposal does not match this request.')
    presentTask(result.proposal,panel,choice)
   }else showTurn(result,panel)
  }catch(err){
   failed=true
   retireTeam(generation!==stopGeneration)
   offerRecovery(panel,prompt,generation!==stopGeneration,err)
  }finally{
   panel.live?.end();panel.live=null
   if(panel.runtimeInfo){
    const count=panel.runtimeInfo.querySelectorAll('.runtimeStage').length
    panel.runtimeInfo.firstChild.textContent=count>1?'Runtime · '+count+' stages':panel.runtimeInfo.querySelector('b').textContent+' · Setup'
   }
   activeTurn=null
  }
 })
 if(failed){focusTurn(panel);return false}
 if(!live())return false
 if(result&&!result.proposal&&mode==='desks')await desktops(result,generation)
 else focusTurn(panel)
 return !!result
}
function presentTask(proposal,panel,model){
 const {goal}=proposal
 const currentModel=()=>{
  if(selected?.id!==model.id){
   notice('The model changed. Select '+modelTitle(model)+' or send a new request.')
   throw Error('Model changed')
  }
 }
 const handlers={
  async chat(){
   currentModel()
   if(!confirmSelected(model))throw Error('Declined')
   team()
   if(!await modelTurn(panel,goal,'single',true))throw Error('No reply')
  },
  async review({tool,subject,count}){
   if(busy||scanning||tool!==proposal.tool||!panel.node.isConnected)throw Error('Request is no longer active.')
   switch(tool){
    case 'photos':{
     const route={kind:'gallery',query:subject,count}
     const num=window.taskIntent.workers(route,$('mode').value,$('recommend').checked,$('size').value)
     await directTask(route,goal,panel,num);break
    }
    case 'research':await directTask({kind:'sources',query:subject},goal,panel);break
    case 'local':window.prepareLocalSearch({mode:'names',query:subject},panel);break
    case 'launch':await directTask({kind:'launch',query:subject},goal,panel);break
    case 'control':window.openAccess({query:subject,action:goal});break
    case 'notepad':window.openNotepad({text:subject});break
    case 'office':window.openOffice('manual');break
    case 'calculator':stageTask({kind:'calculator',expr:subject});break
    case 'files':{
     currentModel()
     if($('prompt').value.trim()&&$('prompt').value!==goal&&!confirm('Replace the draft with this task to review a work plan?'))throw Error('Kept draft')
     $('prompt').value=goal;syncChat();stageTask({kind:'work'});break
    }
    case 'audit':stageTask({kind:'files'});break
    case 'approval':toolCard(panel,{kind:'connect'},goal);break
    default:throw Error('Unknown tool proposal.')
   }
  }
 }
 window.presentProposal(proposal,panel,handlers)
}
function requestChoice(prompt,guard){
 const input=$('prompt'),turn=line('','turn')
 const card=line('','promptReview'),heading=make('h3',guard.kind==='restricted'?'Review the picture request':guard.title)
 const detail=make('p',guard.detail),choices=line('','promptOptions'),foot=line('','promptChoiceFoot')
 heading.id='reviewTitle'+turns;detail.id='reviewDetail'+turns
 card.tabIndex=-1;card.setAttribute('role','group')
 card.setAttribute('aria-labelledby',heading.id)
 card.setAttribute('aria-describedby',detail.id)
 function edit(value){
  if(!turn.isConnected||busy||scanning||current!=='chat')return
  if(input.value.trim()&&input.value!==value&&!confirm('Replace your current draft with this request?'))return
  input.value=value
  syncChat();input.focus();input.setSelectionRange(value.length,value.length)
 }
 const options=guard.kind==='restricted'?[{label:'Review pictures only',text:guard.text}]:guard.choices
 for(const option of options||[]){
  if(typeof option?.text!=='string'||!option.text.trim()||option.text.length>input.maxLength||option.text===prompt)continue
  const b=addButton(choices,'',()=>edit(option.text))
  b.type='button'
  b.append(make('b',option.label),make('span',option.text))
 }
 foot.append(make('small',choices.childElementCount?'Choose a draft to edit. Nothing has been sent.':'Edit the request to continue. Nothing has been sent.'))
 addButton(foot,'Edit original',()=>edit(prompt)).type='button'
 card.append(heading,detail,choices,foot)
 turn.append(line(prompt,'question'),card)
 $('welcome').hidden=$('starters').hidden=true
 $('messages').append(turn);turns++;input.value=''
 team();scrollEnd()
 card.focus({preventScroll:true});card.scrollIntoView({block:'nearest'})
}
// Plan work normally bypasses chat dispatch. An unresolved request must
// never take that shortcut into a model call.
$('planWork').addEventListener('click',e=>{
 const prompt=$('prompt').value.trim(),guard=checkGoal(prompt)
 if(!guard)return
 e.preventDefault();e.stopImmediatePropagation()
 if(!busy&&!scanning&&current==='chat')requestChoice(prompt,guard)
},true)
$('composer').onsubmit=async e=>{
 e.preventDefault()
 const prompt=$('prompt').value.trim(),mode=$('mode').value
 if(!prompt||busy||scanning)return
 const guard=checkGoal(prompt)
 if(guard){requestChoice(prompt,guard);return}
 const route=window.taskIntent.parse(prompt)
 if(stageTask(route))return
 if(!route&&!selected){$('chooseModel').click();return}
 const workerCount=route?.kind==='gallery'?window.taskIntent.workers(route,mode,$('recommend').checked,$('size').value):
  route?.kind==='parallel'?mode==='single'?1:$('recommend').checked?0:Number($('size').value):0
 if(!route&&!confirmSelected(selected))return
 team()
 const node=line('','turn'),work=line('','contributions'),status=line('Connecting…','status')
 const panel={node,work,status}
 node.append(line(prompt,'question'),work,status)
 $('welcome').hidden=$('starters').hidden=true
 $('messages').append(node);$('prompt').value='';scrollEnd()
 if(route?.kind==='queue'){
  turns++
  const count=mode==='single'?1:$('recommend').checked?0:Number($('size').value)
  const model=selected&&confirmSelected(selected)?selected:null
  if(window.prepareQueue)await window.prepareQueue({goal:prompt,model,count},panel)
  else {status.textContent='The task planner is unavailable. No action started.';$('prompt').value=prompt}
  syncChat();return
 }
 if(route){
  turns++
  await directTask(route,prompt,panel,workerCount)
  return
 }
 if(await modelTurn(panel,prompt,mode))turns++
}

let figures=''
$('attach').onclick=()=>{
 if(busy)return
 text('useCsv',current==='work'?'Use figures in Work':current==='pc'?'Use figures in Excel':'Insert figures')
 text('figures','Reader · '+guest().distro+' / '+guest().user+'\nTotals require plain decimal numbers in all nonblank rows.')
 $('readCsv').hidden=false;$('useCsv').hidden=true
 $('csvPreview').showModal()
}
$('readCsv').onclick=()=>$('csvFile').click()
$('skipCsv').onclick=()=>$('csvPreview').close()
$('csvFile').onchange=()=>{
 const file=$('csvFile').files[0]
 $('csvFile').value=''
 if(!file||busy)return
 $('csvPreview').close()
 action('Reading CSV',async()=>{
 if(!file.name.toLowerCase().endsWith('.csv')||file.size>262144)throw Error('Choose a CSV up to 256 KiB.')
 const data=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer())
 const result=await invoke('profile_csv',{guest:guest(),data})
 window.setWorkFigures?.('')
 evidence('WSL · CSV analysis',result.anchor)
 figures=result.summary
 text('figures',figures)
 $('readCsv').hidden=true;$('useCsv').hidden=false
 $('csvPreview').showModal()
 })
}
$('useCsv').onclick=()=>{
 window.setWorkFigures?.(figures)
 if(current==='pc'){$('csvPreview').close();$('officeCsv').focus();return}
 if(current==='work'){$('csvPreview').close();$('workCsv').focus();return}
 const input=$('prompt')
 const next=(input.value.trim()||'Summarize these results and flag missing values.')+'\n\n'+figures
 $('csvPreview').close()
 if(next.length>2400){notice('Shorten your message to fit the figures.');return}
 input.value=next;input.focus();syncChat()
}

function projectReady(turn){
 return !!turn?.analysis&&turn.agents.length>=2
}
function previewProject(turn){
 const ready=projectReady(turn),preview=$('projectPreview')
 if(ready)$('notesWorkspace').before($('csvProject'))
 else $('notesWorkspace').after($('csvProject'))
 preview.replaceChildren()
 preview.hidden=!ready
 $('projectSetup').hidden=ready
 $('projectStart').hidden=ready
 if(!ready){
 text('projectReason',turn?.analysis?'This reply needs at least two agents.':turn?'Choose a reply with figures calculated in WSL.':'')
 return
 }
 const source=make('details','','projectSource')
 source.open=true
 source.append(make('summary','Source · WSL analysis '+turn.analysis.anchor.final_hash.slice(0,10)),make('pre',turn.analysis.summary))
 preview.append(source)
 for(const [index,a] of turn.agents.entries()){
 const target=['Table.tsv','Checks.txt'][index]||'Agent-'+(index+1)+'.txt'
 const item=line('','projectItem '+['mint','lilac','sky','peach'][index])
 const content=line('','projectTask')
 content.append(make('b',a.role+' → '+target))
 if(index===0)content.append(line('Build, sort and save the statistics grid.'))
 else if(index===1)content.append(line('Review blank counts for every column and save the checklist.'))
 else{
 const note=make('details')
 note.append(make('summary','Preview note'),line(a.output,'body'))
 content.append(note)
 }
 item.append(line('','pointer'),content)
 preview.append(item)
 }
}
let hostOutputs=[]
function resetActivity(){
 hostOutputs=[]
 $('hostLog').replaceChildren();$('runOutputs').replaceChildren()
 $('hostDetails').hidden=true;$('hostDetails').open=false
 for(const id of ['pcOpen','pcReceipt','editReceipt']){$(id).hidden=true;$(id).onclick=null}
 text('pcResult','No active session')
}
function clearHost(){
 hostTurn=null;previewProject(null);resetActivity()
 $('selectedReply').hidden=true;$('selectedReply').open=false
 text('replyHeading','');text('replyAnswer','');$('noteScope').hidden=true
 text('nativePreview','Send a message in Chat or select SwarmOS panels under an earlier reply.')
 text('launchNotes','Approve once & write')
}
function beginOutputs(turn,project){
 if(!turn)return
 const agents=turn.agents.length?turn.agents:[{role:'Assistant'}]
 hostOutputs=agents.map(({role},i)=>{
  const name=project&&i<2?['Table.tsv','Checks.txt'][i]:'Agent-'+(i+1)+'.txt'
  const row=line('','savedFile '+['mint','lilac','sky','peach'][i])
  row.title=role
  const who=line(''),state=make('small','Waiting')
  who.append(make('b',name),make('small',role))
  row.append(line('','pointer'),who,state)
  $('runOutputs').append(row)
  return {role,row,state,verified:false}
 })
}
function fileStatus(file,label,verified=false){
 if(file.verified)return
 file.state.textContent=label
 file.verified=verified
 file.row.dataset.verified=String(verified)
}
function hostStep(payload){
 if(busy!=='Controlling Windows')return
 if(window.studioHostStep?.(payload))return
 let file,action,entry
 if(typeof payload==='string'){
  const parts=/^(.+?) · (\w+)\s+\(-?\d+, -?\d+\)$/.exec(payload)
  if(!parts)return
  const matches=hostOutputs.filter(o=>o.role===parts[1])
  if(matches.length===1)file=matches[0]
  action=parts[2];entry=payload
 }else{
  const {slot,role,action:op,x,y,elapsed_ms:elapsed}=payload||{}
  if(![slot,x,y,elapsed].every(Number.isSafeInteger)||slot<0||slot>3||elapsed<0||
     typeof role!=='string'||!role||typeof op!=='string'||!/^\w+$/.test(op))return
  file=hostOutputs[slot]
  if(file?file.role!==role:hostOutputs.length||slot!==0||role!=='Calculator')return
  action=op
  entry=elapsed+' ms · '+(file?'#'+(slot+1)+' ':'')+role+' · '+op+' ('+x+', '+y+')'
 }
 $('hostDetails').hidden=false
 $('hostLog').prepend(line(entry,'entry'))
 // The host emits save only after comparing the bytes on disk to the expected digest.
 const labels={open:'Open',insert:'Text inserted',row:'Adding rows',sort:'Sorted',check:'Checking',save:'Verified'}
 if(file&&Object.hasOwn(labels,action))fileStatus(file,labels[action],action==='save')
}
function prepareHost(turn){
 if(hostTurn?.id!==turn.id)resetActivity()
 hostTurn=turn
 previewProject(turn)
 const parts=turn.agents.length?turn.agents:[{role:'Assistant',output:turn.answer}]
 $('selectedReply').hidden=false;$('selectedReply').open=false
 text('replyHeading','Selected reply · '+(turn.prompt||'').split('\n')[0].slice(0,104))
 text('replyAnswer',turn.answer)
 $('noteScope').hidden=false
 text('noteScope',turn.agents.length?'This writes the individual agent contributions below. The combined answer stays in Chat.':'This writes the assistant’s reply.')
 $('nativePreview').replaceChildren()
 for(const [index,a] of parts.entries()){
 const row=make('details')
 row.append(make('summary',a.role+'   →   Agent-'+(index+1)+'.txt'),line(a.output,'body'))
 $('nativePreview').append(row)
 }
 text('launchNotes','Approve once · '+parts.length+(parts.length===1?' editor':' editors'))
 syncChat()
}
const hostEvents=window.__TAURI__.event.listen('host-step',({payload})=>hostStep(payload))
function hostRun(id,expr,project=false){
 if(!displayReady()||busy)return
 if(project&&(!projectReady(hostTurn)||id!==hostTurn.id))return
 const pending=stopGeneration
 action('Controlling Windows',async()=>{
 resetActivity();text('pcResult','Checking display…')
 await hostEvents
 if(!await refreshDisplays(true)||!displayReady()){resetActivity();text('pcResult','Action cancelled. Check the display and approve again.');return}
 if(pending!==stopGeneration){resetActivity();text('pcResult','Stopped before launch');return}
 beginOutputs(id?hostTurn:null,project)
 if(project)for(const row of $('nativePreview').querySelectorAll('details'))row.open=false
 text('pcResult',project?'Building CSV report · Esc to stop':'Running · Esc to stop')
 try{
 const observe=!id&&!project?window.taskQueue?.capture('calculator',expr):null
 const done=await invoke('host_action',{id,expr,project,display:targetDisplay})
 text('pcResult',done.message)
 for(const file of hostOutputs)fileStatus(file,'Verified',true)
 if(id&&!project&&hostTurn?.id===id){for(const row of $('nativePreview').querySelectorAll('details'))row.open=true}
 const receipt=evidence('Windows · '+(project?'CSV report':id?'Notes':'Calculator'),done.anchor)
 observe?.(done.anchor,receipt,'Calculation checked',true,'Calculator · '+expr+'\n'+done.message)
 window.attachWindowsReplay?.(receipt,done.anchor)
 $('pcReceipt').hidden=false;$('pcReceipt').onclick=()=>openReceipt(receipt)
 text('pcOpen',id?'Open files ↗':'Open receipts ↗')
 $('pcOpen').hidden=false;$('pcOpen').onclick=()=>reveal(done.folder)
 }catch(e){
 for(const file of hostOutputs)fileStatus(file,'Unconfirmed')
 if(/display|monitor/i.test(String(e))){targetDisplay=null;mustSelect=true;await refreshDisplays(true)}
 text('pcResult',hostOutputs.length?'Stopped · '+hostOutputs.filter(f=>f.verified).length+' of '+hostOutputs.length+' files verified. Check saved files.':'Stopped · Check Windows');throw e
 }
 })
}
$('goChat').onclick=()=>tab('chat')
$('launchNotes').onclick=()=>{if(hostTurn)hostRun(hostTurn.id,'')}
$('projectStart').onclick=()=>{tab('chat');$('attach').click()}
$('launchProject').onclick=()=>{if(projectReady(hostTurn))hostRun(hostTurn.id,'',true)}
$('calc').onsubmit=e=>{
 e.preventDefault()
 const expr=$('expr').value.trim().replace(/×/g,'*').replace(/−/g,'-')
 const m=/^(0|[1-9]\d{0,5})\s*([-+*])\s*(0|[1-9]\d{0,5})$/.exec(expr)
 if(!m){notice('Enter two whole numbers, for example 14 + 27.');return}
 hostRun(null,m[1]+m[2]+m[3])
}
sizing();inventory('scan');$('prompt').focus()
