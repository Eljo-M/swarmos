// SPDX-License-Identifier: MIT
// Work plans are editable data. A separate backend preview authorizes one run.
// All source excerpts and generated output remain plain text in this view.
'use strict'
{
 const tools={
  report:['Markdown report','Writes a Markdown file.'],
  mail:['Email draft','Unsent EML draft. Review it in your mail app before sending.'],
  checklist:['Checklist','Creates a checklist. It does not perform the listed actions.'],
  page:['Offline web page','Writes an HTML file. Work shows a plain-text preview.'],
  table:['CSV summary','Creates a TSV from the reviewed WSL figures.'],
  inspect:['Inspect source','Examines your selected file locally. No content goes to the model.'],
  edit:['Edit a copy','Replaces one literal match in a new copy. Your original stays unchanged.'],
  mcp:['Connected app','Choose an approved connection, tool and arguments for this task.']
 }
 const local=job=>['inspect','edit','table','mcp'].includes(job.tool)
 function dependency(job,list){
  if(job.after==null)return 'Independent'
  const previous=list[job.after].tool
  const transfer=local(job)||['inspect','edit','mcp'].includes(previous)?'ordering only':
    previous==='table'?'receives numeric TSV':'receives draft'
  return 'After task '+(job.after+1)+' · '+transfer
 }
 const uses=tool=>jobs.some(job=>job.tool===tool)
 const goal=()=>$('workGoal').value.trim()
 const agentCount=()=>$('mode').value==='single'?1:$('recommend').checked?0:Number($('size').value)
 const workStatus=value=>text('workStatus',value)
 const palette=['mint','lilac','sky','peach','rose','aqua']
 let jobs=[],source=null,table='',pending=null,result=null,chosen=0,active=false,receipt=null
 let reviewing=false,reviewActive=false,runPlan=null,started=false,planningNote=''
 let planError=''
 let revision=null
 const writing=tool=>['page','mail','checklist','report'].includes(tool)
 const routes=()=>window.roleUI?.current()||null
 const writer=()=>window.roleUI?.worker()||selected
 const modelStamp=()=>JSON.stringify([selected?.id,selected?.provider,selected?.label,routes()])
 window.availableOfficeWork=()=>result?.complete?result:null
 const workFields=['workGoal','workFind','workReplace']
 const bytesOf=value=>new TextEncoder().encode(value).length
 const modelId=()=>selected?.id||''
 const summarize=()=>selected?modelTitle(selected)+' · '+selected.provider:'Choose model'
 function describe(){
  const aliases=window.mcpOfferCount?.()?' Offered tools appear only as aliases with a purpose.':''
  if(routes())return 'Planner · '+summarize()+'. Writer · '+modelTitle(writer())+' · '+info(writer())+
   '. Review outgoing text before sending to a provider. Source files stay local.'+aliases
  if(onlineModel(selected))return 'Planning sends this goal and team size to '+selected.provider+' after Windows confirmation. Source files stay local.'+aliases
  const remote=selected?.provider.endsWith('API')
  const target=remote?'Planning sends the goal to your server, which can forward it.':'Planning shares the goal and team size with your selected model.'
  return target+aliases+' A signed proposal record stays on this PC.'
 }
 function sync(){
  const frozen=!!busy||scanning,delivery=!$('workDelivery').hidden
  text('workModelName',summarize())
  $('workModel').title=summarize()
  text('workScope',describe())
  for(const node of $('workEditor').querySelectorAll('input,select,textarea,button'))node.disabled=frozen||node.dataset.unavailable==='true'
  $('workPlan').disabled=frozen||!goal()||!selected
  $('addJob').disabled=frozen||jobs.length>=6
  $('workPreview').disabled=frozen||!jobs.length
  $('workRun').disabled=frozen||!pending
  $('workPreview').hidden=delivery
  $('workEdit').hidden=!delivery||active
  $('workEdit').disabled=frozen
  $('openWorkOffice').hidden=!delivery||!result?.complete
  $('openWorkOffice').disabled=frozen
  $('reviseDraft').disabled=frozen
  $('testWorkPage').disabled=frozen
  $('workTraining').hidden=!delivery||!result?.complete||result.results.length<2||result.results.some(r=>r.tool==='mcp')
  $('workTraining').disabled=frozen
  if($('askReviewer'))$('askReviewer').disabled=frozen
  $('cancelRevision').hidden=!revision
  $('cancelRevision').disabled=frozen
  for(const node of $('revisionEditor').querySelectorAll('input,textarea,button'))node.disabled=frozen
  if(revision){
   text('revisionModel',routes()?modelTitle(writer())+' · '+info(writer()):summarize())
   const length=Array.from(revisionGoal()).length
   const scope=onlineModel(writer())?'Online model · Windows will ask before sending. Charges may apply.':
    writer()?.provider.endsWith('API')?'Your model server may send requests off this PC.':
    selected?'The model runs locally.':'Select a model to continue.'
   text('revisionScope',length.toLocaleString()+' / 2,400 characters including feedback. '+scope)
   $('revisionScope').classList.toggle('overLimit',length>2400)
   $('workPreview').disabled=frozen
  }
  for(const id of ['workOpen','workReceipt','reviewWork']){
   $(id).hidden=!delivery||!result||(id==='reviewWork'&&(!result.complete||result.results.length>4))
   $(id).disabled=frozen
  }
  $('approveWorkReview').disabled=frozen||!reviewing||!result||!displayReady()
  $('planWork').hidden=!!busy
  $('planWork').disabled=frozen
  text('workTotal',jobs.length?jobs.length+(jobs.length===1?' agent':' agents'):'')
  $('workEmpty').hidden=!!jobs.length
  $('workPatch').hidden=!uses('edit')
  $('workFigures').hidden=!table
  $('sourceDetails').hidden=!source
  $('workClearSource').hidden=!source
  window.codeReview?.sync(source,!delivery&&uses('edit')&&!revision,frozen)
  $('workPlan').textContent=busy==='Planning work'?'Planning…':planError?'Retry planning':jobs.length?'Replan':'Plan with model'
 }
 window.syncWork=sync
 function changed(){
  pending=null
  if(planError&&$('notice').textContent===planError)notice('')
  planError=''
  if($('workConfirm').open)$('workConfirm').close()
  workStatus(jobs.length?'Changes need a new review.':'Review the plan before creating deliverables.')
  sync()
 }
 window.setWorkFigures=value=>{
  table=value;text('tableSummary',table)
  window.officeFigures?.(value)
  if(uses('table')&&!active&&!result)changed()
 }
 function orderAfter(i,offset){
  const next=i+offset
  if(next<0||next>=jobs.length)return null
  const order=jobs.map((_,n)=>n)
  order.splice(next,0,order.splice(i,1)[0])
  const moved=order.map(n=>({...jobs[n],after:jobs[n].after==null?null:order.indexOf(jobs[n].after)}))
  return moved.some((j,n)=>j.after!=null&&j.after>=n)?null:moved
 }
 function remove(i){
  if(jobs.some(j=>j.after===i)&&!confirm('Remove this task and make its direct dependents independent?'))return
  jobs.splice(i,1)
  for(const j of jobs)if(j.after!=null)j.after=j.after===i?null:j.after>i?j.after-1:j.after
  redraw(Math.min(i,jobs.length-1));changed()
 }
 function field(tag,label,i){
  const node=make(tag)
  node.setAttribute('aria-label',label+' for task '+(i+1))
  return node
 }
 function option(select,value,label){
  const item=make('option',label);item.value=String(value);select.append(item)
 }
 function redraw(focus=-1){
  const host=$('workJobs')
  host.replaceChildren()
  for(const [i,job] of jobs.entries()){
   const lane=line('','workJob '+palette[i]),head=line('','laneHead')
   const number=make('b',String(i+1),'laneNumber')
   const role=field('input','Role',i)
   role.value=job.role;role.placeholder='Role';role.maxLength=24;role.pattern='[A-Za-z]{1,24}'
   role.oninput=()=>{job.role=role.value;changed()}
   const tool=field('select','Tool',i)
   for(const [key,[label]] of Object.entries(tools))option(tool,key,label)
   tool.value=job.tool
   const task=field('textarea','Instruction',i)
   task.rows=2;task.maxLength=240;task.value=job.task;task.placeholder='Describe the output in one line'
   task.oninput=()=>{job.task=task.value;changed()}
   const hint=make('small',tools[job.tool][1],'toolNote')
   tool.onchange=()=>{
    job.tool=tool.value
    delete job.binding
    delete job.connectionChoice
    delete job.rawArgs
    delete job.suggestion
    if(local(job)&&job.tool!=='mcp')$('workInputs').open=true
    redraw();changed();host.children[i].querySelector('select').focus()
   }
   const after=field('select','Dependency',i)
   option(after,'','Independent')
   for(let n=0;n<i;n++)option(after,n,'After task '+(n+1))
   after.value=job.after??''
   after.onchange=()=>{job.after=after.value===''?null:Number(after.value);redraw();changed();$('workJobs').children[i].querySelector('.laneAfter').focus()}
   after.className='laneAfter'
   hint.id='toolNote'+i
   after.setAttribute('aria-describedby',hint.id)
   if(job.after!=null)hint.textContent=dependency(job,jobs)+'. '+hint.textContent
   head.append(number,role,tool,after)
   for(const [offset,glyph,verb] of [[-1,'↑','Move up'],[1,'↓','Move down'],[0,'×','Remove']]){
    const button=addButton(head,glyph,()=>{
     if(!offset){remove(i);return}
     const moved=orderAfter(i,offset)
     if(!moved)return
     jobs=moved;redraw(i+offset);changed()
    })
    button.setAttribute('aria-label',verb+' task '+(i+1))
    const blocked=!!offset&&!orderAfter(i,offset)
    button.dataset.unavailable=String(blocked)
    button.title=blocked?'Keep prerequisites before dependent tasks.':verb
   }
   lane.append(head,task,hint)
   window.mcpLane?.(job,i,lane,changed)
   host.append(lane)
  }
  sync()
  if(focus>=0)host.children[focus].querySelector('input').focus()
 }
 $('addJob').onclick=()=>{
  if(busy||jobs.length>=6)return
  jobs.push({role:'',task:jobs.length?'':goal().replace(/\s+/g,' ').slice(0,240),tool:'report',after:null})
  redraw(jobs.length-1);changed()
 }
 window.mcpRefresh=()=>{changed();redraw()}
 for(const id of workFields)$(id).oninput=changed
 $('workModel').onclick=()=>$('library').click()
 $('workCsv').onclick=()=>$('attach').click()
 $('workCount').onchange=()=>workStatus('Team size applies to the next model proposal. Existing tasks are unchanged.')
 $('workSource').onclick=()=>action('Choosing source',async()=>{
  const picked=await invoke('work_source')
  if(!picked)return
  source=picked
  window.codeReview?.reset()
  text('sourceName',picked.name+' · '+bytes(picked.bytes))
  text('sourceExcerpt',picked.lines+' lines · '+picked.words+' words\n\n'+picked.excerpt+'\n\nSHA-256\n'+picked.digest)
  text('workSource','Change source')
  $('workFind').value=$('workReplace').value=''
  changed()
 })
 $('workClearSource').onclick=async()=>{
  if(!source||busy)return
  await action('Clearing source',async()=>{
   await invoke('work_clear_source')
   source=null
   $('sourceDetails').open=false
   text('sourceName','');text('sourceExcerpt','');text('workSource','Choose source file')
   $('workFind').value=$('workReplace').value=''
   changed()
   workStatus('Source file and edit fields cleared. The original file stays on disk.')
  })
  if(!source&&current==='work')$('workSource').focus()
 }
 function validateJobs(list){
  return Array.isArray(list)&&list.length>=1&&list.length<=6&&list.every((j,i)=>j&&typeof j.role==='string'&&
   /^[A-Za-z]{1,24}$/.test(j.role)&&typeof j.task==='string'&&j.task.trim().length>=3&&[...j.task].length<=240&&
   typeof j.tool==='string'&&Object.hasOwn(tools,j.tool)&&(j.after===null||Number.isInteger(j.after)&&j.after>=0&&j.after<i))
 }
 async function propose(){
  if(revision||busy||scanning||!selected||!goal())return
  if(jobs.length&&!confirm('Replace the current task list with a new model proposal?'))return
  if(!onlineModel(selected)&&!window.endpointUI?.has(selected.id)&&selected.provider!=='Bundled'&&!confirm('Request a plan from '+summarize()+'? '+describe()+' Source files are excluded.'))return
  const data={goal:goal(),model:modelId(),count:Number($('workCount').value)}
  if(routes())data.split=true
  const proposal=window.mcpProposal?.()
  if(proposal?.selected.length)data.offers=proposal.selected
  planError=''
  await action('Planning work',async()=>{
   workStatus('Requesting a plan from '+modelTitle(selected)+'…')
   try{
    const response=await invoke('work_plan',data)
    if(response.anchor)evidence('Work proposal · '+data.goal.slice(0,64),response.anchor)
    if(!validateJobs(response.jobs)||response.jobs.some(job=>Object.keys(job).sort().join()!=='after,role,task,tool')||
       response.bindings!==undefined||(!proposal&&(response.suggestions?.length||response.jobs.some(job=>job.tool==='mcp'))))
     throw Error('The proposal included an unexpected tool or arguments. Review the plan again.')
    const proposed=response.jobs.map(({role,task,tool,after})=>({role,task,tool,after}))
    proposal?.apply(proposed,response.suggestions)
    jobs=proposed
    if(jobs.some(job=>local(job)&&job.tool!=='mcp'))$('workInputs').open=true
    planningNote=response.note||'Edit the proposal, then review the output files.'
    if(uses('mcp'))planningNote+=' Enter arguments for each suggested tool. No app calls have run.'
    pending=null;redraw()
    workStatus(planningNote)
   }catch(err){
    planError=String(err||'Planning stopped.')
    workStatus((jobs.length?'Goal and tasks kept.':'Goal kept.')+' Retry planning or add tasks manually.')
    throw planError
   }
  })
  if(planError&&current==='work')$('workPlan').focus()
  else if(current==='work'&&jobs.length&&$('workJobs').getBoundingClientRect().bottom>$('workEditor').getBoundingClientRect().bottom){
   const heading=$('teamPlan')
   heading.tabIndex=-1
   heading.focus({preventScroll:true})
   heading.closest('.workHeading').scrollIntoView({block:'start'})
  }
 }
 $('workPlan').onclick=propose
 function editPlan(){
  if(active||busy)return
  window.swarmActivity?.release('work')
  monitor=null;$('workFollowing')?.remove()
  $('workDelivery').hidden=true;$('workEditor').hidden=false
  result=null;pending=null;runPlan=null;receipt=null
  workStatus('Review the updated plan before creating new files.')
  sync()
 }
 $('workEdit').onclick=editPlan
 function begin(){
  started=true
  $('workCount').value=String(agentCount())
  $('workGoal').value=$('prompt').value
 }
 window.enterWork=()=>{
  if(!started)begin()
  sync()
 }
 window.stageQueueWork=(task,mcp)=>{
  if(busy||scanning||active||revision||!task)return false
  if(result?.complete&&!$('workDelivery').hidden){
   if(!confirm('Start the next task in Work? This replaces the current plan and draft history in this view. Saved files and receipts remain available.'))return false
   const figures=table
   window.resetWorkSession(true)
   table=figures;text('tableSummary',table)
  }
  if(window.hasWorkDrafts()){
   if(goal()!==task||!$('workDelivery').hidden||mcp!==uses('mcp'))return false
  }else{
   started=true
   $('workGoal').value=task
   $('workCount').value='1'
   if(mcp)jobs=[{role:'Operator',task,tool:'mcp',after:null}]
   redraw();changed()
  }
  tab('work')
  if(mcp&&$('workConnections').hidden)$('manageMcp').click()
  else $('workGoal').focus()
  return true
 }
 window.openMcpConnections=(request='')=>{
  if(busy||scanning||active)return
  if(revision){tab('work');workStatus('Go back to the original draft before managing connections.');return}
  if(!$('workDelivery').hidden){
   if(!confirm('Return to the editable plan to manage connections? Saved files and receipts stay on this PC.'))return
   editPlan()
  }
  tab('work')
  if(request.trim()&&!jobs.length&&!goal()){
   $('workGoal').value=request
   changed()
  }
  if(request.trim()&&goal()!==request.trim())workStatus('Your existing plan is unchanged. The new request stays in Chat.')
  const panel=$('workConnections')
  if(panel.hidden)$('manageMcp').click()
  else $('mcpName')?.focus()
 }
 $('planWork').onclick=()=>{
  if(scanning||busy)return
  if(revision){tab('work');workStatus('Finish or cancel the revision first. Your request stays in Chat.');return}
  const target=$('prompt').value.trim()
  if(target&&(jobs.length||goal())&&target!==goal()){
   if(!confirm('Use this chat request for a new plan? Any unsaved plan edits will be cleared.'))return
   editPlan();jobs=[];redraw()
  }
  if(target){
   window.clearMcpOffers?.()
   if(result||!$('workDelivery').hidden)editPlan()
   begin()
  }
  tab('work')
  if(target&&selected)propose()
  else if(!goal())$('workGoal').focus()
 }
 // This is a fresh request. Never clone a previous model assignment, rendered
 // text, upstream task, connection, file selection, warning or old feedback.
 function revisionGoal(){
  return $('revisionBrief').value.trim()+'\n\nRevision feedback:\n'+$('revisionFeedback').value.trim()
 }
 function payload(){
  const target=routes()?{model:writer().id,split:true}:{model:modelId()}
  if(revision)return {goal:revisionGoal(),...target,jobs:[{
   role:$('revisionRole').value.trim(),tool:revision.tool,task:$('revisionTitle').value.trim(),after:null
  }],bindings:[],find:'',replace:''}
  return {goal:goal(),...target,jobs:jobs.map(({role,task,tool,after})=>({role,task:task.trim(),tool,after})),
    bindings:jobs.flatMap((job,slot)=>job.tool==='mcp'&&job.binding?[{...job.binding,slot}]:[]),
    find:uses('edit')?$('workFind').value:'',replace:uses('edit')?$('workReplace').value:''}
 }
 function problem(message,el){
  workStatus(message)
  if(el&&$('workInputs').contains(el))$('workInputs').open=true
  if(el)el.focus()
 }
 function reviewPlan(p){
  const box=$('workApprovals')
  box.replaceChildren()
  const uses=key=>p.jobs.some(j=>j.tool===key)
  if(revision)box.append(make('b','New file · Brief and feedback'),make('pre',revisionGoal()),line('The old draft and prior instructions are excluded. Your original file stays unchanged.'))
  else box.append(make('b',goal()))
  box.append(line(p.note||'One-time approval for this plan.'))
  for(const [i,job] of p.jobs.entries()){
   const row=line('','reviewJob')
   row.append(make('b',(i+1)+' · '+job.role+' → '+tools[job.tool][0]),
    line(job.task),make('small',dependency(job,p.jobs)+' · '+p.files[i]))
   box.append(row)
  }
  if(p.jobs.some(job=>!local(job))){
   box.append(make('b','Model · '+p.model_label),line(revision?'This model receives the brief, feedback, role and new title shown above.':
     'Model tasks receive the goal, their assigned role and task, and any linked draft or numeric TSV. Local file inspections and edits share no source data.'))
   if(onlineModel(writer()))box.append(line('Cloud writing tasks go to '+writer().provider+' after Windows confirmation. Provider charges may apply.','risk'))
   else if(writer()?.provider.endsWith('API'))box.append(line('This endpoint can send prompts beyond your computer.','risk'))
  }
  if(uses('inspect')||uses('edit'))box.append(make('b','Source · '+source.name),line('The original stays unchanged.'))
  if(uses('table'))box.append(make('pre',table))
  if(uses('mcp')){
   if(!window.mcpReview||!Array.isArray(p.mcp)||p.mcp.length!==jobs.filter(job=>job.tool==='mcp').length)
    throw Error('The connected app preview is incomplete. Check the connection and try again.')
   window.mcpReview(p.mcp,box,payload().bindings)
  }else if(p.mcp?.length)throw Error('This plan included an unexpected app request.')
  if(uses('edit')){
   if(!p.change?.unified)throw Error('A literal change needs a reviewable diff.')
   box.append(make('b','Change on line '+p.change.line),make('pre',p.change.unified,'changePreview'))
  }
  box.append(make('b','New local workspace'),make('pre',p.folder+'\n'+p.files.join('\n')),
    line(uses('mcp')?'Valid for 15 minutes. Check external changes in each connected app.':'Valid for 15 minutes. No email will be sent. No generated code will run. Completed files may remain if stopped.'))
  const digest=make('details')
  digest.append(make('summary','Plan SHA-256'),make('pre',p.plan_hash));box.append(digest)
 }
 $('workPreview').onclick=async()=>{
  if(revision)return previewRevision()
  if(busy||!jobs.length)return
  if(!goal())return problem('Enter a goal for the team.',$('workGoal'))
  for(const [i,j] of jobs.entries()){
   const row=$('workJobs').children[i]
   if(!/^[A-Za-z]{1,24}$/.test(j.role))return problem('Task '+(i+1)+' needs a role using 1–24 letters, without spaces.',row.querySelector('input'))
   if([...j.task.trim()].length<3||/[\r\n\t]/.test(j.task.trim()))return problem('Use at least three characters on one line for task '+(i+1)+'.',row.querySelector('textarea'))
   if(j.suggestion&&!j.binding){
    const first=row.querySelector('.connectorValues input,.connectorValues select,.connectorParams button,.connectorJson')
    if(first?.closest('details'))first.closest('details').open=true
    return problem('Enter arguments for the suggested tool in task '+(i+1)+'.',first)
   }
   if(j.tool==='mcp'&&!j.binding)return problem('Choose a connection and tool for task '+(i+1)+'.',
    [...row.querySelectorAll('.connectorPick select:enabled')].find(el=>!el.value)||row.querySelector('select'))
   if(j.tool!=='mcp'&&jobs.slice(0,i).some(other=>j.tool===other.tool&&(local(j)||j.task.trim().toLowerCase()===other.task.trim().toLowerCase())))
    return problem(local(j)?'Use this local tool only once per plan.':'Give each task a distinct assignment.',row.querySelector('textarea'))
  }
  if(jobs.some(j=>!local(j))&&!selected)return problem('Choose a model for writing tasks.',$('workModel'))
  if((uses('edit')||uses('inspect'))&&!source)return problem('Choose a source file to continue.',$('workSource'))
  if(uses('table')&&!table)return problem('Review the CSV figures to continue.',$('workCsv'))
  const data=payload()
  if(uses('edit')&&(!data.find||data.find===data.replace||bytesOf(data.find)>8192||bytesOf(data.replace)>8192))
   return problem('Supply one literal change. Each field must fit within 8 KiB.',$('workFind'))
  await requestPreview(data)
 }
 async function requestPreview(data){
  const stamp=modelStamp(),context=revision
  pending=null
  await action('Checking plan',async()=>{
   workStatus('Checking the plan and file destinations…')
   try{
    const p=await invoke('work_preview',data)
    if(typeof p?.plan_hash!=='string'||!/^[0-9a-f]{64}$/.test(p.plan_hash)||!p.folder||!validateJobs(p.jobs)||p.jobs.length!==data.jobs.length||p.files?.length!==data.jobs.length||
      p.jobs.some((job,i)=>['role','tool','task','after'].some(key=>job[key]!==data.jobs[i][key])))
     throw Error('The proposed file plan is incomplete.')
    if(current!=='work'||revision!==context||stamp!==modelStamp()||JSON.stringify(payload())!==JSON.stringify(data)){
     workStatus('The request changed. Review the plan again.');return
    }
    if(revision&&p.folder===result.folder)throw Error('The new draft needs a separate folder.')
    reviewPlan(p)
    pending={...p,request:JSON.stringify(data),stamp,brief:revision?$('revisionBrief').value.trim():data.goal}
   }catch(e){workStatus('Check the plan before continuing.');throw e}
  })
  if(pending&&current==='work'){
   $('workConfirm').showModal();$('workApprovals').scrollTop=0
  }
 }
 $('reviseWork').onclick=()=>{pending=null;$('workConfirm').close();sync()}
 $('workConfirm').oncancel=()=>{pending=null;sync()}

 const revisionFields=['revisionBrief','revisionRole','revisionTitle','revisionFeedback']
 for(const id of revisionFields)$(id).oninput=changed
 $('revisionModel').onclick=()=>$('library').click()
 $('originalFolder').onclick=()=>{if(revision&&!busy)reveal('work-'+revision.run)}
 $('originalReceipt').onclick=()=>{if(revision&&!busy)openReceipt(revision.proof)}
 $('jumpOriginal').onclick=()=>$('revisionText').focus()
 $('jumpFeedback').onclick=()=>$('revisionFeedback').focus()
 $('reviseDraft').onclick=()=>{
  if(busy||active||revision||current!=='work'||$('workDelivery').hidden||!receipt||!runPlan?.brief)return
  const product=result?.results.find(r=>r.slot===chosen)
  if(!product||!writing(product.tool))return
  revision={run:result.anchor.run,proof:receipt,tool:product.tool,product,brief:runPlan.brief}
  pending=null
  $('workDelivery').hidden=true
  $('revisionEditor').hidden=false
  $('revisionEditor').scrollTop=0
  $('revisionBrief').value=revision.brief
  $('revisionRole').value='Writer'
  $('revisionTitle').value=$('revisionFeedback').value=''
  text('revisionTitleLabel',product.tool==='mail'?'New email subject':'New title')
  text('revisionFormat','One agent · '+tools[product.tool][0])
  text('revisionFile',product.file)
  text('revisionText',product.text)
  $('revisionText').scrollTop=0
  workStatus('Enter a title and feedback, then review the new file request.')
  sync();$('revisionTitle').focus()
 }
 function clearRevision(){
  revision=null;$('revisionEditor').hidden=true
  for(const id of revisionFields)$(id).value=''
  for(const id of ['revisionFile','revisionText','revisionScope','revisionFormat','revisionModel'])text(id,'')
 }
 $('cancelRevision').onclick=()=>{
  if(busy||!revision)return
  if(($('revisionTitle').value||$('revisionFeedback').value||$('revisionBrief').value!==revision.brief||
     $('revisionRole').value!=='Writer')&&!confirm('Discard your unsaved revision title, brief edits and feedback? The original file will stay unchanged.'))return
  pending=null;clearRevision()
  $('workDelivery').hidden=false
  sync();showArtifact(chosen)
  workStatus('Original files unchanged.')
  $('reviseDraft').focus()
 }
 async function previewRevision(){
  if(busy||scanning||current!=='work'||!revision||revision.run!==result?.anchor.run||!writing(revision.tool))return
  const data=payload(),job=data.jobs[0]
  if(!$('revisionBrief').value.trim())return problem('Describe the original goal.',$('revisionBrief'))
  if(!/^[a-zA-Z]{1,24}$/.test(job.role))return problem('Use a role with 1–24 letters and no spaces.',$('revisionRole'))
  if(!validateJobs(data.jobs)||/[\u0000-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069]/.test(job.task))
   return problem('Use 3–240 characters on one line for the new title or subject.',$('revisionTitle'))
  if(!$('revisionFeedback').value.trim())return problem('Describe what should change.',$('revisionFeedback'))
  if(Array.from(data.goal).length>2400)return problem('Shorten the brief or feedback to fit 2,400 characters together.',$('revisionFeedback'))
  if(!selected)return problem('Choose the model for the new draft.',$('revisionModel'))
  await requestPreview(data)
 }
 function commitRevision(plan){
  const {run,proof,product}=revision
  const item=make('details')
  item.append(make('summary',product.file),make('p','Original draft · Untrusted model output'),make('pre',product.text))
  const links=line('','revLinks')
  addButton(links,'Original folder ↗',()=>{if(!busy)reveal('work-'+run)})
  addButton(links,'Original receipt',()=>{if(!busy)openReceipt(proof)})
  item.append(links)
  $('revisionList').prepend(item);$('revisionHistory').hidden=false
  const data=JSON.parse(plan.request)
  clearRevision()
  $('workGoal').value=data.goal
  $('workCount').value='1'
  jobs=data.jobs;planError=''
  window.clearMcpOffers?.()
  $('workConnections').hidden=true;$('manageMcp').setAttribute('aria-expanded','false')
  redraw()
 }

 let lanes=[],activity=null,monitor=null,pinned=false
 const progressSteps={waiting:'Waiting',working:'Working',verified:'Read back',failed:'Failed',blocked:'Blocked'}
 function progress(e){
  if(!active||!e||!Number.isInteger(e.slot)||!lanes[e.slot]||!Object.hasOwn(progressSteps,e.stage))return
  const lane=lanes[e.slot]
  if(['verified','failed','blocked'].includes(lane.stage))return
  lane.stage=e.stage;lane.state.textContent=progressSteps[e.stage]
  lane.button.dataset.stage=e.stage
  lane.detail.textContent=e.message||lane.job.task
  activity?.step(e.slot,e.stage)
  if(e.slot===chosen)showArtifact(chosen)
  const finished=lanes.filter(l=>l.stage==='verified').length
  workStatus('Files read back · '+finished+' of '+lanes.length+' · Esc to stop')
 }
 const eventsReady=window.__TAURI__.event.listen('work-step',({payload:e})=>{
  if(!active||busy!=='Running work'||!monitor?.observe(e))return
  // Display only the approved operation. Native progress text may contain
  // model output, user instructions or connected service metadata.
  const lane=lanes[e.slot]
  progress({slot:e.slot,stage:e.stage,message:e.stage==='waiting'?dependency(lane.job,runPlan.jobs):
   e.stage==='working'?tools[lane.job.tool][0]:e.stage==='verified'?'Checking the run record':progressSteps[e.stage]})
 }).then(()=>true,()=>false)
 function follow(i){
  pinned=true
  showArtifact(i)
  lanes[i].button.scrollIntoView({block:'nearest',inline:'nearest'})
 }
 function showArtifact(i){
  chosen=i
  monitor?.select(i)
  const lane=lanes[i]
  for(const [n,l] of lanes.entries())l.button.setAttribute('aria-pressed',String(i===n))
  const product=result?.results.find(r=>r.slot===i)
  const draft=product&&!local(lane.job)
  const browser=$('testWorkPage')
  browser.hidden=!(product?.tool==='page'&&result?.complete&&result?.anchor)
  browser.onclick=browser.hidden?null:()=>{
   if(!busy&&chosen===i&&result?.results.includes(product))window.browserReview?.({
    anchor:result.anchor,slot:i,label:product.file,hash:product.hash
   })
  }
  $('reviseDraft').hidden=!draft||!writing(product.tool)||revision!==null
  const state=$('artifactStatus')
  state.hidden=!product
  state.replaceChildren()
  if(product){
   state.append(make('span','File integrity checked'))
   if(draft)state.append(make('span','Draft · Check content','artifactDraft'))
  }
  const notes=Array.isArray(product?.review)?product.review.filter(n=>typeof n==='string'):[]
  const warnings=$('artifactReview')
  warnings.hidden=!notes.length
  warnings.replaceChildren()
  if(notes.length)warnings.append(make('strong','Check before sharing'),...notes.map(note=>make('div',note)))
  text('artifactName',product?.file||lane.path)
  text('artifactText',product?.text??(active&&monitor?lane.job.task:lane.job.task+'\n\n'+lane.state.textContent+' · '+lane.detail.textContent))
  $('artifactText').scrollTop=0
  text('artifactHash',product?runPlan.folder+'\nFile SHA-256\n'+product.hash+'\n\nThe hash verifies saved bytes. Review the content for accuracy.':'')
  $('artifactDetails').hidden=!product
  $('artifactDetails').open=false
  window.roleUI?.artifact(result,product)
 }
 function startWork(p){
  $('workEditor').hidden=true;$('workDelivery').hidden=false
  text('runGoal',goal())
  $('workProgress').replaceChildren()
  lanes=p.jobs.map((job,i)=>{
   const button=addButton($('workProgress'),'',()=>follow(i),'laneProgress '+palette[i])
   const detail=make('small',job.after==null?'Waiting to start':'Waiting for task '+(job.after+1))
   const state=make('span','Waiting','laneState')
   const name=line('','laneName')
   name.append(make('b',(i+1)+' · '+job.role),state)
   button.append(name,detail)
   return {job,path:p.files[i]||tools[job.tool][0],stage:'waiting',button,detail,state}
  })
  pinned=false;monitor=window.workActivity?.begin(p,lanes,tools,dependency,follow)
  showArtifact(0);workStatus('Starting the approved plan · Esc to stop')
 }
 $('workRun').onclick=async()=>{
  if(!pending||busy||!$('workConfirm').open)return
  $('workConfirm').close()
  if(current!=='work'||pending.stamp!==modelStamp()||pending.request!==JSON.stringify(payload())){
   changed();workStatus('The request or model changed. Review the plan again.');return
  }
  if(revision)commitRevision(pending)
  runPlan=pending;pending=null;result=null;receipt=null
  const stopAt=stopGeneration
  active=true;startWork(runPlan)
  await action('Running work',async()=>{
   try{
    if(!await eventsReady||stopAt!==stopGeneration)throw Error('Stopped before starting work.')
    activity=window.swarmActivity?.work(lanes,tools,follow)
    const kind=uses('mcp')?'approval':jobs.some(j=>writing(j.tool))?'files':''
    const observe=kind?window.taskQueue?.capture(kind,goal()):null
    const done=await invoke('work_run',{approval:runPlan.plan_hash})
    if(!receiptFields(done?.anchor)||done.anchor.v!==1||typeof done.anchor.run!=='string'||!/^[a-f0-9]{32}$/.test(done.anchor.run)||
     !Number.isSafeInteger(done.anchor.count)||done.anchor.count<1||typeof done.complete!=='boolean'||
     done.plan_hash!==runPlan.plan_hash||done.folder!==runPlan.folder||!Array.isArray(done.results)||
     (done.complete!==false&&done.results.length!==lanes.length)||new Set(done.results.map(r=>r.slot)).size!==done.results.length||
     done.results.some(r=>!Number.isInteger(r.slot)||!lanes[r.slot]||r.role!==lanes[r.slot].job.role||
       r.tool!==lanes[r.slot].job.tool||typeof r.text!=='string'||runPlan.files[r.slot]!==r.file||typeof r.hash!=='string'||!/^[0-9a-f]{64}$/.test(r.hash)))
     throw Error('The returned outputs differ from the approved plan. Inspect the workspace.')
    result={...done,complete:done.complete!==false,results:done.results.slice().sort((a,b)=>a.slot-b.slot)}
    for(const r of result.results){
     progress({slot:r.slot,stage:'verified',message:r.file})
     lanes[r.slot].stage='verified';lanes[r.slot].button.dataset.stage='verified'
     lanes[r.slot].state.textContent='File integrity checked'
     lanes[r.slot].detail.textContent=r.file
     if(!local(lanes[r.slot].job)||r.review?.length){
      lanes[r.slot].state.textContent='Draft · Check content'
      lanes[r.slot].state.classList.add('artifactDraft')
     }
    }
    if(!result.complete){
     for(const [slot,lane] of lanes.entries()){
      if(result.results.some(r=>r.slot===slot))continue
      const blocked=lane.job.after!=null&&!result.results.some(r=>r.slot===lane.job.after)
      const issue=done.issues?.find(e=>e.slot===slot)
      lane.stage=blocked?'blocked':'failed';lane.state.textContent=progressSteps[lane.stage]
      lane.button.dataset.stage=lane.stage
      lane.detail.textContent=issue?.message||(blocked?'Prerequisite did not finish.':'No verified file.')
     }
     if(!pinned)chosen=result.results[0]?.slot??0
    }
    receipt=evidence('Work · '+goal().slice(0,70),done.anchor)
    monitor?.finish(result,receipt)
    activity?.finish(result.results)
    if(observe&&stopAt===stopGeneration&&done.plan_hash===runPlan.plan_hash){
     const scopes=(runPlan.mcp||[]).map(c=>c.label+' · '+c.tool+' → '+c.destination)
     const files=done.results.map(r=>r.file+' · SHA-256 '+r.hash)
     observe(done.anchor,receipt,result.complete?
       (kind==='approval'?'Tool response recorded':'Files checked · Draft'):'Partial output',
       result.complete?'review':false,[...scopes,done.folder,...files,
        kind==='approval'?'Review the response in Work. A response alone cannot establish an external change.':'Review each draft in Work.'].join('\n'))
    }
    workStatus((result.complete?'':'Incomplete · ')+done.message+(lanes.length>4?' Windows review supports up to four agents.':''))
    active=false;showArtifact(chosen)
   }catch(err){
    for(const [slot,lane] of lanes.entries()){
     if(lane.stage==='verified'||lane.stage==='blocked'||lane.stage==='failed')continue
     const blocked=lane.job.after!=null&&lanes[lane.job.after].stage!=='verified'
     progress({slot,stage:blocked?'blocked':'failed',message:blocked?'Prerequisite did not finish.':'No completed result was confirmed.'})
    }
    const saved=lanes.filter(l=>l.stage==='verified').length
    monitor?.finish(null,null)
    active=false
    workStatus('Unconfirmed run · '+saved+' of '+lanes.length+' readbacks reported. Check '+runPlan.folder)
    showArtifact(chosen)
    throw err
   }finally{active=false;activity=null}
  })
  sync()
 }
 $('workReceipt').onclick=()=>{if(receipt&&!busy)openReceipt(receipt)}
 $('openWorkOffice').onclick=()=>{if(result?.complete&&!busy)window.openOffice('work',chosen)}
 $('workOpen').onclick=()=>{if(result&&!busy)reveal('work-'+result.anchor.run)}
 function leaveReview(){
  if(reviewActive||!reviewing)return
  reviewing=false;$('reviewWorkCard').hidden=true
  $('pcMain').classList.remove('workOnly')
 }
 window.leaveWorkReview=leaveReview
 window.hasWorkDrafts=()=>!!(jobs.length||revision||result||source||goal()||$('workFind').value||$('workReplace').value||
  window.mcpOfferCount?.()||$('offerTool')?.value||$('offerKind')?.value)
 window.resetWorkSession=(keepHistory=false)=>{
  monitor=null
  window.workActivity?.reset(keepHistory)
  window.swarmActivity?.release('work')
  leaveReview()
  clearRevision()
  jobs=[];lanes=[];source=null;table='';pending=null;result=null;receipt=null;runPlan=null
  chosen=0;started=false;planError='';planningNote=''
  $('workEditor').hidden=false;$('workDelivery').hidden=true
  $('workInputs').open=$('sourceDetails').open=$('workFigures').open=false
  $('revisionHistory').hidden=true;$('revisionHistory').open=false
  for(const id of workFields)$(id).value=''
  for(const id of ['runGoal','workProgress','workApprovals','artifactName','artifactStatus','artifactReview','artifactText',
    'artifactHash','sourceName','sourceExcerpt','tableSummary','revisionList','reviewWorkFiles','reviewWorkScope'])$(id).replaceChildren()
  text('workSource','Choose source file')
  window.clearMcpOffers?.()
  redraw();workStatus('')
 }
 $('backWork').onclick=()=>tab('work')
 $('reviewWork').onclick=()=>{
  if(!result?.complete||result.results.length>4||busy)return
  reviewing=true
  $('reviewWorkCard').hidden=false
  $('pcMain').classList.add('workOnly')
  const editable=result.results.some(r=>r.tool==='mail'||r.tool==='checklist')
  text('reviewWorkScope','Open '+result.results.length+' Windows review panel'+(result.results.length===1?'':'s')+' on the selected display. Each preview is saved as plain text in a separate folder. '+
   (editable?'Keep changes saves edited checklists or email drafts as separate Reviewed files. ':'')+
   'Original files stay unchanged. No email is sent and no code is executed.')
  $('reviewWorkFiles').replaceChildren()
  for(const r of result.results){
   const item=make('details')
   const type={checklist:'Checklist',mail:'Unsent draft',table:'Table',inspect:'File details'}[r.tool]||'Plain text'
   const copy=' → Agent-'+(r.slot+1)+'.txt'
   const extra=['mail','checklist'].includes(r.tool)?' · Keep changes → Reviewed-'+(r.slot+1)+'.txt':''
   item.append(make('summary',r.role+' · '+type+' · '+r.file+copy+extra))
   if(Array.isArray(r.review)&&r.review.length)item.append(make('p',r.review.join(' ')))
   item.append(make('pre',r.text))
   $('reviewWorkFiles').append(item)
  }
  resetActivity();tab('panels');sync()
 }
 $('approveWorkReview').onclick=async()=>{
  if(!reviewing||!result?.complete||result.results.length>4||busy||!displayReady())return
  const stopAt=stopGeneration,run=result.anchor.run
  reviewActive=true
  await action('Controlling Windows',async()=>{
   resetActivity();text('pcResult','Checking selected display…')
   try{
    await hostEvents
    if(!await refreshDisplays(true)||!displayReady())throw Error('Check the display selection and approve again.')
    if(stopAt!==stopGeneration)throw Error('Stopped before opening Windows.')
    beginOutputs({agents:result.results},false)
    text('pcResult','Creating review copies · Esc to stop')
    const done=await invoke('work_review',{run,display:targetDisplay||displays[0]})
    for(const file of hostOutputs)fileStatus(file,'Verified',true)
    text('pcResult',done.message)
    const proof=evidence('Windows · Work review',done.anchor)
    window.attachWindowsReplay(proof,done.anchor)
    if(done.review_anchor){
     const edits=evidence('My edits · SwarmOS panels',done.review_anchor)
     $('editReceipt').hidden=false;$('editReceipt').onclick=()=>openReceipt(edits)
    }
    $('pcReceipt').hidden=false;$('pcReceipt').onclick=()=>openReceipt(proof)
    text('pcOpen','Review files ↗')
    $('pcOpen').hidden=false;$('pcOpen').onclick=()=>reveal(done.folder)
   }catch(err){
    for(const file of hostOutputs)fileStatus(file,'Unconfirmed')
    if(/monitor|display/i.test(String(err))){targetDisplay=null;mustSelect=true;await refreshDisplays(true)}
    text('pcResult','Review incomplete · Inspect saved copies')
    throw err
   }finally{reviewActive=false;if(current!=='panels')leaveReview()}
  })
 }
 sync()
}
