// SPDX-License-Identifier: MIT
// Only opaque window and control ids returned by the native inspector can be
// previewed. Text from Chat is a filter or an editable draft, never authority.
'use strict'
{
 const verbs={invoke:'Activate',select:'Select',expand:'Expand',collapse:'Collapse',toggle:'Toggle',write:'Replace text'}
 const labels={verified:'Verified',unknown:'Unconfirmed · Check the app before retrying',failed:'Failed',stopped:'Stopped'}
 const npStates={ready:'Available',running:'Already open · Close Notepad and check again',missing:'Not detected'}
 const selectedScreen=()=>displayReady()?(targetDisplay||displays[0]):null
 const screenId=d=>d?layoutKey([d]):''
 const status=s=>text('accessStatus',s)
 const normalized=s=>s.replace(/\r\n?/g,'\n')
 const plain=s=>typeof s==='string'?s.replace(/[\u0000-\u001f\u007f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�'):''
 const name=w=>plain(w.app)+(w.title?' · '+plain(w.title):'')
 const hosted=w=>/^(?:dotnet|pythonw?|pyw?|pypyw?|node(?:js)?|java(?:w|ws)?|rubyw?|perl|php(?:-cgi)?|lua(?:jit)?|wscript|cscript|powershell(?:_ise)?|pwsh|deno|bun|mshta|rundll32|autohotkey(?:u|a)?|autoit|msbuild|mono(?:-sgen)?|julia|cmd|conhost|electron|csi|fsi|tclsh|wish|rscript)[0-9._-]*$/i.test(w?.app||'')
 const sameWindow=(a,b)=>a&&b&&a.id===b.id&&a.app===b.app&&(a.title||'')===(b.title||'')
 // Selected text stays inside the verified companion. No excerpt reaches this page.
 const comparison=make('details','','selectionCompare')
 comparison.id='selectionCompare';comparison.hidden=true
 const selectionPickers=[make('select'),make('select')]
 comparison.append(make('summary','Compare selected text in two editors'),
  make('p','Select one short, non-sensitive passage in each editor. Approve each read, then switch to that editor and keep the entire selection visible.'))
 const chooser=make('div')
 selectionPickers.forEach((el,i)=>{
  const title=i?'Second editor':'First editor'
  const label=make('label',title)
  el.id=i?'selectionRight':'selectionLeft'
  el.setAttribute('aria-label',title)
  el.onchange=()=>lockSelection()
  label.append(el);chooser.append(label)
 })
 comparison.append(chooser,make('p','Exact text only, including spaces and line endings. Up to 4 KiB and 32 lines per selection. Only sizes and the result are recorded. No clipboard or model access.'))
 const compareButton=addButton(comparison,'Review selected text comparison',compareSelection)
 compareButton.id='compareSelections'
 $('accessWindows').after(comparison)
 function editors(){
  return windows.filter(w=>/^notepad(?:\+\+)?$/i.test(w.app)&&
   !windows.some(other=>other!==w&&name(w).toLowerCase()===name(other).toLowerCase()))
 }
 function offerSelection(){
  const choices=editors()
  comparison.hidden=choices.length<2
  comparison.open=false
  for(const el of selectionPickers){
   el.replaceChildren()
   for(const w of [null,...choices]){
    const option=make('option',w?name(w):'Choose a window')
    option.value=w?w.id:''
    el.append(option)
   }
   el.value=''
  }
  lockSelection()
 }
 function lockSelection(){
  const [a,b]=selectionPickers.map(el=>el.value)
  const wait=!!busy||scanning||readingDisplays||!selectedScreen()||comparison.hidden||!!inspection||Date.now()>=listUntil
  for(const el of selectionPickers)el.disabled=wait
  compareButton.disabled=wait||!a||!b||a===b
 }
 async function compareSelection(){
  lockSelection()
  if(compareButton.disabled||!comparison.open||current!=='pc')return
  const [left,right]=selectionPickers.map(el=>el.value)
  const ids=new Set(editors().map(w=>w.id))
  if(!ids.has(left)||!ids.has(right))return
  const valid=(o,id)=>o?.id===id&&Number.isSafeInteger(o.bytes)&&o.bytes>0&&o.bytes<=4096&&
   Number.isSafeInteger(o.lines)&&o.lines>0&&o.lines<=Math.min(32,o.bytes)
  await windowsTask('Review both reads in Windows. Switch to each editor after approval.',async(d,check)=>{
   try{
    const result=await invoke('selection_compare',{left,right})
    check()
    const {left:a,right:b,equal,anchor}=result
    if(selectionPickers[0].value!==left||selectionPickers[1].value!==right||Date.now()>=listUntil||
       !valid(a,left)||!valid(b,right)||typeof equal!=='boolean'||equal&&(a.bytes!==b.bytes||a.lines!==b.lines)||
       anchor?.v!==1||anchor.count!==4||!/^[0-9a-f]{32}$/.test(anchor.run||'')||!receiptFields(anchor))
     throw Error('Invalid comparison')
    proof('Compare selected text',anchor)
    const size=o=>o.bytes+' bytes · '+o.lines+(o.lines===1?' line':' lines')
    text('pcResult',(equal?'Selections match exactly':'Selections differ')+' · First '+size(a)+' · Second '+size(b))
   }catch(error){
    text('pcResult',/declined|stopped|interrupt/i.test(String(error))?'Comparison cancelled. No result.':
     'Comparison unavailable. Keep both selections visible and unchanged. The editor must support Windows text selection and visibility checks.')
   }finally{resetList('Find windows again before another comparison.')}
  })
 }
 const readers=window.bindParallelAccess?.({windowsTask,resetList,proof,name,sameWindow,selectedScreen})
 let compareRequested=false,arrangeRequested=false
 const arrangeHint='Choose Find windows, select two to four resizable windows, then Preview layout.'
 const arrangeFirst='Choose a display to arrange two to four windows.'
 const compareHint='Choose Find windows, then select two to four windows for a read-only comparison.'
 const displayFirst='Choose a display to find open windows.',compareFirst='Choose a display to compare two to four windows.'
 const readAnchor=a=>a?.v===1&&a.count===2&&/^[a-f0-9]{32}$/.test(a.run||'')&&
  receiptFields(a)
 const position=c=>[c.x,c.y].every(Number.isSafeInteger)?'('+c.x+', '+c.y+')':''
 const markerLabel=make('label','','accessMarker'),marker=make('input')
 marker.type='checkbox';marker.id='accessMarker';marker.checked=false
 markerLabel.append(marker,make('span','Briefly mark the verified control on this display'))
 $('accessWrite').after(markerLabel)
 function markerResult(p,result){
  const m=result.marker
  if(!p.marker||result.status!=='verified'){
   if(m!=null)throw Error('Unexpected marker record. Check the app before retrying.')
   return ''
  }
  if(result.anchor?.v!==1||result.anchor.count!==5||!/^[a-f0-9]{32}$/.test(result.anchor.run||'')||!receiptFields(result.anchor))
   throw Error('Missing marker receipt. Check the app before retrying.')
  const missing={moved:'Control moved or changed',covered:'Control or marker area unavailable',
   unconfirmed:'Marker visibility unconfirmed',unavailable:'Marker unavailable'}
  if(m&&Object.hasOwn(missing,m.state)&&m.elapsed_ms===0&&m.x==null&&m.y==null)
   return ' · '+missing[m.state]
  if(!m||!['painted','interrupted'].includes(m.state)||!Number.isSafeInteger(m.elapsed_ms)||
     m.elapsed_ms<(m.state==='painted'?380:0)||m.elapsed_ms>24500||
     !position(m)||m.x!==p.control.x||m.y!==p.control.y)
   throw Error('Could not verify the marker record. Check the app before retrying.')
  return ' · '+(m.state==='painted'?'Marker painted':'Marker interrupted')+' '+position(m)+' · '+m.elapsed_ms+' ms'
 }
 const limit=180000
 let windows=[],inspection=null,choice=null,screen='',due=0,expiry=0,approval=null,revision=0,listUntil=0
 const eligibleFrame=w=>/^(calculatorapp|calculator|clock|time|mspaint|paint)$/i.test(w?.app||'')
 const diagnostic=make('div','','accessHead')
 diagnostic.hidden=true
 const detail=make('small','Local diagnostic only. One visible frame is checked and discarded. No model sees it. After approval, switch to this window within 10 seconds.')
 detail.id='frameScope'
 diagnostic.append(detail)
 const frameButton=addButton(diagnostic,'Check one frame',checkFrame)
 frameButton.id='checkFrame'
 frameButton.setAttribute('aria-describedby','frameScope')
 $('accessTitleText').after(diagnostic)
 const exact=make('div','','accessHead')
 exact.hidden=true
 const hint=make('small','Check for one exact control name in this window. Read-only.')
 hint.id='exactScope'
 exact.append(hint)
 const exactButton=addButton(exact,'Check exact match',checkExact)
 exactButton.id='checkExact'
 exactButton.setAttribute('aria-describedby','exactScope')
 $('accessIntent').after(exact)
 const exactLabel=s=>typeof s==='string'&&s.length<=48&&/^[A-Za-z]+(?: [A-Za-z]+)*$/.test(s)&&!/[^A-Za-z ]/.test(s)
 const exactEntries=(scope,s)=>scope&&exactLabel(s)?scope.controls.filter(c=>
  exactLabel(c.label)&&c.label.toLowerCase()===s.toLowerCase()):[]
 let npStatus='',npChecking=false,npActive=false,npLast=-1
 let linked=null,linkTimer
 const linkInfo=$('notepadLinked')
 const returnToPlan='Return to the task plan and review the Calculator result again.'
 window.clearLinkedResult=()=>{
  if(!linked)return
  clearTimeout(linkTimer)
  const field=$('notepadText')
  field.value=linked.previous;field.readOnly=false
  linked=null;linkInfo.hidden=true;linkInfo.textContent=''
  if(approval?.result)clearApproval()
  sync()
 }
 const draft=()=>$('notepadText').value
 const safeDraft=()=>draft().trim()&&draft().length<=16000&&!/[\u0000-\u0008\u000b-\u001f\u007f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/.test(draft())
 const write=()=>choice?.action==='write'?$('accessText').value:''
 const safeWrite=()=>{
  const s=write()
  return s&&s===s.trim()&&/^[\p{L}\p{M}\p{Nd} ,.-]+$/u.test(s)&&!/(\p{Nd}{6}|[\p{L}\p{Nd}]\.[\p{L}])/u.test(s)&&new TextEncoder().encode(s).length<=512
 }
 function clearApproval(){
  clearTimeout(expiry);approval=null
  if($('accessConfirm').open)$('accessConfirm').close()
  $('accessPlan').replaceChildren();$('approveAccess').disabled=true
 }
 function deselect(){
  clearApproval();choice=null
  marker.checked=false
  $('accessSelection').hidden=true
  $('accessText').value=''
  for(const b of $('accessControls').children)b.setAttribute('aria-pressed','false')
 }
 function resetWindow(){
  comparison.hidden=true;comparison.open=false
  for(const el of selectionPickers)el.replaceChildren()
  readers?.clear()
  deselect();inspection=null
  exact.hidden=true;exactButton.disabled=true
  diagnostic.hidden=true;frameButton.disabled=true
  $('accessInspection').hidden=true
  $('accessQuery').parentElement.hidden=$('accessWindows').hidden=false
  $('accessControls').replaceChildren()
  for(const id of ['accessName','accessTitleText','accessSelected','accessState'])text(id,'')
 }
 function resetList(message){
  revision++;clearTimeout(due);resetWindow();windows=[];screen='';listUntil=0
  $('accessWindows').replaceChildren()
  status(message||'Window names and controls stay on this PC.')
 }
 function expireSoon(){
  clearTimeout(due)
  due=setTimeout(()=>{if(!busy&&screen)resetList('Window list expired. Find windows again.')},Math.max(0,listUntil-Date.now()))
 }
 function sync(){
  const d=selectedScreen(),waiting=!!busy||scanning
  if(screen&&!readingDisplays&&screen!==screenId(d))resetList('Display changed. Find windows again.')
  if(screen&&!waiting&&Date.now()>=listUntil)resetList('Window list expired. Find windows again.')
  for(const el of document.querySelectorAll('#access button,#access input,#notepad button,#notepad textarea'))el.disabled=waiting
  diagnostic.hidden=!eligibleFrame(inspection?.window)
  exact.hidden=!exactEntries(inspection,$('accessIntent').value).length||!!choice
  exactButton.disabled=exact.hidden||waiting||readingDisplays||!d||Date.now()>=listUntil||!!approval
  frameButton.disabled=diagnostic.hidden||waiting||readingDisplays||!d||Date.now()>=listUntil||!!approval
  $('findWindows').disabled=waiting||!d
  if(!d&&!readingDisplays&&!windows.length)status(arrangeRequested?arrangeFirst:compareRequested?compareFirst:displayFirst)
  else if(d&&[displayFirst,compareFirst,arrangeFirst].includes($('accessStatus').textContent))status(arrangeRequested?arrangeHint:compareRequested?compareHint:'Window names and controls stay on this PC.')
  $('accessPreview').disabled=waiting||!d||!choice||choice.action==='write'&&!safeWrite()
  $('notepadRefresh').disabled=waiting||npChecking
  $('notepadPreview').disabled=waiting||npChecking||npStatus!=='ready'||!d||!safeDraft()
  text('notepadStatus',npChecking?'Checking…':npStatus==='ready'&&!d?'Choose a display':npStates[npStatus]||'Check Notepad before reviewing the draft.')
  $('approveAccess').disabled=waiting||!approval||!d||approval.expires_utc_ms<=Date.now()
  readers?.lock(waiting||readingDisplays||!d||!!inspection||Date.now()>=listUntil)
  lockSelection()
 }
 const baseSync=window.syncConnections,baseLeave=window.leaveOffice,baseOffice=window.openOffice
 window.syncConnections=()=>{baseSync?.();sync()}
 window.leaveOffice=()=>{baseLeave?.();arrangeRequested=compareRequested=false;resetList();$('accessIntent').value='';$('accessQuery').value=''}
 const goto=id=>{$(id).scrollIntoView({block:'nearest'});$(id).focus({preventScroll:true})}
 window.openOffice=(...args)=>{baseOffice(...args);goto('officeRefresh')}
 window.openAccess=({query='',action='',compare=false,arrange=false}={})=>{
  if(busy)return
  tab('pc');resetList()
  arrangeRequested=arrange===true
  compareRequested=compare===true||arrangeRequested
  if(compareRequested)status(arrangeRequested?arrangeHint:compareHint)
  $('accessQuery').value=plain(query).slice(0,140)
  $('accessIntent').value=plain(action).slice(0,140)
  sync();goto($('findWindows').disabled?'display':'findWindows')
 }
 window.openNotepad=({text:value='',result}={})=>{
  if(busy)return false
  if(result!==undefined&&(value||!result||typeof result.text!=='string'||!/^(?:0|[1-9]\d{0,11}|-[1-9]\d{0,5})$/.test(result.text)||
   !/^[a-f0-9]{32}$/.test(result.anchor?.run)||result.anchor.count!==1||
   !Number.isInteger(result.source)||!Number.isInteger(result.slot)||result.source<0||result.source>=result.slot||result.slot>5||
   !Number.isSafeInteger(result.expires_utc_ms)||result.expires_utc_ms<=Date.now()||result.expires_utc_ms>Date.now()+120000))return false
  window.clearLinkedResult()
  tab('pc')
  const field=$('notepadText')
  if(result){
   linked={run:result.anchor.run,text:result.text,until:result.expires_utc_ms,previous:field.value}
   field.readOnly=true;field.value=result.text
   linkInfo.textContent='Calculator result from task '+(result.source+1)+' · Read-only for task '+(result.slot+1)+'. '
   addButton(linkInfo,'Return to manual draft',()=>window.clearLinkedResult())
   linkInfo.hidden=false
   linkTimer=setTimeout(()=>{
    window.clearLinkedResult()
    if(!npActive)text('pcResult',returnToPlan)
   },Math.max(0,linked.until-Date.now()))
  }else if(value&&value!==field.value){
   if(field.value&&!confirm('Replace the current Notepad draft in SwarmOS?'))return false
   field.value=normalized(value)
  }
  $('notepad').open=true
  sync();goto('notepadText')
  return true
 }
 $('toNotepad').onclick=()=>window.openNotepad()
 $('toOffice').onclick=()=>goto('officeRefresh')
 $('toCalc').onclick=()=>goto('expr')
 const search=(id,items)=>$(id).value.toLocaleLowerCase().trim().split(/\s+/).every(t=>items.toLocaleLowerCase().includes(t))
 function row(list,label,detail,call,verb){
  const btn=addButton(list,'',call,'accessRow')
  const title=make('span')
  title.append(make('b',label),make('small',detail))
  btn.append(title,make('span',verb,'accessVerb'))
  return btn
 }
 function showWindows(){
  const box=$('accessWindows')
  box.replaceChildren()
  const matches=windows.filter(w=>search('accessQuery',name(w)))
  readers?.list(windows,matches)
  for(const w of matches)row(box,plain(w.app),plain(w.title)||'Title hidden',()=>inspect(w),hosted(w)?'Read only':'Inspect')
  status(!windows.length?'No eligible windows found. Open an app on this display and try again.':
   matches.length?matches.length+' available · Inspect reads visible control names locally.':'No matches. Try a shorter app name.')
  if(compareRequested){
   if(windows.length>=2){
    readers?.open()
    if(arrangeRequested)status('Select two to four windows below, then choose Preview layout.')
    arrangeRequested=compareRequested=false
   }
   else status('Keep two or more different apps visible on this display, then refresh windows.')
  }
  text('findWindows','Refresh windows');sync()
 }
 const alreadySelected=c=>['TabItem','RadioButton'].includes(c?.role)&&c.state==='selected'&&Array.isArray(c.actions)&&!c.actions.length
 const validActions=c=>Array.isArray(c.actions)&&(c.state==='selected'?alreadySelected(c):
  c.actions.length===1&&Object.hasOwn(verbs,c.actions[0]))
 function showControls(verified=null){
  deselect()
  const box=$('accessControls')
  box.replaceChildren()
  if(!inspection)return
  const w=inspection.window
  text('accessName',plain(w.app));text('accessTitleText',plain(w.title)||'Title hidden')
  if(hosted(w)){
   text('accessTitleText','Read only · The signature identifies the host executable. It does not authenticate the code running inside.')
   for(const c of inspection.controls){
    if(verified&&c!==verified)continue
    if(!verified&&!search('accessIntent',[c.label,c.role,c.state].join(' ')))continue
    const item=make('div','','accessRow')
    item.append(make('b',plain(c.label)),make('small',[plain(c.role),plain(c.state),position(c)].filter(Boolean).join(' · ')))
    box.append(item)
   }
   status(box.childElementCount+' visible · No actions available for this host.')
   sync()
   return
  }
  let readOnly=0
  for(const c of inspection.controls){
   if(verified&&c!==verified)continue
   if(alreadySelected(c)){
    if(!verified&&!search('accessIntent',[c.label,c.role,c.state].join(' ')))continue
    const item=make('div','','accessRow')
    item.append(make('b',plain(c.label)),make('small',[plain(c.role),'Selected · Read only',position(c)].filter(Boolean).join(' · ')))
    box.append(item)
    readOnly++
    continue
   }
   for(const op of c.actions){
    if(!Object.hasOwn(verbs,op)||(!verified&&!search('accessIntent',[c.label,c.role,c.state,op,verbs[op]].join(' '))))continue
    const b=row(box,plain(c.label),[verified?'Exact match':'',plain(c.role),plain(c.state),position(c)].filter(Boolean).join(' · '),()=>{
     deselect();choice={control:c,action:op};b.setAttribute('aria-pressed','true')
     $('accessSelection').hidden=false
     text('accessSelected',verbs[op]+' · '+plain(c.label))
     text('accessState',plain(c.role)+(c.state?' · '+plain(c.state):''))
     $('accessWrite').hidden=op!=='write'
     text('accessImpact','One action in '+plain(w.app)+'. Keep the control visible.')
     sync();goto(op==='write'?'accessText':'accessPreview')
    },verbs[op])
    b.setAttribute('aria-pressed','false')
   }
  }
  status(box.childElementCount>readOnly?(box.childElementCount-readOnly)+' available · Select a control to review its action.':
   readOnly?'Already selected · No action required.':
   inspection.controls.length?'No matching controls. Shorten your search.':
    eligibleFrame(w)?'No supported actions. You can still request a local frame check.':'No supported controls. Choose another window or refresh the list.')
  sync()
 }
 async function checkExact(){
  if(exactButton.disabled||busy||readingDisplays||scanning||current!=='pc'||!inspection||approval||choice)return
  const scope=inspection,w=scope.window,label=$('accessIntent').value,rev=revision,generation=stopGeneration
  const matches=exactEntries(scope,label)
  if(!matches.length)return
  const fresh=()=>scope===inspection&&rev===revision&&current==='pc'&&generation===stopGeneration&&
   screen&&screen===screenId(selectedScreen())&&windows.some(item=>sameWindow(item,w))&&
   label===$('accessIntent').value&&Date.now()<listUntil&&!choice&&!approval
  await action('Checking the control name',async()=>{
   resetActivity()
   try{
    if(!await refreshDisplays(true)||!fresh())throw Error('Selection changed')
    const p=await invoke('access_propose',{target:w.id,label})
    if(!fresh()||!sameWindow(w,p?.window)||!readAnchor(p.anchor))throw Error('Window changed')
    const c=matches[0],v=p.control
    if(v!==null&&(matches.length!==1||!v||!['id','role','label','state','x','y'].every(k=>c[k]===v[k])||
       !position(c)||!validActions(v)||v.actions.length!==c.actions.length||v.actions[0]!==c.actions[0]))throw Error('Control changed')
    proof('Check exact Windows control',p.anchor)
    // The observed match narrows the list. Deliberate row selection,
    // review, native confirmation and foreground handoff remain separate.
    showControls(v?c:null)
    if(!hosted(w))status(alreadySelected(v)?'Exact match · Already selected.':v?'One exact match. Select it to review the action.':
     'No unique match. Check the control names in the app before selecting one.')
    text('pcResult',v?'Exact match · '+plain(c.label)+' · No action taken':'No unique match · No action taken')
   }catch{
    if(current==='pc'&&rev===revision){
     resetList('Could not verify this control. Find windows again.')
     text('pcResult','Control check stopped · No action taken')
    }
   }
  })
 }
 function proof(title,anchor){
  if(!anchor?.run)throw Error('Missing Windows receipt. Check the app directly.')
  const record=evidence(title,anchor)
  $('pcReceipt').hidden=false;$('pcReceipt').onclick=()=>openReceipt(record)
  return record
 }
 function frameError(err){
  const message=String(err)
  if(/declined|approval unavailable/i.test(message))return 'Frame check cancelled. Approval was not granted.'
  if(/stopped|interrupted/i.test(message))return 'Frame check stopped. No result was accepted.'
  if(/protected|signature|eligible|private|sensitive/i.test(message))return 'Frame check blocked. Only eligible signed apps without sensitive or editable fields can be checked.'
  if(/megapixels|one display/i.test(message))return 'Fit the window on one display and keep it below 4.2 megapixels.'
  if(/changed|expired|activate|obscured|timed out/i.test(message))return 'Select the window again and keep it fully visible in front after approval.'
  return 'Windows could not verify this frame. No diagnostic result was accepted.'
 }
 async function checkFrame(){
  if(frameButton.disabled||busy||readingDisplays||scanning||current!=='pc'||!inspection||approval)return
  const scope=inspection,w=scope.window,rev=revision,generation=stopGeneration
  const fresh=()=>scope===inspection&&rev===revision&&current==='pc'&&generation===stopGeneration&&
   screen&&screen===screenId(selectedScreen())&&windows.some(item=>sameWindow(item,w))&&eligibleFrame(w)&&Date.now()<listUntil
  if(!fresh()){resetList('Window list expired. Find windows again.');return}
  deselect()
  await action('Checking window frame',async()=>{
   resetActivity()
   text('pcResult','After approval, switch to '+plain(w.app)+' within 10 seconds. Keep the window fully visible.')
   let message
   try{
    if(!await refreshDisplays(true)||!fresh())throw Error('Selection changed')
    // Only an existing opaque native reference crosses IPC. The native
    // confirmation is compulsory. No image, model request or action payload.
    const result=await invoke('capture_once',{target:w.id})
    if(!fresh())throw Error('Selection changed')
    const {app,width,height,sha256,anchor}=result||{}
    const digest=s=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s)
    if(app!==w.app||!Number.isInteger(width)||!Number.isInteger(height)||width<100||height<60||
     width>4096||height>4096||width*height>4194304||!digest(sha256)||
     !readAnchor(anchor))throw Error('Missing evidence')
    proof('Local frame check · '+plain(w.app),anchor)
    $('hostDetails').hidden=false
    $('hostLog').prepend(line('RGBA frame · SHA-256 '+sha256,'entry'))
    message=plain(w.app)+' · '+width+' × '+height+' px checked locally. Pixels discarded. No model or control used.'
   }catch(err){message=frameError(err)}
   if(current==='pc'&&rev===revision){
    resetList(message)
    text('pcResult',message)
   }
  })
 }
 function windowsTask(message,fn){
  if(busy||!selectedScreen())return
  const stop=stopGeneration,d=selectedScreen(),rev=revision
  const check=()=>{
   if(rev!==revision||current!=='pc'||stop!==stopGeneration||screenId(d)!==screenId(selectedScreen()))
    throw Error('Windows selection changed or stopped. Review the display and start again.')
  }
  return action('Controlling Windows',async()=>{
   resetActivity();text('pcResult',message)
   try{
    if(!await refreshDisplays(true))throw Error('Check the selected display and start again.')
    check();await fn(d,check)
   }catch(e){text('pcResult','Unconfirmed · Check Windows before retrying');throw e}
  })
 }
 $('accessQuery').oninput=()=>{if(windows.length)showWindows()}
 $('accessIntent').oninput=()=>showControls()
 $('accessText').oninput=$('notepadText').oninput=()=>{clearApproval();sync()}
 $('accessBack').onclick=()=>{resetWindow();showWindows();offerSelection();goto('accessQuery')}
 $('findWindows').onclick=()=>{
  if(busy)return
  resetList('Looking for windows…')
  windowsTask('Reading open windows…',async(d,check)=>{
   const expires=Date.now()+limit
   const result=await invoke('access_list',{display:d})
   check()
   if(!Array.isArray(result?.windows)||result.windows.some(w=>!w?.id||!w.app)||new Set(result.windows.map(w=>w.id)).size!==result.windows.length)
    throw Error('Could not verify the window list.')
   proof('Read window list',result.anchor)
   windows=result.windows;screen=screenId(d);listUntil=expires;expireSoon();showWindows()
   offerSelection()
   text('pcResult',windows.length+' windows found · No action taken')
  })?.then(()=>{if(!screen)status('Could not list windows. Check the selected display and try again.')})
 }
 function inspect(w){
  if(busy||!windows.includes(w))return
  resetWindow()
  windowsTask('Inspecting controls…',async(d,check)=>{
   const p=await invoke('access_inspect',{target:w.id})
   check()
   if(!sameWindow(w,p?.window)||!Array.isArray(p.controls)||p.controls.some(c=>!c?.id||!c.label||!Array.isArray(c.actions)||
      (c.state==='selected'&&!alreadySelected(c)))||
      new Set(p.controls.map(c=>c.id)).size!==p.controls.length)throw Error('This window changed. Refresh and inspect it again.')
   proof('Inspect Windows controls',p.anchor)
   // An unknown action is unavailable. Never drop valid siblings or offer a
   // known verb from a mixed, malformed action list.
   inspection={...p,controls:p.controls.filter(validActions)};expireSoon()
   $('accessInspection').hidden=false;$('accessQuery').parentElement.hidden=$('accessWindows').hidden=true
   showControls();text('pcResult',p.controls.length+' controls inspected · No action taken')
  })?.then(()=>{if(inspection&&current==='pc')goto('accessIntent')})
 }
 async function checkNotepad(){
  if(busy||npChecking)return
  npChecking=true;npStatus='';sync()
  try{
   const p=await invoke('notepad_status')
   if(Object.hasOwn(npStates,p?.notepad))npStatus=p.notepad
  }catch{npStatus=''}
  finally{npChecking=false;sync()}
 }
 $('notepadRefresh').onclick=checkNotepad
 $('notepad').ontoggle=()=>{if($('notepad').open)checkNotepad()}
 const details=()=>$('display').selectedOptions[0]?.textContent||'Selected display'
 function review(p,kind,d){
  if(!/^[a-f0-9]{64}$/.test(p?.approval)||!Number.isSafeInteger(p.expires_utc_ms)||p.expires_utc_ms<=Date.now())
   throw Error('Preview expired or incomplete. Review again.')
  const note=kind==='notepad'
  const box=$('accessPlan')
  text('accessConfirmTitle',note?'Review Notepad draft':'Review one Windows action')
  box.replaceChildren(line(details()))
  if(note){
   if(p.result)box.append(line('Verified Calculator result · Windows will ask before opening Notepad.'))
   box.append(make('b','Windows Notepad · Unsaved draft'),make('pre',p.text),make('b','New workspace'),
    make('pre',[p.folder,p.filename,p.snapshot].join('\n')),
    line('Opening Notepad can take focus or restore tabs. The new draft file stays empty until you save it. SwarmOS saves a separate copy of the checked text in Verified.txt.'))
  }else{
   box.append(make('b',name(p.window)),line(verbs[p.action]+' · '+plain(p.control.label)),
    line([plain(p.control.role),plain(p.control.state),position(p.control)].filter(Boolean).join(' · ')))
   if(p.action==='write')box.append(make('b','Replacement text'),make('pre',p.text))
   if(p.marker)box.append(line('If the verified control stays visible, a brief marker will point to it. Its status and any painted coordinates are recorded locally.'))
   box.append(make('b','After approving in Windows, switch to this app within 10 seconds.'),
    line('Use Alt+Tab or click the window title bar. Keep it in front and leave the control unchanged until verification finishes. SwarmOS will not switch apps for you.'),
    line('Esc stops pending work. Stop cannot undo an action the app already received.'))
  }
  approval={...p,kind,screen:screenId(d)}
  text('approveAccess',note&&!p.result?'Approve once & open':'Continue to Windows')
  text('accessExpiry','Expires at '+new Date(p.expires_utc_ms).toLocaleTimeString())
  expiry=setTimeout(()=>{text('accessExpiry','Expired · Return and review again.');$('approveAccess').disabled=true},Math.min(2147483647,p.expires_utc_ms-Date.now()+1))
  $('accessConfirm').showModal()
 }
 $('accessPreview').onclick=()=>{
  if($('accessPreview').disabled||!choice)return
  const picked=choice,scope=inspection,raw=write(),mark=marker.checked
  windowsTask('Checking selected control…',async(d,check)=>{
   const p=await invoke('access_preview',{control:picked.control.id,action:picked.action,text:raw,...(mark?{marker:true}:{})})
   check()
   if(choice!==picked||inspection!==scope||raw!==write()||!sameWindow(scope.window,p?.window)||p.action!==picked.action||
      mark!==marker.checked||(p.marker??false)!==mark||
      p.text!==raw||!['id','label','role','state','x','y'].every(k=>p.control?.[k]===picked.control[k])||
      !p.control?.actions?.includes(p.action))throw Error('Preview differs from the selected control. Inspect the window again.')
   review(p,'access',d);text('pcResult','Waiting for approval')
  })
 }
 $('notepadPreview').onclick=async()=>{
  if($('notepadPreview').disabled)return
  const value=draft(),ticket=linked
  try{await windowsTask('Preparing the draft…',async(d,check)=>{
   if(ticket!==linked||ticket&&(value!==ticket.text||Date.now()>=ticket.until))throw Error(returnToPlan)
   const request=ticket?{text:'',display:d,result:ticket.run}:{text:value,display:d}
   const p=await invoke('notepad_preview',{request})
   check()
   if(ticket!==linked||ticket?.run!==p?.result||ticket&&ticket.until!==p.expires_utc_ms)throw Error(returnToPlan)
   if(value!==draft()||p?.text!==value||!p.folder||!p.filename||p.snapshot!=='Verified.txt'||screenId(p.display)!==screenId(d))
    throw Error('Notepad preview changed. Check your draft and display.')
   review(p,'notepad',d);text('pcResult','Waiting for approval')
  })}finally{
   if(ticket&&ticket===linked&&!approval?.result){window.clearLinkedResult();text('pcResult',returnToPlan)}
  }
 }
 $('cancelAccess').onclick=$('accessConfirm').oncancel=()=>{if(approval?.result)window.clearLinkedResult();clearApproval();text('pcResult','Cancelled · No action taken')}
 const steps={open:'Opening',show:'Showing',populate:'Writing',draft:'Checking draft',snapshot:'Saving verified copy',uncover:'Uncover Notepad'}
 const stream=window.__TAURI__.event.listen('notepad-step',({payload:p})=>{
  if(!npActive||p?.slot!==0||p.app!=='Notepad'||!Number.isSafeInteger(p.elapsed_ms)||p.elapsed_ms<0||
   p.elapsed_ms<npLast||!Object.hasOwn(steps,p.stage))return
  npLast=p.elapsed_ms
  text('pcResult','Notepad · '+steps[p.stage])
  const xy=[p.x,p.y].every(Number.isSafeInteger)?' ('+p.x+', '+p.y+')':''
  $('hostDetails').hidden=false;$('hostLog').prepend(line(npLast+' ms · Notepad · '+steps[p.stage]+xy,'entry'))
 }).then(()=>true,()=>false)
 $('approveAccess').onclick=async()=>{
  if(!approval||busy||!$('accessConfirm').open||$('approveAccess').disabled)return
  const p=approval,note=p.kind==='notepad'
  clearApproval()
  try{
   await windowsTask('Rechecking approval…',async(d,check)=>{
    if(note&&!await stream)throw Error('Notepad progress unavailable.')
    check()
    if(Date.now()>=p.expires_utc_ms||p.screen!==screenId(d)||(note?p.text!==draft():
      p.control.id!==choice?.control.id||p.action!==choice?.action||p.text!==write()||(p.marker??false)!==marker.checked))
     throw Error('Selection changed or expired. Review again.')
    npActive=note;npLast=-1
    if(!note)text('pcResult','After Windows approval, switch to '+plain(p.window.app)+' within 10 seconds. Keep it in front.')
    if(note&&p.result!==linked?.run)throw Error(returnToPlan)
    const observe=note&&p.result?window.taskQueue?.capture('notepadResult',p.result):
     window.taskQueue?.capture(note?'notepad':'control',note?p.text:p.window.app)
    if(note&&p.result&&typeof observe!=='function')throw Error(returnToPlan)
    const result=await invoke(note?'notepad_run':'access_run',{approval:p.approval})
    if(note){
     if(result?.saved!==false||result.snapshot!=='Verified.txt'||!result.folder)throw Error('Check the Notepad draft directly.')
     const receipt=proof('Notepad · Verified copy',result.anchor)
     observe?.(result.anchor,receipt,'Draft checked · Unsaved',true,'Notepad · '+p.filename+'\n'+p.folder+' / '+result.snapshot)
     text('pcResult','Verified.txt saved · Notepad draft unsaved')
     $('pcOpen').hidden=false;text('pcOpen','Open verified copy ↗');$('pcOpen').onclick=()=>reveal(result.folder)
    }else{
     if(!Object.hasOwn(labels,result?.status))throw Error('Check the app to confirm the outcome.')
     const feedback=markerResult(p,result)
     const receipt=proof('Windows action · '+verbs[p.action],result.anchor)
     observe?.(result.anchor,receipt,verbs[p.action]+' · '+labels[result.status],
      result.status==='verified'?'review':false,
      name(p.window)+'\n'+plain(p.control.role)+' · '+plain(p.control.label)+' '+position(p.control)+'\n'+
       (p.action==='write'?'Text · '+plain(p.text)+'\n':'')+plain(result.message)+feedback)
     text('pcResult',labels[result.status]+' · '+plain(result.message)+feedback)
    }
   })
  }finally{
   npActive=false
   if(note&&p.result)window.clearLinkedResult()
   if(note&&current==='pc')checkNotepad()
   if(!note)resetList('Find windows again before another action.')
  }
 }
 sync()
}
