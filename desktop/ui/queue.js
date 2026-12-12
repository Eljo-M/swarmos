// SPDX-License-Identifier: MIT
// A proposed ordering is not a permission. Each task hands off to a native
// preview or an existing review panel, never directly to an action endpoint.
'use strict'
{
 const routes={
  launch:['Open an app','App name',52,'Choose an installed app. Windows approval covers only the launch request.'],
  control:['Inspect a window','App name',52,'Choose a visible window and a supported control on this PC. Approve one action at a time.'],
  calculator:['Calculator','Expression',25,'Review two whole numbers with +, − or × in Windows Calculator.'],
  notepad:['Notepad','Draft text',500,'Review the unsaved draft and a separate verified copy before opening Notepad.'],
  office:['Word or Excel','App',5,'Choose a brief for Word or reviewed CSV figures for Excel. Only new files can be created.'],
  files:['Work files','Brief for Work',240,'Edit the plan and choose a model in Work before creating files.'],
  approval:['Connected tool','Task in Work',240,'Configure a connection in Work. Choose a tool, supply arguments and check the exact destination.'],
  photos:['Pictures','Public topic',88,'Windows asks before sharing this subject with Wikimedia Commons and saving previews.'],
  research:['Research','Public topic',120,'Review a DOI abstract search in Crossref and OpenAlex. Full articles are excluded.'],
  research_export:['Research files','Requested output',240,'Use all abstracts from one accepted Research task. Save a local PDF, slide deck and workbook together.'],
  local:['Local search','Name to find',160,'Choose a folder to search by filename. No model or upload.'],
  unsupported:['Choose a tool','',0,'No matching action yet. Choose an available tool or leave the step out.']
 }
 const textOK=(s,max)=>typeof s==='string'&&Array.from(s).length<=max&&!/[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/.test(s)
 const validRecord=a=>a?.v===1&&Number.isSafeInteger(a.count)&&a.count>0&&typeof a.run==='string'&&/^[0-9a-f]{32}$/.test(a.run)&&
  receiptFields(a)
 const amount=(n,max)=>Number.isInteger(n)&&n>0&&n<=max
 const capacity=tool=>tool==='research'?60:tool==='photos'?12:1
 const validLink=(jobs,i)=>{
  const row=jobs[i]
  return row.tool!=='research_export'||row.subject===row.task&&Number.isInteger(row.after)&&
   row.after>=0&&row.after<i&&jobs[row.after]?.tool==='research'
 }
 function proposal(p,{goal,model,count}){
  if(!p||p.model!==model.label||p.goal!==goal||!validRecord(p.anchor)||p.anchor.count!==3||!Array.isArray(p.jobs)||
    p.jobs.length<2||p.jobs.length>6||!amount(p.workers,Math.min(count||4,p.jobs.length)))return false
  return p.jobs.every(({tool,subject,task,after,count},i)=>
   typeof tool==='string'&&Object.hasOwn(routes,tool)&&textOK(task,240)&&task.trim()&&goal.includes(task)&&
   textOK(subject,routes[tool][2])&&(!subject||task.includes(subject))&&amount(count,capacity(tool))&&
   validLink(p.jobs,i)&&(after===null||Number.isInteger(after)&&after>=0&&after<i))
 }
 const canonical=s=>s.replace(/\s+/g,'').replace(/×/g,'*').replace(/−/g,'-')
 const normalizeApp=s=>s.trim().replace(/[A-Z]/g,c=>c.toLowerCase()).replace(/^microsoft /,'')
 const activePlans=new Set()
 let handoff=null
 function release(){
  if(!handoff)return
  const previous=handoff
  handoff=null
  previous.strip.remove()
  if(previous.kind==='notepadResult')window.clearLinkedResult?.()
  previous.owner?.retire()
 }
 $('stop').addEventListener('click',()=>{
  if(handoff&&!handoff.owner?.record)release()
 })
 // No status scraping or global event attribution. Capture a result callback
 // only at a matching approval in this view, and retire it on navigation.
 function capture(kind,value){
  const h=handoff
  if(!h||current!==h.view||kind!==h.kind||!h.strip.isConnected||
    kind==='notepadResult'&&!h.linked())return
  const match=kind==='calculator'?canonical(h.value)===canonical(value):
    ['office','control'].includes(kind)?normalizeApp(h.value)===normalizeApp(value):h.value===value
  if(!match)return
  const stop=stopGeneration
  return (anchor,record,label,success,scope)=>{
   if(handoff!==h||current!==h.view||stop!==stopGeneration)return
   if(h.observe(anchor,record,label,success,scope)){
    h.strip.querySelector('small').textContent=label+(success?' · Review match in Chat':'')
    h.observe=()=>false
   }
  }
 }
 window.taskQueue={
  capture,hasPlans:()=>activePlans.size>0,
  sync(){for(const plan of activePlans)plan.sync()},
  reset(){release();activePlans.clear()}
 }
 const navigation=new MutationObserver(changes=>{
  if(handoff&&(current!==handoff.view||changes.some(change=>change.oldValue!==current)))release()
 })
 navigation.observe(document.body,{attributes:true,attributeFilter:['data-view'],attributeOldValue:true})
 function issue(tool,value,count){
  if(tool==='unsupported')return 'Choose a tool first.'
  if(!value||!textOK(value,routes[tool][2]))return 'Enter a short, single-line value.'
  if(['launch','control'].includes(tool)&&(!/^[\p{L}\p{N} +._-]+$/u.test(value)||/\.exe$|\.\./i.test(value)))
   return 'Use an app name without a path or command.'
  if(tool==='office'&&!/^(word|excel)$/i.test(value))return 'Choose Word or Excel.'
  if(tool==='research'&&!amount(count,60))return 'Choose 1–60 indexed abstracts.'
  if(tool==='calculator'&&!/^(?:0|[1-9]\d{0,5}) *[+*×−\-] *(?:0|[1-9]\d{0,5})$/.test(value))return 'Use two whole numbers with up to six digits each.'
  if(tool==='photos'){
   if(!amount(count,12))return 'Choose 1–12 pictures.'
   const parsed=window.taskIntent.parse('Find '+count+' pictures of '+value)
   if(parsed?.kind!=='gallery'||parsed.query!==value||parsed.count!==count)return 'Enter a short public topic without personal details or links.'
  }
  return ''
 }
 function addStrip(kind,value,observe,back,label){
  release()
  const strip=line('','queueStrip'),body=line('')
  body.append(make('b',label),make('small','Awaiting review · No other task starts automatically'))
  strip.append(body)
  addButton(strip,'Back to plan',()=>{if(!busy){release();tab('chat');back()}})
  $(current==='work'?'work':'installedMain').prepend(strip)
  navigation.takeRecords()
  handoff={strip,kind,value,observe,view:current}
 }
 function queue({goal,count},panel,p,note,outline=null){
  const card=make('section','','taskQueue'),head=line('','queueHeader'),title=line(''),list=line(''),foot=line('','queueFooter')
  const results=line('','queueResults'),participants=p?.workers||1
  // An ordered task can release a whole team of its own. The user's single
  // worker or slider setting still limits the team at that step.
  const photoWorkers=quantity=>amount(quantity,12)?Math.min(quantity,count===0?quantity:(amount(count,4)?count:1)):0
  const record=p?evidence('Task plan · '+p.model,p.anchor):null
  const entries=[],changed=make('small','Review the edits before starting another task. The proposal receipt covers the original plan.')
  let journal=null
  const label=make('h3','Task plan'),summary=make('small')
  title.append(label,summary,changed);head.append(title)
  card.setAttribute('aria-label','Task plan')
  if(record)addButton(head,'Plan receipt',()=>openReceipt(record))
  const journalLink=addButton(head,'Order receipt',()=>{if(journal)openReceipt(journal.receipt)})
  journalLink.hidden=true
  changed.hidden=true
  foot.append(make('p','Accept each result before reviewing dependent tasks. Linked steps can use a Calculator number in Notepad or an accepted collection in Research files.'))
  const add=addButton(foot,'Add task',()=>{if(!busy&&entries.length<6){edit();row();sync()}})
  // A single, plan-local navigator follows the user into a long review.
  // It can only reveal the requested row, never dispatch or approve it.
  const group=line('','queueGroup'),rail=line('','queueRail'),totals=make('span'),jump=make('select')
  rail.setAttribute('role','group');rail.setAttribute('aria-label','Task navigation')
  totals.setAttribute('role','status');totals.setAttribute('aria-atomic','true')
  jump.setAttribute('aria-label','Jump to a task')
  jump.add(new Option('Jump to…',''));jump.options[0].disabled=true
  jump.onchange=()=>{
   const row=entries[Number(jump.value)]
   if(jump.value!==''&&row&&!busy&&activePlans.has(plan))row.back()
   jump.value=''
  }
  rail.append(totals,jump)
  let target=null
  const focus=addButton(rail,'',()=>{if(!busy&&activePlans.has(plan))target?.back()})
  card.append(list,foot);group.append(head,rail,card,results);panel.node.append(group)
  function edit(){
   if(handoff?.kind==='notepadResult')release()
   changed.hidden=!p
  }
  const plan={sync}
  activePlans.add(plan)
  const snapshot=()=>entries.map(r=>r.snapshot())
  // Record only on review. No background IPC on edits or on opening a card.
  // A changed revision retires unmatched observations. Require the operator
  // to decide on each outstanding observation first, without re-running it.
  async function seal(row,feedback){
   const jobs=snapshot(),data=JSON.stringify(jobs)
   if(data===journal?.data)return true
   if(entries.some(e=>e.pending)){
    feedback.textContent='Decide on the previous results before reviewing a changed plan.'
    return false
   }
   const source=p?.anchor.run??null,previous=journal?.run??null
   const request={jobs,source,previous}
   const stop=stopGeneration
   let linked=false
   await action('Checking plan',async()=>{
    try{
     const reply=await invoke('queue_revision',request)
     const accepted=entries.flatMap((r,i)=>r.verified?[i]:[])
     const signer=journal?.key??p?.anchor.public_key
     if(!activePlans.has(plan)||!card.isConnected||!validRecord(reply?.anchor)||reply.anchor.count!==1||
       signer&&reply.anchor.public_key!==signer||reply.anchor.run===source||
       reply.source!==source||reply.anchor.run===previous||!Array.isArray(reply.accepted)||
       JSON.stringify([...reply.accepted].sort((a,b)=>a-b))!==JSON.stringify(accepted))return
     const receipt=evidence('Task plan · Reviewed order',reply.anchor)
     journal={run:reply.anchor.run,key:reply.anchor.public_key,data,receipt}
     journalLink.hidden=false
     linked=current==='chat'&&stop===stopGeneration&&JSON.stringify(snapshot())===data
    }catch{/* Do not treat an unavailable journal as authorization. */}
   })
   if(!activePlans.has(plan)||!card.isConnected||current!=='chat'||stop!==stopGeneration||
     JSON.stringify(snapshot())!==data||row.skip||row.record)return false
   if(linked)return true
   if(row.snapshot().tool==='research_export'){
    feedback.textContent='Cannot verify the accepted collection. Check the linked Research task and try again.'
    return false
   }
   if(row.snapshot().input){
    feedback.textContent='The Calculator result could not be linked. Review the previous task and try again.'
    return false
   }
   if(!confirm('This plan could not be linked to receipts. Continue to the regular review without task credit? No dependent task can be released.'))return false
   feedback.textContent='Separate review only. No result can be linked to this task.'
   return 'manual'
  }
  function sync(){
   const lock=!!busy||scanning
   add.disabled=lock||entries.length>=6
   add.hidden=entries.length>=6
   for(const r of entries)r.sync(lock)
   const count=phase=>entries.filter(r=>r.phase===phase).length
   const bits=[count('accepted')+' of '+entries.length+' accepted']
   if(count('match'))bits.push(count('match')+' to check')
   if(count('held'))bits.push(count('held')+' waiting')
   if(count('skipped'))bits.push(count('skipped')+' skipped')
   if(totals.textContent!==bits.join(' · '))totals.textContent=bits.join(' · ')
   const next=['match','inspect','approval','ready','setup','held','skipped'].find(count)
   target=entries.find(r=>r.phase===next)
   focus.hidden=!target
   if(target){
    const i=entries.indexOf(target)+1
    focus.textContent=({match:'Check result ',inspect:'Inspect result ',approval:'View review ',ready:'Review task ',setup:'Set up task ',held:'See blocker ',skipped:'View task '})[next]+i
    focus.title='Show task '+i+'. No action starts.'
   }
   jump.disabled=focus.disabled=lock
   summary.textContent=(p?modelTitle({label:p.model})+' suggested '+participants+' worker'+(participants===1?'':'s'):'Manual setup')+
    ' · Review one action at a time'
   panel.status.textContent=note||''
   panel.status.hidden=!note
  }
  function row(initial){
   const i=entries.length,n=i+1
   const block=make('details','','queueLine'),bar=make('summary'),caption=make('span','','queueTitle')
   const destination=new Option('',String(i))
   jump.add(destination);jump.value=''
   const title=make('b'),detail=make('small'),state=make('span','','queueState')
   caption.append(title,detail);bar.append(make('span',String(n),'queueIndex'),caption,state)
   const form=line('','queueSettings'),grid=line('','queueGrid'),hint=make('p'),actions=line('','queueActions')
   const type=make('select'),after=make('select'),subject=make('input'),qty=make('input')
   const field=(name,node,parent)=>{
    const wrap=make('label'),tag=make('span',name)
    wrap.append(tag,node);parent.append(wrap)
    return wrap
   }
   field('Tool',type,grid);field('Start',after,grid);form.append(grid)
   for(const [key,[name]] of Object.entries(routes))type.add(new Option(name,key))
   after.add(new Option('Independent',''))
   for(let k=0;k<i;k++)after.add(new Option('After task '+(k+1),String(k)))
   type.value=initial?.tool||'unsupported';after.value=initial?.after??''
   type.setAttribute('aria-label','Tool for task '+n)
   after.setAttribute('aria-label','Start for task '+n)
   const body=field('',subject,form),size=field('Pictures',qty,form)
   subject.autocomplete='off';subject.spellcheck=false
   qty.type='number';qty.min=1;qty.max=12;qty.value=initial?.count||1
   const slot=()=>after.value===''?null:Number(after.value)
   const researchParent=()=>slot()!==null&&entries[slot()]?.snapshot().tool==='research'
   const allows=()=>slot()===null||entries[slot()].verified
   // Only the operator can request a result link. A model plan never sets it.
   const transfer=make('label','','queueTransfer'),link=make('input'),sourceName=make('span')
   link.type='checkbox';link.checked=false
   transfer.append(link,sourceName);form.append(transfer)
   const calculator=()=>type.value==='notepad'&&slot()!==null&&entries[slot()]?.snapshot().tool==='calculator'
   const linked=()=>calculator()&&allows()&&link.checked
   const exact=initial?.task&&goal.includes(initial.task)?initial.task:''
   subject.value=['files','approval'].includes(type.value)?exact:initial?.subject||''
   const feedback=make('small','','queueWarning'),observed=line('','queueObserved')
   const question=initial?make('p',initial.task,'queueOriginal'):null
   if(question)form.prepend(question)
   observed.hidden=true
   feedback.setAttribute('role','status')
   actions.append(feedback)
   const review=addButton(actions,'Review',run,'primary')
   const receipt=addButton(actions,'Receipt',()=>openReceipt(r.record))
   const skip=addButton(actions,'Skip',()=>{
    if(busy||r.record)return
    discard();r.skip=!r.skip;edit();sync()
   })
   const show=addButton(actions,'View result',()=>module.scrollIntoView({block:'start'}))
   form.append(hint,observed,actions);block.append(bar,form);list.append(block)
   const module=line('','queueModule')
   results.append(module)
   const r={verified:false,pending:false,record:null,skip:false,label:'',sync:refresh,back,
    retire(){if(!r.record&&localReview){localReview=false;feedback.textContent='Review closed. Check for previous effects before retrying.';sync()}},
    snapshot:()=>r.skip?{tool:'unsupported',subject:'',count:1,after:null}:linked()?
     {tool:'notepad',subject:'',count:1,after:slot(),input:'calculator_result'}:
     {tool:type.value,subject:value(),count:capacity(type.value)>1?qty.valueAsNumber:1,after:slot()}}
   entries.push(r)
   let generation=0,localReview=false,reviewStamp=null,researchReview=null
   const value=()=>type.value==='notepad'?subject.value:subject.value.trim()
   function refresh(lock){
    if(!r.record&&researchReview&&!researchReview()){
     discard()
     feedback.textContent=type.value==='research_export'?'The plan changed. Review the accepted collection again.':'The plan changed. Review this search again before collecting sources.'
    }
    if(localReview&&!r.record&&reviewStamp!==stopGeneration){
     localReview=false
     feedback.textContent='Review interrupted. Check for partial results before trying again.'
    }
    const key=type.value,[name,term,max,description]=routes[key]
    const target=qty.valueAsNumber
    const requested=key==='research'&&amount(target,60)?' · '+target+' abstract'+(target===1?'':'s'):''
    title.textContent=name+requested
    qty.max=capacity(key)
    size.firstChild.textContent=key==='research'?'Abstract target':'Pictures'
    if(!calculator()||!allows())link.checked=false
    transfer.hidden=!calculator()||!!r.record
    link.disabled=lock||r.skip||!allows()||!!r.record
    sourceName.textContent=calculator()?'Use the checked number from Calculator task '+(slot()+1)+(allows()?'':' after you accept it'):''
    const binding=linked()?'Calculator result from task '+(slot()+1):''
    if(question)question.textContent=(binding?'Original request · ':'')+initial.task
    detail.textContent=binding||(type.value===initial?.tool&&value()===(initial.subject||exact)&&
     (capacity(key)===1||target===initial.count)?initial.task:value()||initial?.task||'Select an action')
    detail.title=initial?.task||detail.textContent
    body.firstChild.textContent=term
    subject.maxLength=max||1
    hint.textContent=linked()?'Review only the accepted number in Notepad. Windows asks before opening it. This link is single-use and expires after two minutes.':description
    if(key==='photos'){
     const number=photoWorkers(qty.valueAsNumber)
     if(number)hint.textContent=number+' image worker'+(number===1?'':'s')+' for this step. '+description
    }
    const waiting=!allows()
    grid.hidden=hint.hidden=!!r.record
    body.hidden=!!r.record||!term||linked()
    size.hidden=!!r.record||capacity(key)===1
    state.textContent=r.label||(r.skip?'Skipped':waiting?'After '+(slot()+1):
      localReview?'Awaiting approval':key==='unsupported'?'Set up':key==='approval'?'Configure':'Review')
    state.classList.toggle('wait',waiting||r.skip)
    r.phase=r.verified?'accepted':r.pending?'match':r.record?'inspect':r.skip?'skipped':
     waiting?'held':localReview?'approval':key==='unsupported'||key==='approval'?'setup':'ready'
    block.dataset.phase=r.phase
    destination.textContent=n+' · '+name+' · '+state.textContent
    for(const el of [type,after,subject,qty])el.disabled=lock||r.skip||!!r.record
    after.disabled||=!i
    review.disabled=lock||waiting||key==='unsupported'
    if(key==='research_export'&&!researchParent()){
     hint.textContent='Set Start to an earlier Research task. You must accept its complete collection before exporting.'
     review.disabled=true
    }
    review.hidden=!!r.record||r.skip
    review.textContent=linked()?'Review linked number':localReview&&module.childElementCount?'Continue review':
      key==='approval'?'Configure tool':key==='photos'?'Review in Windows…':'Review'
    skip.hidden=!!r.record
    skip.textContent=r.skip?'Restore':'Skip'
    receipt.hidden=!r.record
    show.hidden=!r.record||!module.childElementCount
    if(waiting&&!r.record&&!r.skip)feedback.textContent='Waiting for a confirmed result from task '+(slot()+1)+'.'
    else if(feedback.textContent.startsWith('Waiting for a confirmed result'))feedback.textContent=''
   }
   function discard(){
    generation++;localReview=false;researchReview=null;r.collection=null;module.replaceChildren();feedback.textContent=''
    if(handoff?.owner===r)release()
   }
   for(const field of [subject,qty,after,type,link])field.oninput=()=>{
    if(busy||r.record)return
    if(field===type||field===after)link.checked=false
    discard();edit()
    if(field===type){subject.value='';qty.value=type.value==='research'?30:1}
    sync()
   }
   function back(){
    block.open=true
    const target=r.record?observed:bar
    if(r.record)target.tabIndex=-1
    target.focus({preventScroll:true})
    target.scrollIntoView({block:'start'})
   }
   async function run(){
    if(busy||scanning||r.record||r.skip||!allows()||!activePlans.has(plan)||!card.isConnected)return
    if(localReview&&module.childElementCount){module.scrollIntoView({block:'start'});return}
    const key=type.value,transfer=linked(),v=transfer?'Calculator result from task '+(slot()+1):value()
    if(key==='research_export'&&!researchParent())return
    const number=qty.valueAsNumber,warning=issue(key,v,number)
    if(warning){
     feedback.textContent=warning
     if(capacity(key)>1&&!amount(number,capacity(key)))qty.focus()
     else subject.focus()
     return
    }
    discard();release()
    const sealed=await seal(r,feedback)
    if(!sealed||busy||scanning||!allows())return
    const version=generation,stop=stopGeneration,revision=journal?.run
    const observe=(anchor,proof,label,verified,scope='')=>{
     if(sealed!==true||journal?.run!==revision||generation!==version||stop!==stopGeneration||!activePlans.has(plan)||!card.isConnected||
        r.record||!validRecord(anchor)||anchor.public_key!==journal?.key||
        !proof?.isConnected||!$('chatProof').contains(proof))return false
     r.record=proof;r.label=label;r.observedRun=anchor.run
     const accept=(verified==='review'||verified===true)&&typeof scope==='string'&&scope.trim().length>0
     r.pending=accept
     observed.hidden=false
     const requested=routes[key][0]+' · '+v+(key==='research'?' · '+number+' requested':'')
     observed.replaceChildren(make('b',label))
     if(typeof scope!=='string'||scope.split('\n',1)[0]!==requested)observed.append(make('p',requested,'queueOriginal'))
     if(scope)observed.append(make('pre',scope))
     const digest=make('details')
     digest.append(make('summary','Receipt digest'),make('pre',anchor.final_hash))
     observed.append(digest)
     feedback.textContent=entries.some(job=>job.snapshot().after===i)?'Dependent tasks are on hold.':''
     if(accept){
      r.label='Check match'
      const guidance=make('p','Check the outcome against this task. Windows will ask before recording acceptance. No other task starts automatically.')
      observed.append(guidance)
      const match=line('','queueActions')
      const fresh=()=>activePlans.has(plan)&&card.isConnected&&r.record===proof&&r.pending&&
       generation===version&&match.isConnected&&allows()&&journal?.run===revision&&
       JSON.stringify(r.snapshot())===JSON.stringify(JSON.parse(journal.data)[i])
      addButton(match,'Accept result for task '+n,async()=>{
       if(busy||!fresh())return
       const pendingStop=stopGeneration
       await action('Checking plan',async()=>{
        try{
         const reply=await invoke('queue_accept',{revision,slot:i,evidence:anchor.run})
         if(!fresh()||pendingStop!==stopGeneration||current!=='chat'||!validRecord(reply?.anchor)||
            reply.anchor.count!==1||reply.anchor.public_key!==journal.key||
            reply.revision!==revision||reply.evidence!==anchor.run||reply.slot!==i||
            [revision,anchor.run].includes(reply.anchor.run))throw Error()
         const confirmation=evidence('Task '+n+' · Accepted by you',reply.anchor)
         r.verified=true;r.pending=false;r.label='Accepted by you';r.acceptedRun=reply.anchor.run
         guidance.textContent='Accepted by you. Each remaining task needs its own review.'
         feedback.textContent='';match.remove()
         addButton(observed,'Acceptance receipt',()=>openReceipt(confirmation))
         sync()
        }catch{
         feedback.textContent='Acceptance was not confirmed. Check the result and the exact task. Dependent tasks remain on hold.'
        }
       })
      },'primary')
      addButton(match,'Doesn’t match',()=>{
       if(busy||!fresh())return
       r.record=null;r.label='';r.verified=false;r.pending=false
       observed.replaceChildren();observed.hidden=true
       discard();feedback.textContent='Receipt kept separately. Check the app before requesting another action.'
       sync()
      })
      observed.append(match)
     }else{
      addButton(observed,'Return to review',()=>{
       if(busy||r.verified)return
       r.record=null;r.label='';observed.replaceChildren();observed.hidden=true
       discard();feedback.textContent='Check previous effects before retrying.';sync()
      })
     }
     sync();return true
    }
    const go=()=>{localReview=true;reviewStamp=stop;sync()}
    if(transfer){
     const source=slot(),previous=entries[source]
     const fresh=()=>sealed===true&&revision===journal?.run&&stop===stopGeneration&&version===generation&&
      !r.record&&!r.skip&&activePlans.has(plan)&&card.isConnected&&linked()&&source===slot()&&
      JSON.stringify(snapshot())===journal.data
     if(!fresh())return
     let ticket
     await action('Checking plan',async()=>{
      try{
       const t=await invoke('queue_result',{revision,source,slot:i})
       const now=Date.now()
       if(!fresh()||current!=='chat'||!validRecord(t?.anchor)||t.anchor.count!==1||
          t.anchor.public_key!==journal.key||t.revision!==revision||t.source!==source||t.slot!==i||
          !previous.observedRun||!previous.acceptedRun||t.evidence!==previous.observedRun||
          t.acceptance!==previous.acceptedRun||[revision,t.evidence,t.acceptance].includes(t.anchor.run)||
          typeof t.text!=='string'||!/^(?:0|[1-9]\d{0,11}|-[1-9]\d{0,5})$/.test(t.text)||
          !Number.isSafeInteger(t.expires_utc_ms)||t.expires_utc_ms<=now||t.expires_utc_ms>now+120000)return
       ticket=t
      }catch{/* No number or fallback text is released on refusal. */}
     })
     if(!fresh()||current!=='chat')return
     if(!ticket||ticket.expires_utc_ms<=Date.now()){
      feedback.textContent='Cannot verify the Calculator link. Check the accepted task and request a fresh review.'
      return
     }
     evidence('Task '+n+' · Calculator result link',ticket.anchor)
     if(window.openNotepad({result:ticket})!==true){
      feedback.textContent='Notepad review did not open. Request a fresh link to try again.'
      return
     }
     go()
     addStrip('notepadResult',ticket.anchor.run,observe,back,'Task '+n+' · Notepad · '+v)
     handoff.linked=fresh;handoff.owner=r
     return
    }
    if(['notepad','control','calculator','office','files','approval'].includes(key)){
     if(key==='notepad'){
      window.openNotepad({text:v})
      if($('notepadText').value!==v)return
     }else if(key==='control')window.openAccess({query:v})
     else if(key==='calculator'){
      if($('expr').value.trim()&&canonical($('expr').value)!==canonical(v)&&!confirm('Replace the current Calculator expression?'))return
      tab('pc');$('expr').value=v;$('expr').focus()
     }else if(key==='office')window.openOffice('manual')
     else if(!window.stageQueueWork?.(v,key==='approval')){
      feedback.textContent='Your existing Work plan is unchanged. Review it in Work first.'
      return
     }
     go()
     addStrip(key,v,observe,back,'Task '+n+' · '+routes[key][0]+' · '+v)
     handoff.owner=r
     return
    }
    const node=line(''),status=line('','status'),work=line('')
    const child={node,status,work,observe:(subject,...args)=>subject===v&&observe(...args)}
    node.append(status,work);module.append(node)
    addButton(module,'Back to plan',back)
    go()
    if(key==='research'){
     // Review only this task's exact collection. Edits belong in the plan
     // and must produce a new revision before another research request.
     const currentTask=()=>generation===version&&activePlans.has(plan)&&card.isConnected&&
       !r.record&&!r.skip&&allows()&&stop===stopGeneration&&journal?.run===revision&&
       value()===v&&qty.valueAsNumber===number&&
       (sealed==='manual'||JSON.stringify(snapshot())===journal?.data)
     researchReview=child.researchReady=currentTask
     child.observe=(subject,anchor,record,label,complete,scope,actual)=>{
      if(!currentTask()||subject!==v||actual?.requested!==number||anchor?.count!==5||
         !Number.isInteger(actual.abstracts)||actual.abstracts<0||actual.abstracts>number||
         complete!==(actual.abstracts===number))return false
      const observed=observe(anchor,record,label,complete,scope)
      if(observed&&complete&&actual.collection?.run===anchor.run&&actual.collection.anchor===anchor)
       r.collection=actual.collection
      return observed
     }
     window.prepareResearch({query:v,count:number},child)
    }
    else if(key==='research_export'){
     const source=slot(),parent=entries[source],collection=parent?.collection
     const active=()=>sealed===true&&revision===journal?.run&&version===generation&&stop===stopGeneration&&
      activePlans.has(plan)&&card.isConnected&&!r.record&&!r.skip&&source===slot()&&researchParent()&&
      parent.verified&&parent.acceptedRun&&collection&&collection===parent.collection&&
      collection.run===parent.observedRun&&collection.complete&&collection.abstracts===parent.snapshot().count&&
      collection.sources.length===collection.abstracts&&JSON.stringify(snapshot())===journal.data
     if(!active()||typeof window.attachResearchActions!=='function'){
      discard();feedback.textContent='The complete accepted source collection is unavailable. Check the research task.';sync();return
     }
     researchReview=active
     const label='Task '+(source+1)+' · '+collection.query+' · '+collection.abstracts+' accepted abstracts'
     node.append(make('b',label),make('p','Review the full collection for Study.pdf, Briefing.pptx and Evidence.xlsx. No new search.'))
     window.attachResearchActions(node,collection,()=>[],{binding:{revision,slot:i},active,
      observe:(result,proof)=>{
       if(!active()||result.source_run!==collection.run||result.anchor?.count!==11)return false
       return observe(result.anchor,proof,'Research files saved',true,label+'\n'+result.files.map(f=>f.name).join(' · '))
      }})
    }
    else if(key==='local')window.prepareLocalSearch({query:v},child)
    else if(key==='launch')await action('Looking up apps',()=>window.runLauncher({query:v},child))
    else if(key==='photos'){
     await action('Finding pictures',()=>window.runGallery({query:v,count:number,workers:photoWorkers(number)},child))
     if(!r.record){localReview=false;sync()}
    }
   }
   block.open=!initial
   if(!initial)type.focus()
  }
  if(p||outline)for(const item of p?.jobs||outline)row(item)
  else{row();row();list.children[1].open=false}
  sync()
  if(current==='chat')card.scrollIntoView({block:'nearest'})
 }
 window.prepareQueue=async(request,panel)=>{
  const {goal,model,count}=request
  const stop=stopGeneration
  let approved=null,outline=null,reason=''
  panel.status.textContent='Preparing a task plan…'
  if(model)await action('Planning work',async()=>{
   try{
    const value=await invoke('queue_plan',{goal,model:model.id,count})
    if(stop!==stopGeneration||model.id!==selected?.id)return
    if(proposal(value,request))approved=value
    else if(value?.goal===goal&&!value.anchor&&textOK(value.notice,140)&&Array.isArray(value.outline)&&
      value.outline.length>=2&&value.outline.length<=6&&value.outline.every((item,i)=>
       item&&Object.hasOwn(routes,item.tool)&&textOK(item.task,240)&&item.task.trim()&&goal.includes(item.task)&&
       textOK(item.subject,routes[item.tool][2])&&item.task.includes(item.subject)&&amount(item.count,capacity(item.tool))&&
       validLink(value.outline,i)&&(item.after===null||i>0&&item.after===i-1))){
      outline=value.outline
      reason=value.notice+' Check the steps taken from your message. No app has run.'
    }else reason='The proposed order could not be verified. Choose tools manually.'
   }catch(e){
    // Never display backend error text, which can include a path or remote response.
    const s=String(e)
    if(/another operation/i.test(s))reason='Another operation is running. Wait for it to finish or arrange tasks manually.'
    else if(/two to six|240 characters|quotation mark/i.test(s))reason='Use two to six short, separate actions. Put literal text in quotes.'
    else if(/paths, links|credentials/i.test(s))reason='Choose paths, links and private details in the review step.'
    else reason='The model could not build a plan. Choose tools manually. Nothing has run.'
   }
  })
  if(!panel.node.isConnected)return
  if(stop!==stopGeneration||model&&model.id!==selected?.id){
   panel.status.textContent='Planning stopped. Nothing was opened.'
   return
  }
  queue(request,panel,approved,approved?'':reason||'Choose a tool for each task. Nothing has run.',outline)
 }
}
