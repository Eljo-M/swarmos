// SPDX-License-Identifier: MIT
// The editor holds text. Only the isolated checker can run it. Browser pixels
// are accepted only after a matching report and never loaded as a document.
'use strict'
;(()=>{
 const root=$('lab'),files={html:'index.html',css:'style.css',js:'app.js'}
 const labels={click:'Click',fill:'Fill',text:'Check text',value:'Check value'}
 const views=[[1100,720],[390,780]]
 const failures={mismatch:'Unexpected result',hidden:'Element hidden',missing:'Element missing',unsupported:'Unsupported operation',
  ambiguous:'Ambiguous target',blocked:'Blocked by policy',script:'Script error',timeout:'Timed out',assets:'Asset check failed'}
 const statusNames={working:'Working',done:'Finished',failed:'Failed'}
 const local=m=>m&&m.bytes>0&&['Bundled','Ollama','Selected','Folder','LM Studio','Downloads','Unsloth','Hugging Face'].includes(m.provider)
 const hex=(s,n=64)=>typeof s==='string'&&s.length===n&&/^[a-f0-9]+$/.test(s)
 const anchor=a=>a?.v===1&&hex(a.run,32)&&receiptFields(a)&&Number.isSafeInteger(a.count)&&a.count>0&&a.count<=128
 const external=({v,run,nonce,public_key,final_hash,count})=>({v,run,nonce,public_key,final_hash,count})
 const follows=(next,prev)=>next.public_key===prev.public_key&&['run','nonce','final_hash'].every(k=>next[k]!==prev[k])
 const bytes=t=>new TextEncoder().encode(t)
 const digest=async s=>Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes(s))),n=>n.toString(16).padStart(2,'0')).join('')
 const nonce=()=>Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,'0')).join('')
 const clean=t=>typeof t==='string'&&!/[\u0000-\u0008\u000b-\u000c\u000e-\u001f\u007f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/u.test(t)&&!t.includes('\r')&&!/[\ud800-\udfff]/u.test(t)
 const validGoal=t=>clean(t)&&[...t.trim()].length>=3&&[...t].length<=1200
 const shape=d=>({goal:d.goal,html:d.html,css:d.css,js:d.js,steps:d.steps.map(({op,id,text})=>({op,id,text}))})
 function problem(d){
  if(!validGoal(d.goal))return 'Describe the app in 3–1,200 characters.'
  for(const key of Object.keys(files)){
   if(!clean(d[key])||!d[key].trim()||bytes(d[key]).length>49152)return 'Enter plain source in '+files[key]+' · 48 KiB maximum.'
  }
  if(!Array.isArray(d.steps)||!d.steps.length||d.steps.length>10)return 'Add between 1 and 10 browser steps.'
  for(const [i,s] of d.steps.entries()){
   if(typeof s?.op!=='string'||!Object.hasOwn(labels,s.op)||typeof s.id!=='string'||!/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(s.id))return 'Step '+(i+1)+' needs a valid element ID without #.'
   if(!clean(s.text)||[...s.text].length>256||s.op==='click'&&s.text!=='')return 'Check the value for step '+(i+1)+' · 256 characters maximum.'
  }
  return d.steps.some(s=>['text','value'].includes(s.op))?'':'Include a text or value check.'
 }
 const put=(parent,el,id)=>{if(id)el.id=id;parent.append(el);return el}
 const block=(parent,cls,id)=>put(parent,line('',cls),id)
 const button=(parent,id,name,fn,cls='')=>{
  const b=put(parent,make('button',name,cls),id);b.type='button';b.onclick=fn;return b
 }
 const labelled=(tag,label,cls='')=>{const el=make(tag,'',cls);el.setAttribute('aria-label',label);return el}
 const lead=block(root,'labLead'),prompt=block(lead,'labPrompt')
 const top=block(prompt,'labRow')
 const label=put(top,make('label','What should the app do?'));label.htmlFor='labGoal'
 const fresh=button(top,'labNew','New project',()=>open('',true))
 const goal=put(prompt,make('textarea'),'labGoal')
 goal.rows=2;goal.placeholder='Describe the interface, interaction and expected result…'
 const manage=block(lead,'labManage')
 const choose=button(manage,'labModel','Choose local GGUF',()=>$('library').click())
 const generate=button(manage,'labGenerate','Draft with model',propose,'primary')
 const info=put(root,make('small'),'labScope')
 const progress=block(root,'labRow','labProgress');progress.setAttribute('aria-label','Observed activity')
 progress.setAttribute('role','status')
 const report=block(root,'labReport','labReport')
 const desk=block(root,'labDesk'),editor=block(desk,'labEditor'),tabs=block(editor,'labRow labTabs')
 const menu={},code={}
 let currentFile='html',parent=null,reportData=null,saved=null,signature=null,waiting=null,version=0
 let tested=null,tooLargeToRepair=false,generated=null
 for(const [key,name] of Object.entries(files)){
  menu[key]=button(tabs,'labTab'+key,name,()=>selectFile(key))
  menu[key].setAttribute('aria-controls','lab'+key)
  const field=put(editor,labelled('textarea',name,'labCode'),'lab'+key)
  field.spellcheck=false;field.wrap='off';field.autocomplete='off';field.autocapitalize='off'
  field.oninput=edited;field.placeholder='Enter '+name+' source'
  code[key]=field
 }
 const stats=block(editor,'labRow labStats')
 const size=put(stats,make('small'))
 const wrap=button(stats,'labWrap','Wrap lines',()=>{
  const on=wrap.getAttribute('aria-pressed')!=='true'
  wrap.setAttribute('aria-pressed',String(on))
  for(const field of Object.values(code))field.wrap=on?'soft':'off'
 })
 wrap.setAttribute('aria-pressed','false')
 const draftPins=put(editor,make('details','','labPins'),'labDraftPins')
 const requirements=put(editor,make('details'))
 requirements.append(make('summary','Required file links'),make('p','Use full HTML. Include these two references exactly once. Keep styles and scripts in their own files. No other URLs.'),
  make('pre','<link rel="stylesheet" href="style.css">\n<script src="app.js" defer></script>'))
 const checks=block(desk,'labChecks'),row=block(checks,'labRow')
 row.append(make('h2','Browser checks'))
 const add=button(row,'labAdd','+ Step',()=>{appendStep();edited();steps.lastElementChild.querySelector('select').focus()})
 const steps=block(checks,'labSteps','labSteps')
 const guide=put(checks,make('p','Target an element by its ID. Both browsers run the same steps. Include at least one exact text or value check.'))
 const actions=block(root,'labRow labActions')
 const notice=put(actions,make('span'),'labStatus');notice.setAttribute('role','status')
 const clone=button(actions,'labFork','Edit as new',fork)
 const run=button(actions,'labReview','Review tests',review,'primary')
 const history=block(root,'labHistory')
 const older=put(root,make('details','','labHistory'),'labOlderPins')
 older.append(make('summary','Earlier test pins'))
 root.append(actions)
 function proofGroup(container,title,anchor){
  container.replaceChildren(make('summary',title),
   make('p','Save each JSON pin separately in a trusted location outside the project and evidence folders. For independent verification, compare the signing key with a trusted copy.'),
   make('p',receiptLabel(anchor)))
 }
 function proofRow(box,label,value){
  // Copy a small, fixed projection only. Never read the clipboard or include source or screenshots.
  const hashOnly=typeof value==='string',json=hashOnly?value:JSON.stringify(value,null,2)
  const row=block(box,'labRow labPin')
  row.append(make('b',hashOnly?'Test plan SHA-256':label+' · '+value.anchor.run.slice(0,10)))
  const status=put(row,make('small'));status.setAttribute('role','status')
  const raw=put(box,labelled('textarea',hashOnly?'Full plan hash':label+' pin JSON','labPinText'))
  raw.rows=hashOnly?2:4;raw.readOnly=true;raw.spellcheck=false;raw.value=json
  button(row,'',hashOnly?'Copy plan hash':'Copy '+label.toLowerCase()+' pin',async()=>{
   try{
    await navigator.clipboard.writeText(json)
    status.textContent='Copied'
   }catch{
    if(!box.isConnected||!box.open)return
    status.textContent='Select and copy the text below.'
    raw.focus();raw.select()
   }
  })
 }
 function clearDraftProof(){
  signature?.remove();signature=generated=null
  draftPins.replaceChildren();draftPins.hidden=true
  for(const note of steps.querySelectorAll('.labBinding'))note.remove()
 }
 function say(s,issue=false){notice.textContent=s;notice.classList.toggle('labIssue',issue)}
 function selectFile(key){
  currentFile=key
  for(const id of Object.keys(files)){
   menu[id].setAttribute('aria-pressed',String(id===key));code[id].hidden=id!==key
  }
  const count=bytes(code[key].value).length
  size.textContent=count.toLocaleString()+' / 49,152 bytes'+(count>49152?' · Over limit':'')
  size.classList.toggle('labIssue',count>49152)
 }
 function pointToIssue(issue,d){
  say(issue,true)
  const key=Object.keys(files).find(k=>issue.includes(files[k]))
  if(key)selectFile(key)
  const step=Number(/step (\d+)/i.exec(issue)?.[1])
  const field=key?code[key]:!validGoal(d.goal)?goal:step?
   steps.children[step-1]?.querySelector(issue.includes('element ID')?'input':'textarea'):
   steps.querySelector('select')||add
  if(field&&!field.disabled&&!field.hidden){
   field.setAttribute('aria-invalid','true')
   field.setAttribute('aria-describedby','labStatus')
   field.focus();field.scrollIntoView({block:'center'})
  }
 }
 function clearIssue(){
  for(const node of root.querySelectorAll('[aria-invalid]')){
   node.removeAttribute('aria-invalid');node.removeAttribute('aria-describedby')
  }
 }
 function appendStep(init={op:'text',id:'',text:''}){
  if(steps.childElementCount>=10)return
  const box=block(steps,'labStep'),n=put(box,make('b'))
  const op=put(box,make('select'))
  for(const [key,title] of Object.entries(labels))op.append(new Option(title,key))
  op.value=init.op
  const id=put(box,make('input'));id.placeholder='Element ID';id.value=init.id;id.maxLength=64
  const value=put(box,make('textarea'));value.value=init.text;value.rows=1;value.spellcheck=false
  const tools=block(box,'labStepTools')
  const up=button(tools,'','↑',()=>{const before=box.previousElementSibling;if(before){before.before(box);edited();op.focus()}})
  const remove=button(tools,'','×',()=>{const next=box.nextElementSibling||box.previousElementSibling;box.remove();edited();(next?.querySelector('select')||add).focus()})
  box.update=(i,locked)=>{
   n.textContent=String(i+1)
   for(const [node,title] of [[op,'Operation'],[id,'Element ID'],[value,op.value==='fill'?'Input text':'Expected result'],[up,'Move up'],[remove,'Remove']]){
    node.disabled=locked;node.setAttribute('aria-label',title+' · Step '+(i+1))
   }
   up.disabled=locked||i===0;up.title='Move up';remove.title='Remove step'
   value.hidden=op.value==='click';value.placeholder=op.value==='fill'?'Input text':'Exact expected result'
  }
  box.read=()=>({op:op.value,id:id.value,text:op.value==='click'?'':value.value})
  op.onchange=id.oninput=value.oninput=edited
 }
 function draft(){return {goal:goal.value,html:code.html.value,css:code.css.value,js:code.js.value,steps:[...steps.children].map(x=>x.read())}}
 function load(d){
  clearIssue()
  goal.value=d.goal
  for(const key of Object.keys(files))code[key].value=d[key]
  steps.replaceChildren();d.steps.forEach(appendStep)
  selectFile('html');version++
 }
 function dirty(){return !!(goal.value||steps.childElementCount||Object.values(code).some(c=>c.value)||reportData||history.childElementCount)}
 function reset(){
  version++;waiting=null;parent=reportData=saved=tested=null;tooLargeToRepair=false
  clearDraftProof()
  older.querySelectorAll('.labPins').forEach(n=>n.remove());older.hidden=true;older.open=false
  for(const d of document.querySelectorAll('dialog.labDialog'))d.close()
  history.replaceChildren();report.replaceChildren();progress.replaceChildren()
  load({goal:'',html:'',css:'',js:'',steps:[]});say('');sync()
 }
 function open(value='',fresh=false){
  if(busy)return
  if(fresh||value&&value!==goal.value){
   if(dirty()&&!confirm('Replace this Build & test project, including unsaved edits and browser results? Saved files and receipts stay on this PC.'))return
   reset();goal.value=value
  }
  tab('lab');goal.focus({preventScroll:true})
 }
 function edited(){
  version++
  clearIssue()
  if(generated)clearDraftProof()
  progress.replaceChildren()
  say(parent?'Editing a repair · The original checks stay locked.':'')
  sync()
 }
 function sync(){
  const frozen=!!busy||!!waiting,passed=!!reportData?.passed
  const locked=frozen||passed||!!parent
  const eligible=local(selected)
  fresh.disabled=frozen
  choose.textContent=eligible?modelTitle(selected):'Choose local GGUF'
  choose.title=eligible?selected.label+' · '+selected.provider:'Only local GGUF files can draft an app.'
  choose.disabled=frozen||scanning
  const unchanged=parent&&tested&&Object.keys(files).every(k=>code[k].value===tested[k])
  info.textContent=parent?(tooLargeToRepair?'Too large for a model repair. Edit the files manually and retest with the original checks.':
   'Model repair uses the last tested HTML, script, goal, checks and failure codes. Only app.js can change. Manual edits can change all files.'):
   'Write the files yourself or share just the brief with a local GGUF. Generated code stays inactive until you approve browser tests.'
  goal.readOnly=locked
  for(const field of Object.values(code))field.readOnly=frozen||passed
  generate.textContent=parent?'Propose repair':'Draft with model'
  generate.disabled=frozen||passed||scanning||!eligible||!validGoal(goal.value)||tooLargeToRepair
  add.disabled=locked||steps.childElementCount>=10
  ;[...steps.children].forEach((el,i)=>el.update(i,locked))
  guide.textContent=unchanged?'Change a file before retesting, or choose Edit as new to test from scratch.':
   parent||passed?'Checks locked to this run. Choose Edit as new to change them.':
   'Use element IDs without #. Include at least one exact text or value check.'
  clone.hidden=!parent&&!passed;clone.disabled=frozen
  run.textContent=passed?'Test again':parent?'Review retest':'Review tests'
  run.disabled=frozen||!dirty()||!!unchanged
  for(const b of root.querySelectorAll('.labHistory button,.labReport button,.labStats button'))b.disabled=frozen
  const repair=$('labRepair')
  if(repair){
   repair.disabled=frozen||scanning||tooLargeToRepair
   repair.textContent=tooLargeToRepair?'Manual repair only':eligible?'Propose repair':'Choose repair model'
   repair.title=tooLargeToRepair?'This version exceeds the repair context':eligible?'Use '+selected.label+' for the last failed version':'Choose a local GGUF'
  }
  selectFile(currentFile)
 }
 function fork(){
  if(busy||waiting||!reportData)return
  archive();parent=null;reportData=saved=tested=null;tooLargeToRepair=false;edited()
  say('New draft · Results for the previous version are in history.')
  goal.focus()
 }
 function archive(){
  if(!reportData)return
  const item=make('details')
  item.append(make('summary',(reportData.passed?'Passed':'Failed')+' · '+reportData.anchor.run.slice(0,10)),...report.childNodes)
  item.querySelectorAll('[data-current]').forEach(n=>n.remove())
  if(saved){
   const folder=saved.folder
   button(item.querySelector('.labRow'),'','Open project ↗',()=>reveal(folder))
  }
  history.prepend(item)
  while(history.children.length>4){
   const old=history.lastElementChild,pins=old.querySelector('.labPins')
   if(pins){
    pins.open=false
    pins.querySelector('summary').textContent=old.querySelector('summary').textContent
    older.firstElementChild.after(pins);older.hidden=false
   }
   old.remove()
  }
 }

 function taskEvent({payload:e}){
  const w=waiting
  if(!w||stale(w)||!e||e.request_id!==w.id||!w.roles.includes(e.role)||typeof e.stage!=='string'||!Object.hasOwn(statusNames,e.stage))return
  let part=w.events.get(e.role)
  if(part&&part.dataset.stage!=='working')return
  if(!part){part=put(progress,make('span'));w.events.set(e.role,part)}
  part.dataset.stage=e.stage
  part.textContent=e.role+' · '+statusNames[e.stage]
 }
 const listening=window.__TAURI__.event.listen('lab-progress',taskEvent).then(()=>true,()=>false)
 const stale=w=>waiting!==w||w.version!==version||w.stop!==stopGeneration
 function require(ok){if(!ok)throw Error('Invalid lab response')}
 async function perform(title,roles,fn,id=nonce()){
  if(waiting||busy)return
  const w={id,stop:stopGeneration,version,roles,events:new Map()}
  waiting=w;progress.replaceChildren();say(title+'…')
  await action(title,async()=>{
   try{
    await listening
    if(!stale(w))await fn(w)
   }catch(e){
    if(stale(w))return
    const reason=String(e)
    if(parent&&/exceeds the local repair context/i.test(reason))tooLargeToRepair=true
    say(/invalid lab response/i.test(reason)?'The response did not match this project. Kept the previous version.':
     /possible credentials/i.test(reason)?'Remove possible credentials from the goal, source and browser checks.':
     /signed evidence changed|completed browser test from this chat/i.test(reason)?'The previous test record is unavailable. Choose Edit as new and test again.':
     /project changed|review expired|preview expired|plan expired/i.test(reason)?'Review the current project and checks again.':
     /repair needs new source/i.test(reason)?'Change a source file before retesting. The goal and checks must stay the same.':
     /exceeds the local repair context/i.test(reason)?'This project is too large for a model repair. Edit the files manually, then retest.':
     /ran out of space/i.test(reason)?'The model reached its output limit. Try a smaller app or edit the files manually.':
     /did not provide usable controls/i.test(reason)?'Give an example input, action and expected result, or edit the files yourself.':
     /review the three source files/i.test(reason)?'Check the goal, source, element IDs and expected results. Remove sensitive values.':
     /decline|cancel|stop/i.test(reason)?'Cancelled. Nothing new was accepted.':
     /wsl|distro|linux|chrom|guest|sandbox|bwrap/i.test(reason)?'Isolated browsers unavailable. Check WSL in Computers, then retry.':
     /offline|network|url|script|style|asset|link|document/i.test(reason)?'Review the file links, scripts and offline restrictions.':
     /model|gguf|draft|json|token/i.test(reason)?'No usable draft returned. Try a simpler brief or edit manually.':
      'Could not finish. Check the project and try again.',true)
   }finally{
    if(w.stop!==stopGeneration){
     say('Stop requested · No new result accepted. Check saved files before retrying.')
     progress.replaceChildren()
    }else for(const [role,badge] of w.events)if(badge.dataset.stage==='working')badge.textContent=role+' · No final update'
    if(waiting===w)waiting=null
   }
  })
  sync()
 }
 async function propose(){
  if(generate.disabled||waiting)return
  const prior=parent,model=selected,brief=goal.value,before=JSON.stringify(draft())
  if(!local(model)||!validGoal(brief))return
  if(prior&&Object.keys(files).some(k=>code[k].value!==tested[k])&&
    !confirm('Start again from the last failed version? This discards all untested changes, including HTML and CSS. The model can revise only app.js.'))return
  if(!prior&&(steps.childElementCount||Object.values(code).some(f=>f.value))&&
    !confirm('Replace the current files and checks with a new model proposal? Unsaved edits will be lost.'))return
  if(!confirmSelected(model))return
  await perform(prior?'Repairing app':'Generating app',prior?['Repair']:['Planner','Interface','Behavior'],async w=>{
   const result=await invoke('lab_generate',{model:model.id,goal:brief,parent:prior,requestId:w.id})
   if(stale(w))return
   require(result?.model===model.label&&result.parent===prior&&anchor(result.anchor)&&result.anchor.count===(prior?3:7)&&
    result.draft?.goal===brief&&!problem(result.draft))
   const d=shape(result.draft)
   const targets=result.targets
   const target=s=>typeof s==='string'&&/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(s)
   require(Array.isArray(targets)&&(!prior||!targets.length)&&targets.length<=d.steps.length&&
    targets.every((t,i)=>Number.isSafeInteger(t?.step)&&t.step>=0&&t.step<d.steps.length&&
     (i===0||targets[i-1].step<t.step)&&target(t.from)&&
     (t.to===null?t.from===d.steps[t.step].id:target(t.to)&&t.to===d.steps[t.step].id&&t.from!==t.to)))
   require(!prior||follows(result.anchor,reportData.anchor)&&
    d.html===tested.html&&d.css===tested.css&&d.js!==tested.js&&JSON.stringify(d.steps)===JSON.stringify(tested.steps))
   require(result.draft_hash===await digest(JSON.stringify(d)))
   if(stale(w))return
   require(before===JSON.stringify(draft())&&selected?.id===model.id)
   load(d)
   const receipt=evidence((prior?'Repair · ':'App draft · ')+modelTitle(model),result.anchor)
   clearDraftProof()
   generated={anchor:external(result.anchor),draft_hash:result.draft_hash,model:result.model}
   for(const item of targets){
    const note=make('small',item.to?'Matched #'+item.from+' to #'+item.to+' in the HTML. Check this choice.':
     'No clear match for #'+item.from+'. Check the element ID in the HTML.','labBinding')
    note.classList.toggle('labIssue',!item.to)
    steps.children[item.step].append(note)
   }
   proofGroup(draftPins,'Generation pin',result.anchor)
   draftPins.append(make('p','Only the unchanged proposal matches this pin. Review any edits independently.'))
   proofRow(draftPins,'Generation',generated)
   draftPins.hidden=false;draftPins.open=false
   signature=button(stats,'','Draft receipt',()=>openReceipt(receipt))
   if(prior)selectFile('js')
   say(prior?'New script ready · Review app.js, then rerun the original checks.':'Check all three files and the expected results before testing.')
   if(targets.length)say(targets.some(t=>!t.to)?'Review the highlighted element IDs before testing.':'Check the matched element IDs and the expected results.',true)
   if(current==='lab'){
    editor.scrollIntoView({block:'start'})
    menu[currentFile].focus({preventScroll:true})
   }
  })
 }
 function dialog(title,trigger){
  const d=make('dialog','','labDialog'),header=block(d,'labRow')
  d.setAttribute('aria-label',title)
  header.append(make('h2',title))
  const close=button(header,'','Back',()=>d.close())
  d.addEventListener('close',()=>{
   d.remove()
   if(current==='lab'&&trigger.isConnected&&!busy)trigger.focus({preventScroll:true})
  },{once:true})
  document.body.append(d)
  return {d,close}
 }
 async function review(){
  if(waiting||busy||run.disabled)return
  const d=draft(),issue=problem(d)
  if(issue){pointToIssue(issue,d);return}
  const snapshot=JSON.stringify(d),base=parent,v=version
  const {d:sheet}=dialog('Review browser tests',run)
  sheet.id='labConfirm'
  sheet.append(make('p','Run this code in two isolated Chrome sessions in WSL. Windows asks for confirmation. Test evidence includes plain text and may include screenshots. Avoid secrets.'),
   make('p',d.goal,'labQuote'))
  const ol=put(sheet,make('ol'))
  for(const s of d.steps)ol.append(make('li',labels[s.op]+' · #'+s.id+(s.op==='click'?'':' · '+JSON.stringify(s.text))))
  for(const note of steps.querySelectorAll('.labBinding'))sheet.append(make('p',note.textContent,'labQuote'))
  for(const [key,name] of Object.entries(files)){
   const part=put(sheet,make('details'))
   const raw=labelled('pre',name+' source')
   raw.textContent=d[key];raw.tabIndex=0
   part.append(make('summary',name+' · '+bytes(d[key]).length.toLocaleString()+' bytes'),raw)
  }
  const requestId=nonce(),stop=stopGeneration,deadline=Date.now()+900000
  const full=put(sheet,make('details'),'labPlanReview')
  full.hidden=true
  const bottom=block(sheet,'labRow labConfirmBar')
  const feedback=put(bottom,make('small','Preparing local review…'),'labPlanStatus')
  feedback.setAttribute('role','status')
  let plan=null
  const start=button(bottom,'labRun','Continue to Windows',()=>{
   if(!sheet.open||busy||waiting||!plan||start.disabled)return
   start.disabled=true
   sheet.close()
   if(Date.now()>=deadline){say('Test review expired. Review the project again.',true);return}
   if(current!=='lab'||stop!==stopGeneration||v!==version||parent!==base||JSON.stringify(draft())!==snapshot){
    say('Project changed. Review the files and tests again.',true);return
   }
   test(d,base,requestId,plan)
  },'primary')
  start.disabled=true
  sheet.showModal()
  try{
   const [p,hash]=await Promise.all([invoke('lab_preview',{draft:d,parent:base,requestId}),digest(snapshot)])
   if(!sheet.open)return
   require(current==='lab'&&stop===stopGeneration&&v===version&&parent===base&&JSON.stringify(draft())===snapshot)
   require(hex(p?.run,32)&&p.run!==base&&p.run!==requestId&&hex(p.plan_hash)&&hex(p.policy)&&p.draft_hash===hash)
   plan={run:p.run,plan_hash:p.plan_hash,draft_hash:p.draft_hash,policy:p.policy}
   full.hidden=false
   full.append(make('summary','Plan SHA-256 · '+plan.plan_hash.slice(0,10)),
    make('p','Compare this plan hash with the Windows prompt. Keep a separate copy for review.'))
   proofRow(full,'Plan',plan.plan_hash)
   start.disabled=false
   feedback.textContent='1100 × 720 and 390 × 780'
   const expiry=setTimeout(()=>{
    start.disabled=true;plan=null
    feedback.textContent='Review expired. Go back and review again.'
   },Math.max(0,deadline-Date.now()))
   sheet.addEventListener('close',()=>clearTimeout(expiry),{once:true})
  }catch(e){
   if(!sheet.open)return
   const reason=String(e)
   feedback.textContent=/possible credentials/i.test(reason)?'Remove possible credentials from this project.':
    /source files|browser checks|repair needs/i.test(reason)?'Review the source, goal and browser checks.':
    /invalid lab response/i.test(reason)?'Project or review changed. Go back and review again.':
    'Local review unavailable. Return to the project and retry.'
   feedback.className='labIssue'
  }
 }
 function resultBox(box,[width,height]){
  if(!Array.isArray(box)||box.length!==4||!box.every(Number.isSafeInteger))return false
  const [x,y,w,h]=box
  return x>=0&&y>=0&&w>0&&h>0&&x+w<=width&&y+h<=height
 }
 async function capture(image,[w,h]){
  if(image===null)return
  require(typeof image==='string'&&image.length<=655360&&image.startsWith('iVBORw0KGgo')&&
   /^[A-Za-z0-9+/]+={0,2}$/.test(image)&&image.length%4===0)
  const raw=atob(image)
  require(raw.length>=33&&raw.length<=491520&&raw.slice(12,16)==='IHDR')
  const view=new DataView(Uint8Array.from(raw.slice(0,24),x=>x.charCodeAt(0)).buffer)
  require(view.getUint32(16)===w&&view.getUint32(20)===h)
  const preview=new Image()
  preview.src='data:image/png;base64,'+image
  await preview.decode()
  require(preview.naturalWidth===w&&preview.naturalHeight===h)
 }
 async function checkSeat(seat,i,steps){
  const size=views[i]
  require(seat?.slot===i&&seat.width===size[0]&&seat.height===size[1]&&Number.isSafeInteger(seat.elapsed_ms)&&seat.elapsed_ms>=0&&seat.elapsed_ms<=25000)
  const {code,step,results}=seat,passed=code==='pass'
  require(typeof code==='string'&&(passed||Object.hasOwn(failures,code))&&Array.isArray(results)&&results.length<=steps.length)
  if(passed)require(step===null&&results.length===steps.length)
  else if(step!==null)require(['missing','ambiguous','hidden','unsupported','timeout','mismatch'].includes(code)&&
   Number.isInteger(step)&&step>=0&&step<steps.length&&results.length===step+1)
  else require(['script','blocked','assets','timeout'].includes(code))
  for(const [j,r] of results.entries()){
   const s=steps[j]
   require(r?.id===s.id&&r.op===s.op&&r.ok===(step!==j))
   require(!r.ok&&code!=='mismatch'&&r.box===null||resultBox(r.box,size))
   if(r.ok&&s.op!=='click')require(r.actual_hash===await digest(s.text))
   else if(!r.ok&&code==='mismatch')require(s.op!=='click'&&hex(r.actual_hash)&&r.actual_hash!==await digest(s.text))
   else require(r.actual_hash===null)
  }
  require(seat.image===null||!['blocked','assets','script','timeout'].includes(code))
  await capture(seat.image,size)
 }
 async function test(d,base,requestId,plan){
  const raw=JSON.stringify(d)
  await perform('Testing app',['Desktop','Mobile'],async w=>{
   const result=await invoke('lab_test',{draft:d,parent:base,requestId:w.id})
   if(stale(w))return
   require(anchor(result?.anchor)&&result.parent===base&&hex(result.plan_hash)&&hex(result.policy)&&result.draft_hash===await digest(raw))
   require(result.anchor.run===plan.run&&['plan_hash','draft_hash','policy'].every(k=>result[k]===plan[k]))
   require(result.passed?hex(result.export_run,32)&&![base,plan.run,requestId,generated?.anchor.run].includes(result.export_run):result.export_run===null)
   require(!base||follows(result.anchor,reportData.anchor))
   require(!generated||generated.draft_hash===result.draft_hash&&follows(result.anchor,generated.anchor))
   require(Array.isArray(result.seats)&&result.seats.length===2&&result.passed===result.seats.every(s=>s?.code==='pass'))
   await Promise.all(result.seats.map((seat,i)=>checkSeat(seat,i,d.steps)))
   require(result.anchor.count===4+result.seats[0].results.length+result.seats[1].results.length)
   if(stale(w))return
   require(parent===base&&JSON.stringify(draft())===raw)
   archive()
   parent=result.passed?null:result.anchor.run
   reportData=result;saved=null;tested=d;tooLargeToRepair=false
   showReport(result,d)
   say(result.passed?'Both browsers passed. Review the results before saving.':'Inspect the failure. Change a file or propose a repair before retesting.')
   if(current==='lab'){
    report.scrollIntoView({block:'start'})
    report.querySelector('h2').focus({preventScroll:true})
   }
  },requestId)
 }

 const fixes={
  missing:['html','Check that the target exists with this exact ID in the HTML when the step runs.'],
  ambiguous:['html','Give the target a unique ID. More than one element matched.'],
  unsupported:['html','Check that the target supports this operation. For text input, use an editable field.'],
  hidden:['css','Check visibility and bounds at this viewport size.'],
  assets:['html','Review the local references to style.css and app.js in index.html.'],
  script:['js','Check app.js for an error during loading or interaction.'],
  mismatch:['js','Check the calculation and output formatting against the exact expected value.'],
  blocked:['html','Review scripts, file references and external requests against the offline restrictions.'],
  timeout:['js','Check for long-running code or a step that never finishes.']
 }
 function failureHelp(card,result,source,failed){
  const blocklist=block(card,'labFixes')
  const groups=new Map()
  for(const seat of failed){
   const key=seat.code+'/'+seat.step
   if(!groups.has(key))groups.set(key,{code:seat.code,step:seat.step,titles:[]})
   groups.get(key).titles.push(seat.slot?'Mobile':'Desktop')
  }
  for(const {code:reason,step,titles} of groups.values()){
   const [key,help]=fixes[reason]
   const box=block(blocklist,'labRow labFix')
   const desc=block(box,'')
   const spec=step===null?null:source.steps[step]
   const prefix=titles.length===2?'Both views':titles[0]
   desc.append(make('b',prefix+' · '+failures[reason]+(spec?' · Step '+(step+1)+' · '+labels[spec.op]+' #'+spec.id:'')))
   if(spec&&spec.op!=='click')desc.append(make('code',(spec.op==='fill'?'Input ':'Expected ')+JSON.stringify(spec.text)))
   desc.append(make('p',help))
   const inspect=button(box,'','Inspect '+files[key],()=>{
    if(current!=='lab'||busy||waiting||reportData!==result)return
    selectFile(key)
    const field=code[key]
    field.focus({preventScroll:true});field.scrollIntoView({block:'center'})
    // Navigation only. A textual occurrence in source is not evidence of an element.
    const index=spec?field.value.indexOf(spec.id):-1
    if(index>=0){
     field.setSelectionRange(index,index)
     const before=field.value.slice(0,index)
     const style=getComputedStyle(field),line=before.split('\n').length-1
     field.scrollTop=Math.max(0,line*parseFloat(style.lineHeight)-field.clientHeight/3)
    }
   })
   inspect.dataset.current='true'
  }
  blocklist.append(make('p','Change the source to retest. Model repair can only revise app.js. To change the goal or a check, choose Edit as new for a separate run.'))
 }
 // The guest recorded element bounds before each attempted action, then
 // returned one final image. Neither pointer location nor per-step time was
 // recorded. Each seat is browsed separately, with no playback clock.
 function targetInspector(card,seats){
  const head=block(card,'labRow labInspect')
  const help='Final screenshots · Outlines show earlier target bounds. Content may have moved.'
  let enabled=false
  const views=[]
  const toggle=button(head,'','Inspect targets',()=>{
   enabled=!enabled
   toggle.setAttribute('aria-pressed',String(enabled))
   note.textContent=enabled?help:'Final screenshots · Times cover each full browser run.'
   for(const refresh of views)refresh()
  })
  toggle.setAttribute('aria-pressed','false')
  toggle.hidden=!seats.some(s=>s.image&&s.results.some(r=>r.box))
  const note=put(head,make('small','Final screenshots · Times cover each full browser run.'))
  return (pane,seat,title)=>{
   if(!seat.image){
    pane.append(make('p','No screenshot returned.','labNoFrame'))
    return
   }
   const rows=seat.results
   let j=Math.max(0,rows.length-1)
   const frame=button(pane,'','',()=>{
    const {d}=dialog(title+' · Final screenshot',frame)
    const zoom=button(d.firstElementChild,'','Actual size',()=>{
     const actual=d.classList.toggle('labActual')
     zoom.textContent=actual?'Fit':'Actual size'
     if(actual)showBounds()
    })
    if(enabled)put(d,make('small',help))
    const scroll=block(d,'labZoom');scroll.tabIndex=0
    scroll.setAttribute('aria-label',title+' screenshot')
    // The full-size view uses the very same bounds and selected step.
    // Move the controls back on close without touching another seat.
    scroll.append(still)
    if(enabled)d.append(controls)
    d.addEventListener('close',()=>{
     frame.append(still);frame.after(controls)
    },{once:true})
    d.showModal()
   },'labFrame')
   frame.setAttribute('aria-label','Enlarge '+title.toLowerCase()+' final screenshot')
   const still=put(frame,make('span','','labStill'))
   still.style.setProperty('--ratio',String(seat.width/seat.height))
   still.style.setProperty('--native',seat.width+'px')
   const img=put(still,make('img'))
   img.width=seat.width;img.height=seat.height
   img.alt=title+' browser · final screenshot'
   img.src='data:image/png;base64,'+seat.image
   const marker=put(still,make('span','','labTarget'))
   marker.setAttribute('aria-hidden','true')
   const controls=block(pane,'labTrace')
   controls.setAttribute('role','group')
   controls.setAttribute('aria-label',title+' recorded steps')
   const back=button(controls,'','‹',()=>select(j-1))
   const info=block(controls,'labStepInfo')
   info.setAttribute('role','status')
   info.setAttribute('aria-atomic','true')
   const next=button(controls,'','›',()=>select(j+1))
   back.setAttribute('aria-label',title+' previous step')
   next.setAttribute('aria-label',title+' next step')
   controls.onkeydown=e=>{
    if(e.altKey||e.metaKey||e.ctrlKey||e.shiftKey)return
    const index={ArrowLeft:j-1,ArrowRight:j+1,Home:0,End:rows.length-1}[e.key]
    if(Number.isInteger(index)){e.preventDefault();select(index)}
   }
   function select(index){
    if(enabled&&rows[index]){j=index;refresh()}
   }
   function showBounds(){
    const scroll=still.closest('.labActual .labZoom')
    if(!scroll||marker.hidden)return
    // Scroll the enlarged image only. Do not move keyboard focus, the other
    // browser or the report, even for a target at the edge of the viewport.
    const [x,y,w,h]=rows[j].box
    if(x<scroll.scrollLeft||x+w>scroll.scrollLeft+scroll.clientWidth)
     scroll.scrollLeft=Math.max(0,x+(w-scroll.clientWidth)/2)
    if(y<scroll.scrollTop||y+h>scroll.scrollTop+scroll.clientHeight)
     scroll.scrollTop=Math.max(0,y+(h-scroll.clientHeight)/2)
   }
   function refresh(){
    const row=rows[j]
    controls.hidden=!enabled
    marker.hidden=!enabled||!row?.box
    if(!enabled)return
    back.setAttribute('aria-disabled',String(j===0))
    next.setAttribute('aria-disabled',String(j>=rows.length-1))
    if(!row){info.textContent='No recorded steps';return}
    const op=(j+1)+' / '+rows.length+' · '+labels[row.op]+' #'+row.id
    const status=row.ok?'Passed':'Failed'
    info.replaceChildren(make('b',op),make('small',status+' · '+(row.box?'Bounds '+row.box.join(', ')+' px':'No recorded bounds')))
    if(!row.box)return
    const [x,y,w,h]=row.box
    Object.assign(marker.style,{left:x/seat.width*100+'%',top:y/seat.height*100+'%',
     width:w/seat.width*100+'%',height:h/seat.height*100+'%'})
    showBounds()
   }
   views.push(refresh);refresh()
  }
 }
 function showReport(result,source){
  const card=block(report,'labCard')
  const failed=result.seats.filter(s=>s.code!=='pass')
  const name=failed.length===1?(failed[0].slot?'Mobile':'Desktop')+' · '+failures[failed[0].code]:'Both browsers failed'
  const top=block(card,'labRow'),heading=put(top,make('h2',result.passed?'Both browsers passed':name))
  heading.className=result.passed?'labGood':'labIssue'
  heading.tabIndex=-1
  const receipt=evidence('Browser checks',result.anchor)
  button(top,'','Test receipt',()=>openReceipt(receipt))
  window.labReplay?.(top,result)
  if(result.passed){
   const save=button(top,'labExport','Save project…',()=>{
    if(saved)return reveal(saved.folder)
    if(waiting||busy||result!==reportData||JSON.stringify(source)!==JSON.stringify(draft()))return
    perform('Saving app',[],async w=>{
     const done=await invoke('lab_export',{run:result.anchor.run})
     if(stale(w))return
     require(anchor(done?.anchor)&&done.anchor.count===5&&done.anchor.run===result.export_run&&follows(done.anchor,result.anchor)&&
      done.folder==='lab-'+done.anchor.run&&JSON.stringify(done.files)===JSON.stringify(Object.values(files)))
     saved=done
     save.textContent='Open project ↗'
     const pin=evidence('Saved project',done.anchor)
     proofRow(pins,'Export',{anchor:external(done.anchor)})
     button(top,'','Save receipt',()=>openReceipt(pin))
     say('Saved a new project folder. Review the source before opening it.')
    })
   },'primary')
   save.dataset.current='true'
  }else{
   const repair=button(top,'labRepair','Propose repair',()=>{
    if(result!==reportData||waiting||busy)return
    if(!local(selected)){choose.click();return}
    propose()
   },failed.some(s=>fixes[s.code][0]!=='js')?'':'primary')
   repair.dataset.current='true'
  }
  if(result.passed)put(card,make('p','These checks cover the listed interactions only. Save creates a new folder after Windows approval.'))
  else failureHelp(card,result,source,failed)
  const inspect=targetInspector(card,result.seats),pair=block(card,'labPair')
  for(const [i,seat] of result.seats.entries()){
   const title=i?'Mobile':'Desktop',pane=block(pair,'labSeat')
   const bar=block(pane,'labRow')
   bar.append(make('b',title),make('small',seat.width+' × '+seat.height),make('small',seat.elapsed_ms+' ms'))
   inspect(pane,seat,title)
   const ok=seat.code==='pass'
   const state=(seat.step===null?'':'Step '+(seat.step+1)+' · ')+(ok?'Passed':failures[seat.code])
   pane.append(make('b',state,ok?'labGood':'labIssue'))
   const detail=put(pane,make('details'))
   detail.append(make('summary',seat.results.length+' of '+source.steps.length+' steps attempted'))
   for(const [j,r] of seat.results.entries()){
    const s=source.steps[j]
    const item=block(detail,'labOutcome')
    item.append(make('span',(j+1)+' · '+labels[s.op]+' #'+s.id+(s.op==='click'?'':' · '+JSON.stringify(s.text))),make('b',r.ok?'Passed':'Failed',r.ok?'labGood':'labIssue'))
    if(r.box)item.append(make('small','Bounds in pixels · '+r.box.join(', ')))
    if(r.actual_hash)item.append(make('code','Readback SHA-256 · '+r.actual_hash))
   }
  }
  const pins=put(card,make('details','','labPins'))
  proofGroup(pins,'Verification pins',result.anchor)
  if(result.passed)pins.append(make('p','Reserved folder · lab-'+result.export_run))
  if(result.parent)pins.append(make('p','Keep the failed test pin '+result.parent.slice(0,10)+' from history to check this repair.'))
  if(generated)proofRow(pins,'Generation',generated)
  else pins.append(make('p','Manual or edited source. Review this version independently. No generation pin applies.'))
  proofRow(pins,'Test',{anchor:external(result.anchor),plan_hash:result.plan_hash,draft_hash:result.draft_hash,policy:result.policy})
  const snap=put(card,make('details'))
  snap.append(make('summary','Tested version · '+result.draft_hash.slice(0,12)),
   make('p','Screenshots are untrusted page content. The app never executes this preview.'),
   make('pre','Plan SHA-256 · '+result.plan_hash+'\nDraft SHA-256 · '+result.draft_hash+'\n'+JSON.stringify(source,null,2)))
 }
 window.buildLab={sync,reset,open,dirty}
 goal.oninput=edited
 reset()
})()
