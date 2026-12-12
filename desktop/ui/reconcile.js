// SPDX-License-Identifier: MIT
// Reconcile only the two sources selected in the native pickers. No paths,
// model prompts or external addresses are supplied from this renderer.
'use strict'
;(()=>{
 const formats=['USD','EUR','GBP','CAD','AUD','CHF','ALL']
 const output=['Reconciliation.xlsx','Brief.docx','Follow-up.eml']
 const kinds={matched:'Matched',variance:'Amount differs',duplicate:'Duplicate',statement_only:'Statement only',ledger_only:'Ledger only'}
 const parseAt={
  csv:t=>/^R([2-9]|[1-9]\d{1,2})$/.test(t)&&Number(t.slice(1))<=501,
  xlsx:t=>/^A([2-9]|[1-9]\d{1,2}):B\1$/.test(t)&&Number(t.slice(1,t.indexOf(':')))<=501,
  pdf:t=>/^P([1-9]|[12]\d|3[0-2]):L[1-9]\d{0,3}$/.test(t)&&bounded(Number(t.split('L')[1]),2,8192)
 }
 const hex=(v,n=64)=>typeof v==='string'&&v.length===n&&/^[a-f0-9]+$/.test(v)
 const bounded=(x,lo,hi)=>Number.isSafeInteger(x)&&x>=lo&&x<=hi
 const safe=(s,n)=>typeof s==='string'&&s.trim().length>0&&s.length<=n&&
  !/[\x00-\x08\x0b-\x0c\x0e-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/u.test(s)
 const money=s=>typeof s==='string'&&s!=='-0.00'&&/^-?(0|[1-9]\d{0,12})\.\d{2}$/.test(s)&&!s.includes('\n')
 const cents=s=>BigInt(s.replace('.',''))
 const source=(s,i)=>s&&(i?['xlsx','csv']:['pdf','csv']).includes(s.kind)&&safe(s.name,120)&&
  !/[<>:"/\\|?*\r\n\t]/.test(s.name)&&s.name.toLowerCase().endsWith('.'+s.kind)&&
  hex(s.hash)&&bounded(s.bytes,1,4194304)&&bounded(s.rows,1,500)
 function valid(r,q,run){
  if(!hex(r?.run,32)||run&&r.run!==run||!hex(r.approval)||!bounded(r.expires_utc_ms,Date.now()+1,Date.now()+300000)||
     r.decimal!==q.decimal||r.currency!==q.currency||!Array.isArray(r.sources)||r.sources.length!==2||!r.sources.every(source)||
     !Array.isArray(r.rows)||!bounded(r.rows.length,1,1000)||!safe(r.brief,4000)||!safe(r.email,4000)||!r.email.startsWith('Subject: ')||
     !r.totals||JSON.stringify(r.files)!==JSON.stringify(output))return false
  const t=r.totals,sums=[0n,0n],seen=[new Set(),new Set()]
  let previous='',matched=0
  for(const row of r.rows){
   if(typeof row?.reference!=='string'||!/^[A-Za-z0-9][A-Za-z0-9._-]{0,47}$/.test(row.reference)||
      row.reference<=previous||!Array.isArray(row.statement)||!Array.isArray(row.ledger))return false
   previous=row.reference
   const {statement:a,ledger:b}=row
   if(!a.length&&!b.length)return false
   for(const [i,entries] of [a,b].entries()){
    if(entries.length>500)return false
    for(const e of entries){
     const s=r.sources[i]
     if(!money(e?.amount)||typeof e.at!=='string'||!parseAt[s.kind](e.at)||seen[i].has(e.at)||
       s.kind!=='pdf'&&Number(e.at.slice(1).split(':')[0])>s.rows+1)return false
     seen[i].add(e.at);sums[i]+=cents(e.amount)
    }
   }
   const pair=a.length===1&&b.length===1
   if(pair?(!money(row.delta)||cents(row.delta)!==cents(a[0].amount)-cents(b[0].amount)):row.delta!==null)return false
   const status=a.length>1||b.length>1?'duplicate':!a.length?'ledger_only':!b.length?'statement_only':
    row.delta==='0.00'?'matched':'variance'
   if(row.status!==status)return false
   if(status==='matched')matched++
  }
  return [t.statement,t.ledger,t.delta].every(money)&&seen.every((s,i)=>s.size===r.sources[i].rows)&&
    cents(t.statement)===sums[0]&&cents(t.ledger)===sums[1]&&cents(t.delta)===sums[0]-sums[1]&&
    t.matched===matched&&t.exceptions===r.rows.length-matched
 }
 const shipped=(r,p)=>r?.anchor?.run===p.run&&r.anchor.v===1&&r.anchor.count===14&&receiptFields(r.anchor)&&
  r.folder==='reconcile-'+p.run&&r.mail==='unsent'&&Array.isArray(r.files)&&r.files.length===3&&
  r.files.every((f,i)=>f?.name===output[i]&&hex(f.hash)&&bounded(f.bytes,1,16777216))
 const summarize=row=>[row.reference,...(row.status==='duplicate'?['','','']:
   [row.statement[0]?.amount||'',row.ledger[0]?.amount||'',row.delta??'']),row.status]
 const officeInput=p=>({run:p.run,brief:p.brief,table:'reference\tstatement\tledger\tdelta\tstatus\n'+
  p.rows.map(row=>summarize(row).join('\t')+'\n').join('')})
 const put=(host,el)=>{host.append(el);return el}
 const item=(host,tag,text='',cls='')=>put(host,make(tag,text,cls))
 const block=(host,cls)=>item(host,'div','',cls)
 const actionButton=(host,label,fn,cls='')=>{const btn=addButton(host,label,fn,cls);btn.type='button';return btn}
 function select(host,label,values){
  const box=item(host,'label',label)
  const menu=item(box,'select')
  for(const [value,text] of values)menu.append(new Option(text,value))
  return menu
 }
 function section(host,title){
  const box=item(host,'details')
  item(box,'summary',title)
  return box
 }
 function reviewRows(host,r){
  const tools=block(host,'rcTools')
  const search=item(tools,'input')
  search.type='search';search.placeholder='Find a reference';search.setAttribute('aria-label','Find a reference')
  const filter=select(tools,'Show ',[['all','All references'],['exceptions','Exceptions'],...Object.entries(kinds)])
  filter.value=r.totals.exceptions?'exceptions':'all'
  const grid=block(host,'rcGrid')
  const bar=block(host,'rcPage')
  const move=delta=>{
   const target=page+delta
   if(target<0||target>=pageCount)return
   page=target;paint()
   grid.tabIndex=-1;grid.focus({preventScroll:true});grid.scrollIntoView({block:'start'})
  }
  const prev=actionButton(bar,'Previous',()=>move(-1))
  const label=item(bar,'small');label.setAttribute('role','status')
  const next=actionButton(bar,'Next',()=>move(1))
  let page=0,pageCount=0
  function paint(){
   const term=search.value.trim().toLowerCase()
   const rows=r.rows.filter(row=>row.reference.toLowerCase().includes(term)&&
    (filter.value==='all'||filter.value==='exceptions'&&row.status!=='matched'||row.status===filter.value))
   const first=page*8
   grid.replaceChildren()
   if(rows.length){
    const head=block(grid,'rcHeader')
    for(const h of ['Reference','Statement','Ledger','Difference'])item(head,'span',h)
   }
   for(const row of rows.slice(first,first+8)){
    const entry=item(grid,'details'),title=item(entry,'summary')
    const lead=item(title,'span','',row.status==='matched'?'rcOk':'rcException')
    item(lead,'b',row.reference);item(lead,'small',kinds[row.status])
    const value=entries=>entries.length>1?entries.length+' entries':entries[0]?.amount||'—'
    for(const [k,amount] of [['Statement',value(row.statement)],['Ledger',value(row.ledger)],['Difference',row.delta??'—']]){
     const cell=item(title,'span')
     item(cell,'small',k);item(cell,'span',amount)
    }
    for(const [i,items] of [row.statement,row.ledger].entries()){
     const entryName=i?'Ledger':'Statement'
     item(entry,'p',entryName+' · '+r.sources[i].name)
     item(entry,'pre',items.map(o=>o.at+'   '+o.amount).join('\n')||'No matching reference')
    }
   }
   pageCount=Math.ceil(rows.length/8)
   prev.hidden=next.hidden=pageCount<=1
   prev.dataset.end=String(!page);next.dataset.end=String(page+1>=pageCount)
   prev.disabled=!page;next.disabled=page+1>=pageCount
   label.textContent=rows.length?(first+1)+'–'+Math.min(rows.length,first+8)+' of '+rows.length:'No matching references'
  }
  search.oninput=filter.onchange=()=>{page=0;paint()}
  paint()
 }
 function draw(host,r){
  const totals=block(host,'rcTotals')
  for(const [key,caption] of [['statement','Statement'],['ledger','Ledger'],['delta','Difference']]){
   const stat=block(totals,'')
   item(stat,'small',caption+' · '+r.currency);item(stat,'strong',r.totals[key])
  }
  const summary=block(host,'rcSummary')
  item(summary,'b',r.totals.matched+' matched · '+r.totals.exceptions+(r.totals.exceptions===1?' exception':' exceptions'))
  item(summary,'p','Statement minus ledger, including all entries. Expand a reference to see source rows. Duplicate and missing references require manual review.')
  const info=section(summary,'Source files and hashes')
  item(info,'p','Review ID')
  item(info,'pre',r.approval)
  for(const [i,s] of r.sources.entries()){
   item(info,'p',(i?'Ledger':'Statement')+' · '+s.name+' · '+s.rows+' rows')
   item(info,'pre',s.hash)
  }
  reviewRows(host,r)
  const review=block(host,'rcReview')
  item(review,'p','All '+r.rows.length+' references go into the workbook, regardless of the filter. Verify the amounts against both originals.')
  for(const [name,t] of [['Brief.docx',r.brief],['Follow-up.eml · Unsent',r.email]]){
   const card=section(review,name)
   item(card,'pre',t)
  }
 }
 let pending=null,latest=null
 const instances=new Set()
 window.syncReconcile=()=>{
  for(const i of instances)if(i.node.isConnected)i.sync();else instances.delete(i)
 }
 window.resetReconcile=()=>{
  pending?.cancel('');pending=latest=null;instances.clear();window.clearReconcileOffice?.()
 }
 window.prepareReconcile=({node,work,status})=>{
  status.textContent='Reconcile a statement and ledger'
  const root=item(node,'section','','rc')
  root.setAttribute('aria-label','Statement and ledger')
  const setup=block(root,'rcSetup')
  item(setup,'h3','Compare by reference')
  item(setup,'p','Choose a statement (PDF or CSV), then a ledger (XLSX or CSV). Windows asks before reading both in isolated WSL. Originals stay unchanged. No model or network.')
  const choices=block(setup,'rcChoices')
  const currency=select(choices,'Currency ',formats.map(k=>[k,k]))
  const decimal=select(choices,'Decimal mark ',[['dot','Period · 12.34'],['comma','Comma · 12,34']])
  const guide=section(setup,'Input requirements')
  item(guide,'p','Use the headings Reference and Amount with 1–500 entries per file. References match exactly, including case. Use one currency, no symbols or thousands separators. No conversion or rounding.')
  item(guide,'p','PDF · Text only. Begin each page with “Reference Amount”. Check extracted text against the visible page.')
  item(guide,'p','XLSX · One visible, unfiltered sheet. Use plain text or General numbers. No formulas or macros.')
  item(guide,'p','CSV · Use a comma separator for 12.34 and a semicolon for 12,34.')
  const choose=actionButton(setup,'Choose two files…',read,'primary')
  const state=item(root,'p','','rcState')
  state.setAttribute('role','status')
  const preview=block(root,'rcPreview')
  const controls=block(root,'rcActions')
  const deadline=item(controls,'small')
  const change=actionButton(controls,'Start over',()=>{cancel('Choose files to review a new comparison.');choose.focus()})
  const save=actionButton(controls,'Review export…',savePlan,'primary')
  const receipt=block(root,'rcResult')
  let reviewed=null,closed=false,picking=false,timer,office=null
  function cancel(reason){
   clearTimeout(timer)
   if(pending===instance)pending=null
   reviewed=null
   controls.hidden=true
   if(!closed)setup.hidden=false
   preview.replaceChildren()
   state.textContent=reason
  }
  function same(p){
   return p&&p===reviewed&&p===pending?.plan&&p.stop===stopGeneration&&Date.now()<p.response.expires_utc_ms&&
    p.request.currency===currency.value&&p.request.decimal===decimal.value&&JSON.stringify(p.request.guest)===JSON.stringify(guest())
  }
  function sync(){
   if(reviewed&&!picking&&!same(reviewed))cancel('Review expired or settings changed. Choose the files again.')
   const inactive=!!busy||picking||scanning
   for(const b of root.querySelectorAll('.rcPage button'))b.disabled=inactive||b.dataset.end==='true'
   for(const el of [currency,decimal,choose,change])el.disabled=inactive||closed
   save.disabled=inactive||closed||!same(reviewed)
   if(office)office.disabled=inactive||latest!==instance
  }
  const instance={node,sync,cancel,get plan(){return reviewed}}
  instances.add(instance)
  decimal.onchange=currency.onchange=sync
  function focus(target){
   if(current==='chat'&&node.isConnected){
    target.tabIndex=-1;target.focus({preventScroll:true});target.scrollIntoView({block:'start'})
   }
  }
  async function observed(write,request){
   const stop=stopGeneration
   const names=write?output:['Statement','Ledger']
   const labels=write?{render:'Creating',verified:'Checked'}:{read:'Reading',parsed:'Parsed'}
   let run=write?request.response.run:null,live=true,off
   const stages=new Map()
   state.textContent=write?'Waiting for export approval…':'Select the statement first, then the ledger.'
   try{
    off=await window.__TAURI__.event.listen('reconcile-step',({payload:e})=>{
     if(!live||stop!==stopGeneration||!node.isConnected||!hex(e?.run,32)||run&&run!==e.run||
        !bounded(e.slot,0,names.length-1)||!Object.hasOwn(labels,e.stage))return
     run=e.run
     if(['verified','parsed'].includes(stages.get(e.slot)))return
     stages.set(e.slot,e.stage)
     state.textContent=names.flatMap((name,i)=>stages.has(i)?[name+' · '+labels[stages.get(i)]]:[]).join('    ')
    }).catch(()=>null)
    if(stop!==stopGeneration||current!=='chat'||!node.isConnected)throw Error('Stopped')
    if(write&&!same(request))throw Error('Expired')
    const value=write?await invoke('reconcile_export',{approval:request.response.approval}):
     await invoke('reconcile_preview',request)
    if(stop!==stopGeneration||!node.isConnected)throw Error('Stopped')
    if(write){
     if(!shipped(value,request.response))throw Error('Invalid')
    }else if(value!==null&&(!valid(value,request,run)||JSON.stringify(request.guest)!==JSON.stringify(guest())))throw Error('Invalid')
    return value
   }finally{live=false;off?.()}
  }
  async function read(){
   if(choose.disabled||closed||picking||busy||current!=='chat'||!node.isConnected)return
   const request={guest:guest(),decimal:decimal.value,currency:currency.value}
   if(!formats.includes(request.currency)||!['dot','comma'].includes(request.decimal))return
   if(pending&&pending!==instance)pending.cancel('A newer comparison replaced this review.')
   cancel('');picking=true;sync()
   const stop=stopGeneration
   await action('Reading statement and ledger',async()=>{
    try{
     const response=await observed(false,request)
     if(!response){state.textContent='Selection cancelled. Nothing was exported.';return}
     if(request.currency!==currency.value||request.decimal!==decimal.value)throw Error('Changed')
     draw(preview,response)
     reviewed={response,request,stop}
     pending=instance
     setup.hidden=true;controls.hidden=false
     state.textContent='Review all differences before creating files.'
     deadline.textContent='New folder · Reconciliation.xlsx, Brief.docx and an unsent Follow-up.eml · Review by '+
      new Date(response.expires_utc_ms).toLocaleTimeString()
     timer=setTimeout(sync,Math.max(0,response.expires_utc_ms-Date.now()+1))
     focus(preview)
    }catch(e){
     cancel(stop!==stopGeneration?'Reading stopped. Nothing was exported.':
      /cancel|declin/i.test(String(e))?'Reading cancelled. Nothing was exported.':
      /guest|wsl|distro|linux|bwrap/i.test(String(e))?'Check the WSL setup in Computers and choose the files again.':
      'Could not confirm both files. Check the format, decimal mark and row limits in Input requirements.')
    }
   })
   picking=false;sync()
  }
  async function savePlan(){
   const p=reviewed
   if(busy||closed||picking||current!=='chat'||!node.isConnected||save.disabled)return
   if(!same(p)){cancel('Review expired. Choose the files again.');return}
   clearTimeout(timer);picking=true;sync()
   const stop=stopGeneration
   await action('Exporting reconciliation',async()=>{
    try{
     const done=await observed(true,p)
     const record=evidence('Statement reconciliation',done.anchor)
     reviewed=null;pending=null;closed=true;controls.hidden=true
     status.textContent='Three files checked · Email unsent'
     state.textContent='Exported locally. No email was sent or opened.'
     const files=section(receipt,'Saved files and hashes')
     for(const f of done.files){item(files,'p',f.name+' · '+f.bytes.toLocaleString()+' bytes');item(files,'pre',f.hash)}
     const actions=block(receipt,'rcActions')
     actionButton(actions,'Open folder ↗',()=>{if(!busy)reveal(done.folder)},'primary')
     actionButton(actions,'View receipt',()=>openReceipt(record))
     window.clearReconcileOffice?.()
     latest=instance;window.syncReconcile()
     if(p.response.rows.length<=100&&window.stageReconcileOffice){
      const source=officeInput(p.response)
      office=actionButton(actions,'Use installed Office',()=>{
       if(!busy&&latest===instance&&node.isConnected)window.stageReconcileOffice(source)
      })
      item(receipt,'p','Optional · Review a separate Excel or Word copy in Use this PC. Only the latest export is available there.')
     }else if(p.response.rows.length>100)item(receipt,'p','Use the saved workbook for more than 100 references.')
     focus(receipt)
    }catch(e){
     cancel(stop!==stopGeneration?'Export stopped. Partial files may remain. Check Saved files before retrying.':
      /decline|cancel/i.test(String(e))?'Export cancelled. Review the files again before retrying.':
      'Export unconfirmed. Partial files may remain. Check Saved files before retrying.')
    }
   })
   picking=false;sync()
  }
  controls.hidden=true;sync();focus(setup)
 }
})()
