// SPDX-License-Identifier: MIT
// Search intent and review state belong to the operator. Untrusted publication
// data remains inert, and a "reviewed" flag never changes the signed record.
'use strict'
{
 const providers=['Crossref','OpenAlex']
 const sha=s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
 const runID=s=>typeof s==='string'&&/^[0-9a-f]{32}$/.test(s)
 const int=(n,min,max)=>Number.isSafeInteger(n)&&n>=min&&n<=max
 const plain=s=>s.replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�').trim()
 const note=t=>make('p',t,'rsNote')
 const names={all:'All sources',abstract:'Abstract excerpts',metadata:'Metadata only',saved:'Bookmarked',checked:'Reviewed',todo:'To review'}
 function valid(r,q,count,run){
  const a=r?.anchor
  if(!a||!runID(r.run)||a.run!==r.run||run&&r.run!==run||a.v!==1||a.count!==5||
     !receiptFields(a)||q!==r.query||count!==r.requested||
     !Number.isSafeInteger(r.retrieved_utc_ms)||r.retrieved_utc_ms<1||!Number.isFinite(new Date(r.retrieved_utc_ms).valueOf())||
     !Array.isArray(r.providers)||r.providers.length!==2||!Array.isArray(r.sources)||r.sources.length>count||
     !int(r.abstracts,0,count)||!int(r.metadata_only,0,count)||r.complete!==(r.abstracts===count)||
     r.abstracts+r.metadata_only!==r.sources.length)return false
  for(const name of providers){
   const p=r.providers.find(p=>p?.name===name)
   if(!p||!(p.status==='read'?sha(p.hash)&&int(p.returned,0,100):p.status==='failed'&&p.returned===0&&p.hash===''))return false
  }
  const seen=new Set()
  let abstracts=0
  for(const [i,s] of r.sources.entries()){
   const origin=r.providers.find(p=>p.name===s?.provider)
   if(!s||s.id!==i+1||origin?.status!=='read'||!sha(s.digest)||
      ![s.venue,s.doi,s.url,s.title,s.authors,s.excerpt,s.locator].every(t=>typeof t==='string')||
      !plain(s.title)||!plain(s.authors)||!int(s.year,1450,2100)||!/^10\.\d{4,9}\/[-a-z0-9._;()/:+]+$/.test(s.doi)||
      s.doi.length>200||s.doi.includes('..')||s.doi.split('/').some(v=>v===''||v==='.')||
      s.url!=='https://doi.org/'+s.doi||seen.has(s.doi)||
      !(s.provider==='Crossref'?/^\/message\/items\/\d+$/:/^\/results\/\d+$/).test(s.locator)||
      Number(s.locator.split('/').at(-1))>=origin.returned)return false
   if(s.kind==='abstract'){
    if(!plain(s.excerpt)||Array.from(s.excerpt).length>240||s.excerpt.trim().split(/\s+/u).length>22)return false
    abstracts++
   }else if(s.kind!=='metadata'||s.excerpt!=='')return false
   seen.add(s.doi)
  }
  return r.abstracts===abstracts
 }
 function library(r,edit,observe){
  const proof=evidence('Research collection · '+plain(r.query),r.anchor)
  const view=make('section','','rsLibrary')
  view.setAttribute('aria-label','Research collection')
  const head=line('','rsBar'),topic=make('h3',plain(r.query))
  head.append(topic)
  if(edit)addButton(head,'Refine search',edit)
  addButton(head,'Retrieval receipt',()=>openReceipt(proof))
  const counts=line('','rsStats')
  for(const [n,label] of [[r.sources.length,'Unique DOIs'],[r.abstracts,'With excerpts'],[r.metadata_only,'Metadata only']]){
   const part=line('')
   part.append(make('b',String(n)),make('small',label));counts.append(part)
  }
  const status=note(r.complete?'Abstract target reached.':
    'Partial collection · '+r.abstracts+' of '+r.requested+' requested abstracts found.')
  if(!r.complete)status.classList.add('rsPartial')
  const meta=make('details','','rsOrigin')
  const time=new Date(r.retrieved_utc_ms).toISOString()
  meta.append(make('summary','Index results · '+time.slice(0,16).replace('T',' ')+' UTC'))
  for(const p of r.providers){
   const desc=make('p',p.name+' · '+(p.status==='read'?p.returned+' records returned':'Unavailable'))
   if(p.hash)desc.append(make('code','SHA-256 · '+p.hash))
   meta.append(desc)
  }
  const proofData=make('details','','rsLocators')
  const locators=r.sources.map(({id,provider,doi,kind,locator,digest})=>({id,provider,doi,kind,locator,digest}))
  const record={anchor:r.anchor,providers:r.providers,retrieved_utc_ms:r.retrieved_utc_ms,topic:r.query,
    requested:r.requested,abstracts:r.abstracts,metadata_only:r.metadata_only,complete:r.complete,locators,
    note:'Index response hashes and source locators. Checking original content requires the original responses.'}
  proofData.append(make('summary','DOIs and index records'),make('pre',JSON.stringify(record,null,2)))
  meta.append(proofData)
  const failed=r.providers.filter(p=>p.status==='failed').map(p=>p.name)
  if(failed.length)status.append(' '+failed.join(' and ')+' unavailable.')
  const extra=line('','rsActions'),scope=line('','rsScope')
  scope.append(status,meta)
  view.append(head,counts,scope,note('Signed retrieval · Publication claims remain unchecked.'))
  if(!r.sources.length){
   view.append(note('No usable DOI records. Refine the topic or try again later.'))
   return view
  }
  const saved=new Set(),checked=new Set()
  const tools=line('','rsTools'),filter=make('input'),mode=make('select')
  filter.type='search';filter.placeholder='Filter sources';filter.autocomplete='off';filter.spellcheck=false
  filter.title='Filter by title, author, journal, index, year or DOI'
  filter.setAttribute('aria-label',filter.title)
  mode.setAttribute('aria-label','Show sources')
  for(const [key,title] of Object.entries(names))mode.add(new Option(title,key))
  tools.append(filter,mode)
  const summary=line('','rsCount'),pager=line('','rsBar'),list=make('ol','','rsList')
  summary.setAttribute('role','status')
  const prev=addButton(pager,'Previous',()=>move(-1)),index=make('span')
  pager.append(index)
  const next=addButton(pager,'Next',()=>move(1))
  const back=addButton(pager,'Back to filter',()=>filter.focus())
  back.classList.add('rsBack')
  view.append(tools,summary,list,pager)
  let page=0
  const limit=5
  function move(delta){
   page+=delta;draw()
   summary.tabIndex=-1;summary.focus()
   tools.scrollIntoView({block:'start'})
  }
  function selected(s){
   const search=filter.value.toLocaleLowerCase().trim()
   if(search&&![s.title,s.authors,s.year,s.doi,s.venue,s.provider].some(v=>plain(String(v)).toLocaleLowerCase().includes(search)))return false
   switch(mode.value){
    case 'all':return true
    case 'saved':return saved.has(s.id)
    case 'checked':return checked.has(s.id)
    case 'todo':return !checked.has(s.id)
    default:return mode.value===s.kind
   }
  }
  function row(s){
   const item=make('li'),top=line('','rsLine'),title=make('h4',plain(s.title))
   top.append(make('small',String(s.id).padStart(2,'0')+' · '+s.provider+(s.year?' · '+s.year:'')),
    make('small',s.kind==='abstract'?'Abstract excerpt':'Metadata only',s.kind==='abstract'?'rsKind':''))
   const byline=note([plain(s.authors),plain(s.venue)].filter(Boolean).join(' · '))
   item.append(top,title,byline)
   if(s.kind==='abstract'){
    const excerpt=make('blockquote',plain(s.excerpt));excerpt.dir='auto'
    item.append(excerpt)
   }
   const doi=make('code',s.url,'rsDoi'),actions=line('','rsBar'),feedback=make('small','','rsCopyStatus')
   feedback.setAttribute('role','status')
   const copy=addButton(actions,'Copy DOI link',async()=>{
    if(copy.getAttribute('aria-disabled')==='true')return
    copy.setAttribute('aria-disabled','true')
    try{
     await navigator.clipboard.writeText(s.url)
     feedback.textContent='DOI link copied.'
    }catch{
     if(item.isConnected&&current==='chat'){
      const range=document.createRange();range.selectNodeContents(doi)
      const selection=window.getSelection()
      selection.removeAllRanges();selection.addRange(range)
      feedback.textContent='Link selected. Press Ctrl+C to copy.'
     }
    }finally{copy.removeAttribute('aria-disabled')}
   })
   function toggle(set,kind,off,on){
    const button=addButton(actions,'',()=>{
     if(set.has(s.id))set.delete(s.id)
     else set.add(s.id)
     if(!selected(s)){
      const i=[...list.children].indexOf(item)
      draw()
      const target=list.children[Math.min(i,list.children.length-1)]?.querySelector('.'+kind)
      ;(target||mode).focus()
     }else{sync();report()}
    },kind)
    function sync(){
     button.setAttribute('aria-pressed',String(set.has(s.id)))
     button.textContent=set.has(s.id)?on:off
    }
    sync()
   }
   toggle(saved,'rsSave','Bookmark','Bookmarked')
   toggle(checked,'rsCheck','Mark reviewed','Reviewed')
   const origin=make('details','','rsOrigin')
   origin.append(make('summary','Record details'),make('code',s.provider+' · '+s.locator),make('code','SHA-256 · '+s.digest))
   item.append(doi,actions,feedback,origin)
   return item
  }
  function report(){
   const n=r.sources.filter(selected).length
   summary.textContent=n+(n===1?' match':' matches')+' · '+saved.size+' bookmarked · '+checked.size+' marked reviewed in this chat'
  }
  function draw(){
   const matches=r.sources.filter(selected),pages=Math.ceil(matches.length/limit)
   page=Math.max(0,Math.min(page,pages-1))
   report()
   list.replaceChildren(...matches.slice(page*limit,(page+1)*limit).map(row))
   if(!matches.length){
    const empty=make('li','No sources match. ')
    addButton(empty,'Clear filters',()=>{mode.value='all';filter.value='';page=0;draw();filter.focus()})
    list.append(empty)
   }
   pager.hidden=pages<2
   prev.hidden=page===0;next.hidden=page>=pages-1
   index.textContent='Page '+(page+1)+' of '+pages
  }
  filter.oninput=mode.onchange=()=>{page=0;draw()}
  draw()
  head.append(extra)
  window.attachResearchActions?.(extra,r,()=>[...saved].sort((a,b)=>a-b))
  observe?.(r.query,r.anchor,proof,r.abstracts+' / '+r.requested+' abstracts',r.complete,
   r.query+'\nCrossref and OpenAlex · '+r.sources.length+' distinct DOI records · '+r.metadata_only+' metadata only',
   {requested:r.requested,abstracts:r.abstracts,collection:r})
  return view
 }
 window.prepareResearch=({query='',count=30},panel)=>{
  const group=make('section','','rsReader'),composer=line('','rsForm'),view=line('','rsView')
  group.setAttribute('aria-label','Research briefs')
  const {node,status}=panel
  status.setAttribute('role','status')
  const title=make('h3','Collect research sources'),fields=line('','rsFields')
  const topic=make('input'),qty=make('input')
  topic.value=typeof query==='string'?plain(query):'';topic.autocomplete='off';topic.spellcheck=false
  qty.type='number';qty.min='1';qty.max='60';qty.value=String(count);qty.step='1'
  const bound=typeof panel.researchReady==='function'
  if(bound)topic.readOnly=qty.readOnly=true
  for(const [label,input] of [['Public topic',topic],['Abstract target',qty]]){
   const wrap=make('label',label);wrap.append(input);fields.append(wrap)
  }
  const progress=line('','rsProgress'),feedback=line('','rsFeedback'),controls=line('','rsBar')
  feedback.setAttribute('role','alert')
  const go=addButton(controls,'Review in Windows…',collect,'primary')
  const cancel=addButton(controls,'Back to library',()=>show(history.value))
  const history=make('select','','rsHistory'),archive=[]
  history.setAttribute('aria-label','Collection in this chat turn')
  history.onchange=()=>show(history.value)
  composer.append(title,fields,note('Windows asks before sending this topic to Crossref and OpenAlex. Use public topics only. Up to 60 distinct DOI records. No full papers, model calls or automatic visits.'),feedback,controls,progress)
  if(bound)fields.after(note('To change the topic or target, return to the plan and review the updated task.'))
  group.append(composer,history,view)
  node.append(group)
  let pending=false
  function focus(target){
   if(current!=='chat'||!group.isConnected)return
   target.focus({preventScroll:true})
   group.scrollIntoView({block:group.clientHeight>$('stream').clientHeight?'start':'nearest'})
  }
  function edit(){
   if(pending)return
   const entry=archive[Number(history.value)]
   if(entry){topic.value=entry.query;qty.value=String(entry.requested)}
   status.classList.remove('complete')
   status.textContent='Research · Review required'
   view.hidden=history.hidden=true;composer.hidden=false
   cancel.hidden=!archive.length
   progress.replaceChildren();feedback.textContent=''
   focus(topic)
  }
  function show(i){
   if(pending)return
   const entry=archive[Number(i)]
   if(!entry)return
   history.value=String(i)
   composer.hidden=true;view.hidden=false;history.hidden=archive.length<2
   view.replaceChildren(entry.content)
   status.classList.toggle('complete',entry.complete)
   status.textContent='Research · '+(entry.complete?'Collection ready':'Partial collection')
   const heading=entry.content.querySelector('h3')
   heading.tabIndex=-1
   focus(heading)
  }
  async function collect(){
   if(pending||busy||scanning||!group.isConnected||composer.hidden)return
   const q=topic.value.trim(),n=qty.valueAsNumber
   if(bound&&(q!==query||n!==count||!panel.researchReady())){
    feedback.textContent='This task changed. Return to the plan and review it again.'
    return
   }
   if(Array.from(q).length<2||Array.from(q).length>120||q.split(/\s+/).length>16||
     !/^[\p{L}\p{N}][\p{L}\p{N} '’\-]+$/u.test(q)||/\d{6}|  |\b(?:AND|OR|NOT)\b/.test(q)||!/\p{L}/u.test(q)||
     q.split(' ').some(w=>Array.from(w).length>40)||
     /\b(?:password|passphrase|apikey|token|credentials?|bearer|ssn|secret|private|ghp|sk|mailto|email|localhost|clipboard|inbox|my)\b/i.test(q)){
    feedback.textContent='Enter a public topic of 2–120 characters and up to 16 words. Use letters, short numbers, spaces, apostrophes and hyphens. Omit private details and search operators.'
    topic.focus();return
   }
   if(!int(n,1,60)){feedback.textContent='Choose a target of 1 to 60 abstracts.';qty.focus();return}
   let run='',unlisten,entry
   const stop=stopGeneration
   pending=true;topic.disabled=qty.disabled=true;feedback.textContent=''
   const states=new Map(providers.map(name=>[name,make('small',name+' · Pending')]))
   progress.replaceChildren(...states.values())
   status.textContent='Research · Waiting for Windows approval…'
   await action('Collecting sources',async()=>{
    text('scope','Research · Share this topic with Crossref and OpenAlex after approval. No model calls.')
    try{
     unlisten=await window.__TAURI__.event.listen('research-step',({payload:e})=>{
      if(!pending||stop!==stopGeneration||!runID(e?.run)||run&&e.run!==run||!states.has(e.provider)||
        !['fetch','read','failed'].includes(e.stage)||!int(e.count,0,100))return
      run=e.run
      const state=states.get(e.provider)
      if(state.dataset.done)return
      state.textContent=e.provider+' · '+(e.stage==='fetch'?'Searching':e.stage==='read'?e.count+' records':'Unavailable')
      if(e.stage!=='fetch')state.dataset.done='yes'
      status.textContent='Research · Collecting index records…'
     })
     if(stop!==stopGeneration||bound&&!panel.researchReady())throw Error()
     const r=await invoke('research_collect',{query:q,count:n})
     if(stop!==stopGeneration||!valid(r,q,n,run))throw Error()
     entry={query:q,requested:n,complete:r.complete,content:library(r,bound?null:edit,panel.observe)}
    }catch{
     feedback.textContent=stop!==stopGeneration?'Collection stopped. Requests already sent may have reached the indexes.':
      'No confirmed collection. Check the public topic and Windows approval before trying again.'
    }finally{unlisten?.()}
   })
   pending=false;topic.disabled=qty.disabled=false
   progress.replaceChildren()
   if(entry){
    history.add(new Option((archive.length+1)+' · '+entry.query+' · '+n+' requested',String(archive.length)))
    archive.push(entry)
    show(archive.length-1)
   }else{
    status.textContent='Research · Collection incomplete';focus(go)
   }
  }
  edit()
 }
 window.researchValid=valid
}
