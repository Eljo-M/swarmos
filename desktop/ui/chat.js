'use strict'
const catalog=new Map()
let hostTurn=null
let selected=null,scanning=false,turns=0,activeTurn=null
const line=(v,c)=>make('div',v,c)
const modelTitle=m=>m.label.replace(/^Qwen2\.5-0\.5B-Instruct-Q4_K_M$/i,'Qwen 2.5 · 0.5B')
const info=m=>[m.provider,m.bytes?(m.bytes>1e9?(m.bytes/1e9).toFixed(1)+' GB':Math.round(m.bytes/1e6)+' MB'):'',m.parts>1?m.parts+' parts':''].filter(Boolean).join('  ·  ')
function chooseModel(m){
 selected=m
 text('selected',m?modelTitle(m):'Select a model')
 text('modelName',m?modelTitle(m):'Model library')
 text('modelInfo',m?info(m):'Choose a GGUF or server')
 $('chooseModel').title=m?m.label:'Select a model'
 syncChat()
}
function listModels(){
 $('choices').replaceChildren()
 for(const m of catalog.values()){
 const b=addButton($('choices'),'',()=>{chooseModel(m);$('picker').close();$('prompt').focus()})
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
 if(mode==='scan')catalog.clear()
 for(const m of items)catalog.set(m.id,m)
 const bundled=items.find(m=>m.provider==='Bundled'&&/^qwen2\.5-0\.5b-instruct-q4_k_m$/i.test(m.label))
 chooseModel(catalog.get(selected?.id)||bundled||null)
 listModels()
 text('catalogStatus',items.length?'':'No compatible entries. Select the first shard for a split GGUF.')
 }catch(e){text('catalogStatus',String(e))}
 finally{scanning=false;syncChat()}
}
for(const b of document.querySelectorAll('[data-source]'))b.onclick=()=>inventory(b.dataset.source)
$('library').onclick=$('swap').onclick=$('chooseModel').onclick=()=>{listModels();$('picker').showModal()}
$('close').onclick=()=>$('picker').close()
$('inspectGuest').onclick=()=>{tab('seats');$('guest').open=true}
function syncChat(){
 const frozen=!!busy||scanning
 for(const b of document.querySelectorAll('#chat button,#chat select,#library,#swap,#newchat,#picker [data-source],#choices button'))b.disabled=frozen
 for(const b of document.querySelectorAll('#pc button,#pc input,#sizing input'))b.disabled=frozen
 $('launchNotes').disabled=frozen||!hostTurn
 $('sizing').hidden=$('mode').value==='single'
 $('cancel').hidden=busy!=='Thinking'
 $('cancel').disabled=false
 $('send').hidden=busy==='Thinking'
 $('send').disabled=frozen||!selected||!$('prompt').value.trim()
 $('prompt').disabled=!!busy
 const desks=$('mode').value==='desks'
 const api=selected?.provider.endsWith('API')
 text('scope',desks?'Send writes agent contributions to isolated WSL editors and saves new copies on Windows.':api?'Text goes to your server. Its own network policy applies.':'Text only. You decide which replies to save on this PC.')
 text('hint',desks?'Send also saves agent contributions via '+guest().distro:api?'Trusted server · Prompts may leave this device':'Enter to send   ·   Shift + Enter for a new line')
}
window.syncChat=syncChat
$('cancel').onclick=()=>$('stop').click()
let assignments=[]
function member(id,name,task,color,stateText){
 const row=line('','member '+color)
 const card=line('');card.append(make('b',name),make('small',task));card.title=task
 const state=make('small',stateText);state.id='status'+id
 row.append(line('','pointer'),card,state)
 $('members').append(row)
}
function team(){
 assignments=[]
 const solo=$('mode').value==='single',auto=$('mode').value==='auto'&&$('recommend').checked
 text('howMany',solo?'Solo':$('recommend').checked?'Recommended':$('size').value+' selected')
 text('explain',solo?'Chat directly with the model you choose.':auto?'Your model can answer directly or assemble a team for the task.':'Your model chooses the specialists and divides the work.')
 $('prompt').placeholder=solo?'Message your model…':'Ask your swarm anything…'
 $('members').replaceChildren()
 if(solo)member('Assistant','Assistant','Direct reply','sky','Idle')
 else member('Coordinator','Coordinator','Plans and combines work','mint','Idle')
 syncChat()
}
function sizing(){
 text('sizeValue',$('recommend').checked?'Auto':$('size').value)
 $('size').classList.toggle('manual',!$('recommend').checked)
 team()
}
$('size').oninput=()=>{$('recommend').checked=false;sizing()}
$('recommend').onchange=sizing
$('mode').onchange=sizing
$('prompt').oninput=syncChat
for(const b of document.querySelectorAll('[data-prompt]'))b.onclick=()=>{$('prompt').value=b.dataset.prompt;$('prompt').focus();syncChat()}
function scrollEnd(){$('stream').scrollTop=$('stream').scrollHeight}
function evidence(name,anchor){
 const d=make('details')
 d.append(make('summary',name+' · '+anchor.count+' signed records'),make('pre',JSON.stringify(anchor,null,2)))
 $('chatProof').prepend(d)
}
function resetChat(){
 if((turns||$('prompt').value)&&!confirm('Clear the conversation from this window? Saved files and signed records stay on this PC.'))return
 action('New chat',async()=>{
 await invoke('new_thread');turns=0;hostTurn=null;text('nativePreview','Send a message in Chat first.');$('messages').replaceChildren()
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
const agentEvents=window.__TAURI__.event.listen('agent-progress',({payload:{role,stage:state,text:body}})=>{
 if(!activeTurn||busy!=='Thinking')return
 if(state==='assigned'){
 assignments=JSON.parse(body)
 if($('recommend').checked){text('sizeValue',assignments.length||'Solo');if(assignments.length)$('size').value=assignments.length}
 text('howMany',assignments.length?assignments.length+' specialists':'Direct answer')
 $('statusCoordinator').textContent='Waiting'
 const planDetails=make('details','','assignments')
 planDetails.append(make('summary',assignments.length?'Team plan · '+assignments.length+' assignments':'Plan · Direct answer'))
 for(const [i,a] of assignments.entries()){
 member('agent'+(i+1),a.role,a.task,['lilac','sky','mint','lilac'][i],'Queued')
 planDetails.append(line(a.role+' · '+a.task,'assignment'))
 }
 if(assignments.length){planDetails.open=true;activeTurn.work.append(planDetails)}
 activeTurn.planned=true
 return
 }
 const status=$('status'+role)
 if(status)status.textContent=state==='working'?'Working':'Done'
 if(body&&state==='done'){
 const detail=make('details');detail.append(make('summary',assignments[Number(role.slice(5))-1]?.role||role),line(body,'body'))
 activeTurn.work.append(detail)
 }
 activeTurn.status.textContent=role==='Model'?'Connecting to '+body+'…':role==='Coordinator'&&!activeTurn.planned?'Choosing a team…':role.startsWith('agent')?'Working on assignments…':assignments.length?'Combining contributions…':'Writing a reply…'
})
async function desktops(turn){
 tab('seats')
 await action('Running editors',async()=>{
 await listen;resetSeats()
 turn.agents.forEach((a,i)=>{roles['agent'+(i+1)]=a.role})
 text('seatIntro','Each agent writes its own response in a separate WSL editor. Windows verifies the saved notes.')
 summaries=await invoke('write_desks',{guest:guest(),id:turn.id})
 finishSeats()
 for(const r of summaries)evidence(roles[r.role]+' editor',r.anchor)
 })
}
function showTurn(turn,panel){
 panel.status.textContent=(turn.agents.length?'Coordinator':'Assistant')+'   ·   '+turn.model
 panel.status.classList.add('complete')
 if(turn.prompt.includes('CSV with header · ')){
 const stats=make('details','','calculated');stats.open=true
 stats.append(make('summary','Figures from your prompt'),make('pre',turn.prompt.slice(turn.prompt.indexOf('CSV with header · '))))
 panel.node.append(stats)
 }
 const controls=line('','actions left')
 const save=addButton(controls,'Save to Windows',()=>action('Saving notes',async()=>{
 const anchor=await invoke('save_turn',{id:turn.id})
 evidence('Windows notes',anchor)
 save.textContent='Saved · Open folder ↗';save.onclick=()=>reveal('notes-'+anchor.run)

 save.dataset.export='true'
 }))
 prepareHost(turn)
 addButton(controls,'Use this PC',()=>{prepareHost(turn);tab('pc')})
 if(turn.agents.length)addButton(controls,'Write in WSL',()=>desktops(turn))
 addButton(controls,turn.anchor.count+' signed records',()=>tab('log'))
 panel.node.append(line(turn.answer,'body'),controls)
 evidence('Chat · '+turn.model,turn.anchor)
 scrollEnd()
}
$('composer').onsubmit=async e=>{
 e.preventDefault()
 const prompt=$('prompt').value.trim(),mode=$('mode').value
 if(!prompt||busy||!selected||scanning)return
 if(selected.provider!=='Bundled'&&!confirm('Send to '+selected.label+' ('+info(selected)+')? '+(selected.provider.endsWith('API')?'The server can forward your messages.':'Only load files you trust. Large models may use substantial RAM.')))return
 team()
 const node=line('','turn'),work=line('','contributions'),status=line('Connecting…','status')
 const panel={node,work,status}
 node.append(line(prompt,'question'),work,status)
 $('welcome').hidden=$('starters').hidden=true
 $('messages').append(node);$('prompt').value='';scrollEnd()
 let result
 await action('Thinking',async()=>{
 activeTurn=panel
 try{
 await agentEvents
 result=await invoke('converse',{model:selected.id,prompt,mode,count:mode==='single'||$('recommend').checked?0:Number($('size').value)})
 showTurn(result,panel);turns++
 }catch(err){
 status.textContent='No final answer'
 $('prompt').value=prompt
 for(const el of document.querySelectorAll('.member>small'))if(el.textContent==='Working')el.textContent='Stopped'
 throw err
 }finally{activeTurn=null}
 })
 if(result&&mode==='desks')await desktops(result)
 else if(current==='chat')$('prompt').focus()
}

let figures=''
$('attach').onclick=()=>{
 if(busy)return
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
 evidence('WSL · CSV analysis',result.anchor)
 figures=result.summary
 text('figures',figures)
 $('readCsv').hidden=true;$('useCsv').hidden=false
 $('csvPreview').showModal()
 })
}
$('useCsv').onclick=()=>{
 const input=$('prompt')
 const next=(input.value.trim()||'Summarize these results and flag missing values.')+'\n\n'+figures
 $('csvPreview').close()
 if(next.length>2400){notice('Shorten your message to fit the figures.');return}
 input.value=next;input.focus();syncChat()
}

function prepareHost(turn){
 hostTurn=turn
 const parts=turn.agents.length?turn.agents:[{role:'Assistant',output:turn.answer}]
 $('nativePreview').replaceChildren()
 for(const [index,a] of parts.entries()){
 const row=make('details')
 row.append(make('summary',a.role+'   →   Agent-'+(index+1)+'.txt'),line(a.output,'body'))
 $('nativePreview').append(row)
 }
 text('launchNotes','Approve once · '+parts.length+(parts.length===1?' window':' windows'))
 syncChat()
}
const hostEvents=window.__TAURI__.event.listen('host-step',({payload})=>{
 if(busy==='Controlling Windows')$('hostLog').prepend(line(payload,'entry'))
})
function hostRun(id,expr){
 action('Controlling Windows',async()=>{
 await hostEvents
 $('pcOpen').hidden=true;$('hostLog').replaceChildren()
 text('pcResult','Running · Esc to stop')
 try{
 const done=await invoke('host_action',{id,expr})
 text('pcResult',done.message)
 evidence('Windows · '+(id?'Notes':'Calculator'),done.anchor)
 $('pcOpen').hidden=false;$('pcOpen').onclick=()=>reveal(done.folder)
 }catch(e){text('pcResult','Stopped · Check Windows');throw e}
 })
}
$('goChat').onclick=()=>tab('chat')
$('launchNotes').onclick=()=>{if(hostTurn)hostRun(hostTurn.id,'')}
$('calc').onsubmit=e=>{
 e.preventDefault()
 const expr=$('expr').value.trim().replace(/×/g,'*').replace(/−/g,'-')
 const m=/^(0|[1-9]\d{0,5})\s*([-+*])\s*(0|[1-9]\d{0,5})$/.exec(expr)
 if(!m){notice('Enter two whole numbers, for example 14 + 27.');return}
 hostRun(null,m[1]+m[2]+m[3])
}
sizing();inventory('scan');$('prompt').focus()
