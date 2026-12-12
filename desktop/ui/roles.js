// SPDX-License-Identifier: MIT
// Route choices originate in the local catalog. No model output can set a role.
'use strict'
;(() => {
 const planner=$('rolePlanner'),worker=$('roleWorker'),reviewer=$('roleReviewer')
 const controls=[planner,worker,reviewer]
 const available=m=>!!m&&catalog.get(m.id)===m&&window.endpointUI?.available(m.id)!==false
 const label=m=>modelTitle(m)+' · '+(window.endpointUI?.describe(m.id)||m.provider)
 const external=m=>onlineModel(m)||m.provider.endsWith('API')
 const ids=()=>({planner:planner.value,worker:worker.value,reviewer:reviewer.value})
 const resolve=r=>[r.planner,r.worker,r.reviewer].map(id=>catalog.get(id))
 const anyExternal=r=>resolve(r).some(external)
 let assignment=null
 function routes(){
  if(assignment&&assignment.planner===selected?.id&&resolve(assignment).every(available))return assignment
  return null
 }
 function reset(){
  assignment=null
  $('showRoles').classList.remove('usingRoles')
 }
 function primary(m){
  if(assignment&&assignment.planner!==m?.id)reset()
 }
 function reconcile(){
  if(assignment&&!routes()){
   reset()
   // Do not silently route the remaining team back to one endpoint.
   chooseModel(null)
   notice('A model connection changed. Review your roles before continuing.')
  }
 }
 function sync(blocked){
  const frozen=blocked||!!busy||scanning
  const all=ids(),ok=resolve(all).every(available)
  for(const el of controls)el.disabled=frozen||!el.options.length
  $('roleApply').disabled=frozen||!ok
  $('roleReset').disabled=frozen||!available(catalog.get(all.planner))
  const b=$('critiqueStart')
  if(!$('critique').open)b.disabled=frozen
 }
 function describe(){
  const a=ids(),valid=resolve(a).every(available),mixed=new Set(Object.values(a)).size>1
  const remote=valid&&anyExternal(a)
  text('roleBound',!valid?'Select models from your library first.':remote?
   'Text may leave this PC. Windows asks before sending. Provider charges may apply.':
   'Local inference · Model files load on demand.')
  $('roleBound').classList.toggle('roleRisk',remote)
  text('roleStatus',!valid?'Use On this PC, Servers or Online to add models.':mixed?
   'The planner becomes your primary model. Solo still uses just that model.':'All roles use the same model.')
  sync()
 }
 function open(){
  const list=Array.from(catalog.values()).filter(available)
  const a=routes(),defaults=a?[a.planner,a.worker,a.reviewer]:[]
  for(const [i,field] of controls.entries()){
   field.replaceChildren()
   const opt=!available(selected)&&!a
   if(opt)field.append(new Option('Choose a model',''))
   for(const m of list)field.append(new Option(label(m),m.id))
   field.value=defaults[i]??selected?.id??''
   field.onchange=describe
  }
  $('roleLimits').open=false
  describe()
 }
 function apply(single){
  if(busy||scanning)return
  const r=ids(),p=catalog.get(r.planner)
  if(!available(p)||!single&&!resolve(r).every(available)){open();return}
  if(!single&&new Set(Object.values(r)).size>1){
   const files=[...new Set(resolve(r).filter(m=>!external(m)&&m.provider!=='Bundled'))]
   if(files.length&&!confirm('Trust these local models for the selected roles?\n\n'+files.map(label).join('\n')+
    '\n\nThey may load in sequence. Choose only files you trust.'))return
   assignment=Object.freeze(r)
   $('showRoles').classList.add('usingRoles')
  }else reset()
  chooseModel(p)
  listModels()
  $('picker').close()
  const field=$('revisionEditor').hidden?'workGoal':'revisionFeedback'
  $(current==='work'?field:'prompt').focus({preventScroll:true})
 }
 function hint(route){
  const a=routes()
  if(!a)return
  const single=$('mode').value==='single',active=!single&&!route
  const [p,w,r]=resolve(a)
  const detail='Planner · '+label(p)+'\nWorker · '+label(w)+'\nReviewer · '+label(r)
  $('chooseModel').title=detail
  text('provider',single?p.provider:'Roles')
  if(active){
   const remote=anyExternal(a)
   const scope='Split roles · '+(remote?'Windows asks before external requests. Charges may apply.':'Local models · No prior chat.')
   const extra=$('mode').value==='desks'?' Saves copies in WSL and on Windows.':''
   text('scope',scope+extra)
   if(!busy)text('hint',scope+extra)
   $('send').title=detail+'\n'+scope+extra
  }
 }
 function credits(panel,turn){
  const list=turn.role_usage
  if(!Array.isArray(list)||!list.length||list.length>3||!list.every(c=>c&&
      ['Planner','Worker','Reviewer'].includes(c.role)&&typeof c.provider==='string'&&typeof c.model==='string'&&
      Number.isInteger(c.calls)&&c.calls>=0&&c.calls<=16))return
  const d=make('details','','roleUsage')
  const calls=list.reduce((n,x)=>n+x.calls,0),models=new Set(list.map(c=>c.provider+' '+c.model)).size
  d.append(make('summary',calls+' model request'+(calls===1?'':'s')+' · '+models+' model'+(models===1?'':'s')))
  for(const c of list){
   const row=line('','roleCredit')
   row.append(make('b',c.role),make('span',modelTitle({label:c.model})+' · '+c.provider),make('small',c.calls+' call'+(c.calls===1?'':'s')))
   d.append(row)
  }
  panel.node.append(d)
 }
 $('roleReset').onclick=()=>apply(true)
 $('roleApply').onclick=()=>apply(false)
 const dialog=$('critique'),reviewStart=$('critiqueStart'),cancel=$('critiqueCancel')
 let running=false,context=null
 const known=new WeakMap()
 function showReview(data){
  const {run,product,model}=data
  const params={run,slot:product.slot,model:model.id}
  const chars=Array.from(product.text),long=chars.length>2300
  text('critiqueSource',product.file+' · '+label(model))
  text('critiqueExcerpt',chars.slice(0,2300).join(''))
  $('critiquePreview').open=false
  text('critiqueScope',(long?'First 2,300 characters. ':'Full draft. ')+(external(model)?
    'The reviewer can receive the text above after Windows approval. Charges may apply.':
    'A local model will read the text above.')+' Your original file stays unchanged.')
  text('critiqueStatus','')
  $('critiqueText').hidden=$('critiqueReceipt').hidden=true
  $('critiqueReceipt').onclick=null
  text('critiqueText','')
  window.renderReply?.($('critiqueText'),'','review')
  reviewStart.hidden=false;reviewStart.disabled=false
  const show=({response,receipt})=>{
   reviewStart.hidden=true
   $('critiqueReceipt').hidden=$('critiqueText').hidden=false
   text('critiqueText',response.text)
   window.renderReply?.($('critiqueText'),response.text,'review')
   text('critiqueStatus','Model feedback · Check the facts before using it.')
   $('critiqueReceipt').onclick=()=>{dialog.close();openReceipt(receipt)}
  }
  const saved=known.get(product)
  if(saved&&saved.id===model.id)show(saved)
  reviewStart.onclick=async()=>{
   if(running||busy||scanning||data!==context||!available(model)||!dialog.open)return
   if(!confirmSelected(model))return
   const generation=stopGeneration
   const live=()=>generation===stopGeneration&&context===data&&dialog.open
   running=true;reviewStart.disabled=true;$('critiqueClose').disabled=true
   cancel.textContent='Stop'
   text('critiqueStatus','Reviewing the selected draft…')
   try{
    await action('Reviewing draft',async()=>{
     try{
      const response=await invoke('work_critique',params)
      if(!live())return
      if(response?.source_run!==run||response.slot!==params.slot||response.model!==model.label||
       response.excerpted!==long||typeof response.text!=='string'||!response.text.trim()||
       response.text.length>32000||!receiptFields(response.anchor)||response.anchor.run===run)throw Error('Invalid review result')
      const item={id:model.id,response,receipt:evidence('Draft review · '+model.label,response.anchor)}
      known.set(product,item)
      show(item)
     }catch{
      if(live())text('critiqueStatus','Review unavailable. Check the model, permissions and original files.')
     }
    })
    if(!live()&&dialog.open)text('critiqueStatus','Stopped. A service already contacted may still finish.')
   }finally{
    running=false;reviewStart.disabled=false;$('critiqueClose').disabled=false
    cancel.textContent='Back'
   }
  }
  dialog.showModal()
 }
 function artifact(result,product){
  context=null
  if(!result?.complete||!result.anchor?.run||!product||!['page','checklist','mail','report'].includes(product.tool))return
  const button=addButton($('artifactStatus'),'Ask reviewer',()=>{
   if(busy||scanning||running)return
   const model=catalog.get(routes()?.reviewer)||selected
   if(!available(model)){$('library').click();return}
   context={product,model,run:result.anchor.run}
   showReview(context)
  },'critiqueLink')
  button.id='askReviewer'
  button.disabled=!!busy||scanning
 }
 cancel.onclick=()=>running?$('stop').click():dialog.close()
 $('critiqueClose').onclick=()=>{if(!running)dialog.close()}
 dialog.oncancel=e=>{if(running)e.preventDefault()}
 dialog.onclose=()=>{
  context=null
  text('critiqueText','');text('critiqueExcerpt','');text('critiqueSource','')
  window.renderReply?.($('critiqueText'),'','review')
  $('critiqueReceipt').onclick=reviewStart.onclick=null
 }
 window.roleUI={
  primary,open,reconcile,current:routes,sync,hint,credits,artifact,
  chatRoutes:mode=>mode==='single'?null:routes(),
  worker:()=>catalog.get(routes()?.worker)||selected
 }
})()
