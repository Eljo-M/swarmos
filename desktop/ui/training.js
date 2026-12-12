// SPDX-License-Identifier: MIT
// Local, operator-initiated planner dataset review. Native code owns source
// verification, privacy checks, the one-shot consent dialog and all file IO.
'use strict'
;(()=>{
 const dlg=$('trainingCenter')
 const names={report:'Report',mail:'Mail draft',page:'Page',checklist:'Checklist',table:'Table',inspect:'Inspect',edit:'Edit copy'}
 const id=s=>typeof s==='string'&&/^[0-9a-f]{32}$/.test(s)
 const digest=s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
 const len=s=>Array.from(s).length
 const bounded=(s,max)=>typeof s==='string'&&s.length<=2*max&&len(s)>=3&&len(s)<=max&&!/[\p{Cc}\p{Cf}]/u.test(s)
 const limit=c=>c.schema==='editorial'?74:150
 const family=c=>[...new Set(c.jobs.map(j=>j.tool))].sort().join(' ')
 const fingerprint=a=>[a.run,a.v,a.count,a.public_key,a.nonce,a.final_hash].join('.')
 const count=(train,holdout)=>train+' training · '+holdout+' holdout'
 function eligible(c){
  if(c?.flagged_outputs!==undefined&&(!Number.isInteger(c.flagged_outputs)||c.flagged_outputs<0||
    !Array.isArray(c.jobs)||c.flagged_outputs>c.jobs.length))return false
  return id(c?.run)&&['editorial','constrained'].includes(c.schema)&&bounded(c.prompt,640)&&
   Array.isArray(c.jobs)&&c.jobs.length>=2&&c.jobs.length<=6&&
   c.jobs.every((j,i)=>j&&Object.hasOwn(names,j.tool)&&bounded(j.task,limit(c))&&
     typeof j.role==='string'&&/^[A-Za-z]{1,24}$/.test(j.role)&&
     (j.after===null||Number.isInteger(j.after)&&j.after>=0&&j.after<i))&&
   (c.schema==='constrained')===c.jobs.some(j=>['inspect','edit','table'].includes(j.tool))
 }
 function sameTarget(raw,c,tasks){
  if(typeof raw!=='string'||raw.length>8192)return false
  try{
   const doc=JSON.parse(raw)
   if(!Array.isArray(doc?.jobs)||Object.keys(doc).length!==1||JSON.stringify(doc)!==raw||doc.jobs.length!==c.jobs.length)return false
   return doc.jobs.every((job,i)=>{
    const step=c.jobs[i]
    return job&&Object.keys(job).length===4&&job.tool===step.tool&&job.role===step.role&&
     (c.schema==='editorial'?job.headline===tasks[i]&&job.uses===(step.after===null?0:step.after+1):
      job.task===tasks[i]&&job.after===step.after)
   })
  }catch{return false}
 }
 function validReview(p,chosen){
  const time=Date.now()
  return digest(p?.approval)&&typeof p.folder==='string'&&/^training-[a-f0-9]{32}$/.test(p.folder)&&
   Number.isSafeInteger(p.expires_utc_ms)&&p.expires_utc_ms>time&&p.expires_utc_ms<=time+601000&&
   Array.isArray(p.warnings)&&p.warnings.length>0&&p.warnings.length<=12&&p.warnings.every(w=>bounded(w,600))&&
   p.train===chosen.filter(d=>d.split==='train').length&&p.train>0&&p.holdout===chosen.length-p.train&&
   Array.isArray(p.rows)&&p.rows.length===chosen.length&&p.rows.every((r,i)=>{
    const {candidate:c,split,prompt,tasks}=chosen[i],m=r?.messages
    return r?.run===c.run&&r.split===split&&r.schema===c.schema&&
     r.edited===(prompt!==c.prompt||tasks.some((t,j)=>t!==c.jobs[j].task))&&
     Array.isArray(m)&&m.length===2&&m[0]?.role==='user'&&m[0].content===prompt&&
     m[1]?.role==='assistant'&&sameTarget(m[1].content,c,tasks)
   })
 }
 function validSummary(s,ref){
  return id(s?.run)&&s.folder==='training-'+s.run&&s.folder===ref.folder&&s.anchor?.run===s.run&&s.anchor.v===1&&
   s.train===ref.train&&s.holdout===ref.holdout&&s.anchor.count===(s.holdout?4:3)&&
   receiptFields(s.anchor)&&digest(s.hash)&&(s.holdout?digest(s.holdout_hash):s.holdout_hash===null)&&
   (!ref.anchor||s.hash===ref.hash&&s.holdout_hash===ref.holdout_hash&&fingerprint(s.anchor)===fingerprint(ref.anchor))
 }
 // training/projection.rs writes compact JSON with sorted message keys and
 // one LF per example. Bind the native summary to the exact approved text.
 async function fileHash(rows,split){
  const lines=rows.filter(r=>r.split===split).map(r=>{
   const messages=r.messages.map(({content,role})=>({content,role}))
   return JSON.stringify({messages})+'\n'
  })
  if(!lines.length)return null
  const bytes=new TextEncoder().encode(lines.join(''))
  return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),b=>b.toString(16).padStart(2,'0')).join('')
 }
 function publicEdit(s,max){
  return bounded(s,max)&&s===s.trim()&&!s.includes('  ')&&/\p{L}/u.test(s)&&
   !/[^\p{Alphabetic}0-9 ,.'’!?()\-]/u.test(s)&&!/\.\S|[0-9]{4}|[\u115f\u1160\u3164\uffa0]/.test(s)&&
   !/\b(?:passwords?|secrets?|tokens?|api key|private key|https?|www|ignore previous|system prompt)\b/i.test(s)
 }
 const node=(name,text='',css='')=>make(name,text,css)
 function btn(caption,fn,key,primary=false){
  const el=node('button',caption,primary?'primary':'')
  el.type='button';el.id=key
  el.onclick=()=>{if(!busy&&!flight&&dlg.open&&dlg.contains(el))fn()}
  return el
 }
 const head=node('div','','trHead'),heading=node('h2','Training center')
 heading.id='trainingHeading';heading.tabIndex=-1
 const dismiss=node('button','Close');dismiss.type='button';dismiss.id='trainingClose'
 head.append(heading,dismiss)
 const main=node('div','','trMain'),foot=node('div','','trFoot'),buttons=node('div','','trButtons')
 const state=node('div');state.id='trainingStatus';state.setAttribute('role','status')
 foot.append(state,buttons)
 dlg.append(head,main,foot)
 let epoch=0,flight=null,entries=[],pending=null,expiry=0,origin=null
 const saved=[]
 function status(text,error=false){state.textContent=text;state.classList.toggle('trIssue',error)}
 function frame(title,detail){
  main.replaceChildren(node('h3',title),node('p',detail))
  main.scrollTop=0;buttons.replaceChildren();status('')
  const titleEl=main.firstChild;titleEl.tabIndex=-1;titleEl.focus({preventScroll:true})
 }
 function clearPending(){
  clearTimeout(expiry);pending=null
 }
 function clear(){
  epoch++;entries=[];flight=null;clearPending()
  main.replaceChildren();buttons.replaceChildren();status('')
  main.inert=buttons.inert=false;dismiss.textContent='Close';dismiss.disabled=false
 }
 function close(){
  clear()
  if(dlg.open)dlg.close()
  if(origin?.isConnected&&!origin.hidden)origin.focus({preventScroll:true})
  origin=null
 }
 function friendly(err,kind){
  if(/^Use a public, generic description/.test(String(err)))return 'Remove names, numbers, links and sensitive information from your edits.'
  if(/^Keep related examples/.test(String(err)))return 'Remove duplicate prompts or plans. Keep matching tool sets together.'
  if(kind==='training_export')return 'Export unconfirmed. Check Saved files before retrying. A fresh review is required.'
  if(kind==='training_verify')return 'Could not verify the files and source records. Leave this dataset out of training.'
  return 'Could not check these examples. Review edits and use only intact, eligible Work runs.'
 }
 async function perform(cmd,args,progress,accept,recover,check){
  if(flight||busy||!dlg.open)return
  const task={epoch,stop:stopGeneration,stopping:false}
  flight=task
  main.inert=buttons.inert=true;dismiss.textContent='Stop';dismiss.disabled=false
  status(progress);dismiss.focus({preventScroll:true})
  const label=cmd==='training_export'?'Exporting dataset':cmd==='training_preview'?'Reviewing dataset':'Checking dataset'
  let data,failed=false,reason
  await action(label,async()=>{
   try{
    data=await invoke(cmd,args)
    if(check)await check(data)
   }catch(err){failed=true;reason=err}
  })
  if(task.epoch!==epoch||flight!==task||!dlg.open)return
  const stopped=task.stopping||task.stop!==stopGeneration
  flight=null;main.inert=buttons.inert=false;dismiss.textContent='Close';dismiss.disabled=false
  if(!failed&&!stopped){
   try{accept(data);return}catch{failed=true}
  }
  if(cmd==='training_preview')void invoke('training_cancel').catch(()=>{})
  recover()
  status(stopped?(cmd==='training_export'?'Stop requested. Files may exist. Check Saved files.':'Stopped. No result accepted.'):friendly(reason,cmd),true)
 }
 function stop(){
  if(!flight||flight.stopping)return
  flight.stopping=true;dismiss.disabled=true;status('Stop requested…')
  if(flight.stop===stopGeneration)$('stop').click()
 }
 function revoke(next){
  if(!pending){next();return}
  clearPending()
  perform('training_cancel',{},'Closing review…',next,next)
 }
 function leave(){
  if(flight){stop();return}
  revoke(close)
 }
 dismiss.onclick=leave
 dlg.oncancel=e=>{e.preventDefault();leave()}
 dlg.addEventListener('keydown',e=>{
  if(e.key==='Escape'&&!e.isComposing){
   e.preventDefault();e.stopImmediatePropagation()
   if(!e.repeat)leave()
  }
 })
 function go(view){
  close()
  if($('picker').open)$('picker').close()
  tab(view)
  $('workGoal').focus()
 }
 function recent(){
  if(!saved.length)return
  const history=node('details','','trRecent')
  history.append(node('summary','Saved datasets in this chat · '+saved.length))
  for(const item of saved){
   const d=item.done
   history.append(btn('Check '+d.run.slice(0,8)+' · '+count(d.train,d.holdout),()=>verify(item),'verify-'+d.run))
  }
  main.append(history)
 }
 function empty(error=false){
  frame(error?'Could not list examples':'Create your first planner example',
   'Export a small dataset for supervised fine-tuning (SFT) on this PC. This step does not run a model, start training or upload files.')
  const steps=node('ol')
  for(const text of [
   'In Work, choose a local GGUF and plan two to six tasks, such as a checklist and a report.',
   'Review the plan and complete it without servers, connected apps or external actions. Check the outputs yourself.',
   'Return here in the same chat. Only eligible runs with intact files and signed records appear.'
  ])steps.append(node('li',text))
  main.append(steps);recent()
  status(error?'Try checking again.':'No eligible examples yet.',error)
  buttons.append(btn('Check again',load,'trainingRefresh'),btn('Open Work',()=>go('work'),'trainingWork',true))
 }
 function load(){
  perform('training_candidates',{},'Checking signed Work runs…',items=>{
   if(!Array.isArray(items)||items.length>32||!items.every(eligible)||new Set(items.map(c=>c.run)).size!==items.length)throw Error()
   entries=items.map(candidate=>({candidate,split:'train',chosen:false,prompt:candidate.prompt,tasks:candidate.jobs.map(j=>j.task)}))
   if(entries.length)editor()
   else empty()
  },()=>empty(true))
 }
 function launch(e){
  if(busy||scanning||dlg.open)return
  origin=e.currentTarget;dlg.showModal();load()
 }
 $('trainingOpen').onclick=$('workTraining').onclick=launch
 function input(title,value,max,edit,long=false){
  const label=node('label',title,'trEdit'),field=node(long?'textarea':'input')
  field.value=value;field.spellcheck=false;field.autocomplete='off'
  if(long)field.rows=3
  field.maxLength=max*2
  field.oninput=()=>{
   edit(field.value)
   field.setAttribute('aria-invalid',String(field.value!==value&&!publicEdit(field.value,max)))
   update()
  }
  label.append(field)
  return label
 }
 function card(d,i){
  const c=d.candidate
  const item=node('section','','trItem'),head=node('div','','trRow')
  const choose=node('input');choose.type='checkbox';choose.checked=d.chosen
  const title=node('label','','trSelect')
  title.append(choose,node('b',c.jobs.map(j=>names[j.tool]).join(' + ')))
  const split=node('select')
  split.append(new Option('Training','train'),new Option('Holdout','holdout'))
  split.value=d.split;split.disabled=!d.chosen
  split.setAttribute('aria-label','Dataset for example '+(i+1))
  split.onchange=()=>{d.split=split.value;update()}
  choose.onchange=()=>{
   d.chosen=choose.checked;split.disabled=!d.chosen
   update()
  }
  head.append(title,split)
  if(c.flagged_outputs){
   const n=c.flagged_outputs
   head.append(node('small',n+(n===1?' source draft needs review.':' source drafts need review.')+
    ' Only the planner example below is included.','trHint'))
  }
  const detail=node('details')
  detail.append(node('summary','Review wording · '+c.run.slice(0,8)))
  detail.append(input('Request · up to 640 characters',d.prompt,640,v=>d.prompt=v,true))
  for(const [j,job] of c.jobs.entries()){
   const title=(j+1)+' · '+job.role+' / '+names[job.tool]+(job.after===null?'':' · after '+(job.after+1))+' · up to '+limit(c)
   detail.append(input(title,d.tasks[j],limit(c),v=>d.tasks[j]=v))
  }
  item.append(head,detail)
  return item
 }
 function issue(chosen){
  const families=new Map(),seen=new Set()
  for(const d of chosen){
   const c=d.candidate,key=family(c),i=entries.indexOf(d)+1
   if(families.has(key)&&families.get(key)!==d.split)return 'Matching sets of tools must stay together. Check example '+i+'.'
   families.set(key,d.split)
   if((d.prompt!==c.prompt&&!publicEdit(d.prompt,640))||d.tasks.some(t=>!publicEdit(t,limit(c))))
    return 'Check example '+i+'. Use short public text without links, private data or markup.'
   const plain=d.prompt.toLowerCase().replace(/[^\p{L}\p{N}]/gu,'')
   if(seen.has(plain))return 'Choose distinct requests. Example '+i+' repeats another.'
   seen.add(plain)
  }
  return ''
 }
 function update(){
  const chosen=entries.filter(e=>e.chosen)
  const train=chosen.filter(e=>e.split==='train').length
  const problem=issue(chosen)
  status(problem||(!train?'Choose at least one training example.':count(train,chosen.length-train)),!!problem)
  $('trainingPreview').disabled=!train||!!problem
 }
 function editor(){
  frame('Choose planner examples','Only task types and dependencies come from your signed Work runs. Generic wording replaces original requests, filenames and drafts.')
  main.append(node('p','Use public text you can share. Keep names, credentials and private details out of edits. Closing discards edits and selections.','trNote'))
  for(const [i,d] of entries.entries())main.append(card(d,i))
  main.append(node('p','Reserve unrelated examples as holdout to evaluate a planner later. Rows stay on this PC. No model runs or uploads.','trHint'))
  recent()
  buttons.append(btn('Preview dataset',preview,'trainingPreview',true))
  update()
 }
 function preview(){
  const chosen=entries.filter(d=>d.chosen)
  if(!chosen.some(d=>d.split==='train')||issue(chosen))return
  const examples=chosen.map(({candidate:c,prompt,tasks,split})=>({run:c.run,prompt,tasks:[...tasks],split}))
  let hashes
  perform('training_preview',{examples},'Checking wording and source files…',p=>{
   pending=p;review(p,hashes)
  },editor,async p=>{
   if(!validReview(p,chosen))throw Error()
   hashes=await Promise.all(['train','holdout'].map(split=>fileHash(p.rows,split)))
  })
 }
 function review(p,hashes){
  frame('Review the exact messages','Plain-text JSONL for local planner fine-tuning. Windows asks for one-time approval before writing files. No model will run.')
  const warnings=node('ul','','trWarnings')
  for(const w of p.warnings)warnings.append(node('li',w))
  main.append(warnings)
  for(const [i,r] of p.rows.entries()){
   const row=node('section','','trItem')
   row.append(node('h4','Example '+(i+1)+' · '+(r.split==='train'?'sft.jsonl':'holdout.jsonl')+(r.edited?' · Edited':'')))
   for(const m of r.messages)row.append(node('small',m.role==='user'?'User request':'Assistant plan'),node('pre',m.content))
   main.append(row)
  }
  main.append(node('small','New local folder'),node('code',p.folder),
   node('small','Review fingerprint · SHA-256'),node('code',p.approval))
  status(count(p.train,p.holdout)+' · Review expires in 10 minutes')
  const save=btn('Review in Windows…',()=>publish(p,hashes),'trainingExport',true)
  buttons.append(btn('Edit examples',()=>revoke(editor),'trainingEdit'),save)
  expiry=setTimeout(()=>{
   if(pending!==p||flight)return
   save.disabled=true;status('Review expired. Edit examples to review again.',true)
  },Math.max(0,p.expires_utc_ms-Date.now()))
 }
 function publish(p,hashes){
  if(!pending||p!==pending||Date.now()>=p.expires_utc_ms){status('Review expired. Edit examples and try again.',true);return}
  clearPending()
  perform('training_export',{approval:p.approval},'Waiting for Windows approval and local file checks…',done=>{
   if(!validSummary(done,p)||done.hash!==hashes[0]||done.holdout_hash!==hashes[1]||saved.some(x=>x.done.run===done.run))throw Error()
   const item={done,receipt:evidence('Planner dataset',done.anchor)}
   saved.unshift(item)
   summary(item)
  },editor)
 }
 function verify(item){
  perform('training_verify',{run:item.done.run},'Checking files and source signatures…',data=>{
   if(!validSummary(data,item.done))throw Error()
   summary(item,true)
  },()=>summary(item,false,true))
 }
 function summary(item,rechecked=false,failed=false){
  const d=item.done
  frame(failed?'Unable to verify dataset':rechecked?'Dataset rechecked':'Planner dataset exported',
   failed?'Do not use these files until verification succeeds.':'File hashes and signed source records checked. No upload or model training took place. Dataset quality remains untested.')
  const info=[]
  for(const [file,n,sha] of [['sft.jsonl',d.train,d.hash],['holdout.jsonl',d.holdout,d.holdout_hash]]){
   if(!n)continue
   const label=file+' · '+n+(n===1?' example':' examples')
   main.append(node('h4',label),node('code',sha));info.push(label+' · SHA-256 '+sha)
  }
  main.append(node('p',d.holdout?'Train only on sft.jsonl. Keep holdout.jsonl separate for evaluation.':'No holdout file. Add unrelated examples before comparing models.'))
  main.append(node('small','Local workspace folder'),node('code',d.folder))
  main.append(node('p','These links last until New chat. Saved files stay on disk.','trHint'))
  const controls=node('div','','trButtons')
  controls.append(btn('Receipt',()=>{
   close();if($('picker').open)$('picker').close()
   openReceipt(item.receipt)
  },'trainingReceipt'))
  if(!failed)controls.append(btn('Copy file details',async()=>{
   const at=epoch
   try{
    await navigator.clipboard.writeText(info.join('\n'))
    if(epoch===at&&dlg.open&&main.contains(controls))status('Filenames, counts and hashes copied.')
   }catch{if(epoch===at&&main.contains(controls))status('Select a hash above to copy it manually.')}
  },'trainingCopy'))
  main.append(controls)
  buttons.append(btn('Examples',load,'trainingAgain'),btn('Verify again',()=>verify(item),'trainingVerify'))
  if(!failed)buttons.append(btn('Open folder',()=>reveal(d.folder),'trainingReveal',true))
  status(count(d.train,d.holdout))
 }
 window.trainingUI={reset(){saved.length=0;if(dlg.open)close();else clear()}}
})()
