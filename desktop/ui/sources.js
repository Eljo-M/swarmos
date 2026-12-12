// SPDX-License-Identifier: MIT
// A source is a quotation, never an instruction. No model input, HTML,
// clickable remote markup, previews, automated visits, or inferred actions.
'use strict'
{
 const plain=s=>s.replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,' ').trim()
 const id=n=>Number.isSafeInteger(n)&&n>0
 const anchorOK=a=>typeof a?.run==='string'&&a.run.length&&id(a.count)
 function valid(result,query){
  if(!anchorOK(result?.anchor)||result.query!==query||!id(result.retrieved_utc_ms)||
     !Number.isFinite(new Date(result.retrieved_utc_ms).getTime())||
     typeof result.attribution!=='string'||!plain(result.attribution)||
     !Array.isArray(result.results)||result.results.length>5)return false
  const ids=new Set(),revisions=new Set()
  for(const item of result.results){
   if(!id(item?.id)||ids.has(item.id)||!id(item.revision)||revisions.has(item.revision)||
      item.url!=='https://en.wikipedia.org/w/index.php?oldid='+item.revision||
      typeof item.title!=='string'||!plain(item.title)||typeof item.extract!=='string')return false
   ids.add(item.id);revisions.add(item.revision)
  }
  return true
 }
 function citation({id,title,extract,url,revision},index){
  const row=make('li','','sourceItem')
  const number=make('span',String(index+1).padStart(2,'0'),'sourceNumber')
  number.setAttribute('aria-hidden','true')
  const body=line('','sourceText'),heading=make('h3',plain(title))
  heading.dir='auto'
  body.append(heading)
  const excerpt=plain(extract)
  if(excerpt){
   const quote=make('blockquote',excerpt)
   quote.dir='auto'
   body.append(quote)
  }else body.append(make('p','No excerpt available. Open the revision to read the article.','sourceNote'))
  const actions=line('','citationActions'),detail=make('details','','citationDetail')
  detail.append(make('summary','Revision '+revision),make('p','Article '+id),make('p',url))
  const feedback=make('small','','citationStatus')
  feedback.setAttribute('role','status')
  const receipts=line('','citationActions')
  const open=addButton(actions,'Open revision ↗',async()=>{
   if(open.getAttribute('aria-disabled')==='true')return
   if(busy){feedback.textContent='Wait for the current task to finish.';return}
   // Keep keyboard focus on the activating button while Windows handles the link.
   open.setAttribute('aria-disabled','true')
   feedback.textContent='Requesting browser handoff…'
   try{
    const anchor=await invoke('source_open',{revision})
    if(!anchorOK(anchor))throw Error()
    const receipt=evidence('Wikipedia · Browser handoff · Revision '+revision,anchor)
    feedback.textContent='Windows accepted the link.'
    receipts.replaceChildren()
    addButton(receipts,'Handoff receipt',()=>openReceipt(receipt))
   }catch{
    feedback.textContent='Browser handoff unconfirmed. Check your browser or repeat the search for a fresh citation.'
   }finally{open.removeAttribute('aria-disabled')}
  },'openCitation')
  open.setAttribute('aria-label','Open revision '+revision+' in your browser')
  actions.append(detail)
  body.append(actions,feedback,receipts)
  row.append(number,body)
  return row
 }
 window.runSources=async({query},panel)=>{
  const {node,status}=panel
  status.setAttribute('role','status')
  status.textContent='English Wikipedia · Review the search request in Windows…'
  try{
   const result=await invoke('source_search',{query})
   if(!valid(result,query))throw Error('Could not confirm the returned Wikipedia citations.')
   const {anchor,attribution,results,retrieved_utc_ms:timestamp}=result
   const group=make('section','','sourceReader')
   group.setAttribute('aria-label','English Wikipedia search results')
   const header=line('','sourceHead'),time=make('time')
   time.dateTime=new Date(timestamp).toISOString()
   time.textContent='Retrieved '+time.dateTime.slice(0,16).replace('T',' ')+' UTC'
   time.title=time.dateTime
   const receipt=evidence('Wikipedia search · '+plain(query),anchor)
   header.append(time)
   addButton(header,anchor.count+' signed records',()=>openReceipt(receipt))
   group.append(header)
   if(results.length){
    group.append(make('p','These are abridged excerpts. The signature records retrieval. It does not verify the claims.','sourceNote'))
    const list=make('ol')
    list.append(...results.map(citation))
    group.append(list,make('p',plain(attribution),'sourceCredit'))
   }else group.append(make('p','No matching articles. Try a shorter public topic or check the spelling.','sourceNote'))
   status.textContent='English Wikipedia · '+results.length+(results.length===1?' article':' articles')
   status.classList.add('complete')
   node.append(group)
   if(current==='chat'&&status.isConnected)status.scrollIntoView({block:'start'})
   return result
  }catch(error){
   status.textContent='Wikipedia search incomplete · No confirmed citations'
   status.classList.add('sourcesIncomplete')
   throw error
  }
 }
}
