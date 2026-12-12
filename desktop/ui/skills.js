// SPDX-License-Identifier: MIT
// Model output proposes one bounded route. It cannot supply an endpoint,
// app ID, path, credentials or an execution grant to the review handler.
'use strict'
{
 const routes={
  photos:{
   title:'Find pictures',button:'Review picture search',field:'Public subject',limit:88,
   scope:'After approval, Wikimedia Commons receives the subject. Workers can save matching JPEG previews and source details in a new workspace.'
  },
  research:{
   title:'Find reference articles',button:'Review search',field:'Public search terms',limit:88,
   scope:'After approval, English Wikipedia receives the search terms. You’ll see up to five excerpts and their citations. Claims are not fact-checked.'
  },
  launch:{
   title:'Open a Windows app',button:'Find eligible apps',field:'App name',limit:52,
   scope:'Filter the local app list. Choose a specific app and confirm in Windows before it opens. Launching grants no access to its controls.'
  },
  control:{
   title:'Inspect an open window',button:'Choose a window',field:'App filter',limit:52,
   scope:'Choose a display and an open window in Use this PC. Review a named control and approve its action separately.'
  },
  office:{
   title:'Prepare Office files',button:'Review Office options',
   scope:'Choose Word or Excel in Use this PC. Review the brief or selected CSV figures and the destination before creating new files.'
  },
  calculator:{
   title:'Use Windows Calculator',button:'Review expression',field:'Expression',limit:25,
   scope:'Review two whole numbers and an operation in Use this PC. Calculator runs only after approval.'
  },
  notepad:{
   title:'Draft in Notepad',button:'Review draft',field:'Draft text',limit:500,
   scope:'Review this text and choose a display. After approval, SwarmOS opens an unsaved draft and keeps a separate snapshot of the editor text.'
  },
  files:{
   title:'Plan a set of files',button:'Plan in Work',
   scope:'Your selected model can use this request to propose tasks in Work. Edit the plan and check the files and destinations before creating anything.'
  },
  audit:{
   title:'Organize file copies',button:'Choose files',
   scope:'Select the files to copy into a separate workspace. Review the proposed changes to the copies. The originals stay in place.'
  },
  approval:{
   title:'Choose a connected tool',button:'Review connections',
   scope:'Choose a trusted connection in Work. You decide which tool to use and review its exact arguments before any call.'
  },
  local:{
   title:'Search a local folder',button:'Review folder search',field:'Search text',limit:160,
   scope:'Choose a folder and how to search it on this PC. Review the scope before searching names or file contents.'
  }
 }
 const unsafe=/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/
 const plain=s=>s.split('').map(c=>unsafe.test(c)?'�':c).join('')
 function problem(tool,value,limit){
  if(!value.trim())return 'Enter a value before continuing.'
  if([...value].length>limit)return 'Use up to '+limit+' characters.'
  if(unsafe.test(value)||tool!=='notepad'&&/[\n\r\t]/.test(value))return 'Remove hidden formatting and control characters.'
  if(tool==='photos'||tool==='research'){
   if(!/^[\p{L}\p{N}][\p{L}\p{N} '’\-]*$/u.test(value)||/\d{6,}|  /.test(value)||
      tool==='research'&&[...value].length<2||tool==='photos'&&!/\p{L}/u.test(value))
    return 'Use a short public topic with letters, numbers, spaces, hyphens or apostrophes. Leave out personal details and links.'
  }
  if(tool==='calculator'&&!/^\d{1,6} *[+*×−\-] *\d{1,6}$/.test(value))
   return 'Use two whole numbers of up to six digits with +, − or ×.'
  if((tool==='launch'||tool==='control')&&!/^[\p{L}\p{N} +._\-]+$/u.test(value))
   return 'Enter an app name, without a path or command.'
  return ''
 }
 window.presentProposal=(proposal,panel,handlers)=>{
  const {tool,model,anchor,subject,count}=proposal
  if(typeof tool!=='string'||!Object.hasOwn(routes,tool)||typeof subject!=='string'||
    typeof model!=='string'||!model.trim()||!Number.isSafeInteger(count)||
    typeof anchor?.run!=='string'||!anchor.run||!Number.isSafeInteger(anchor.count)||anchor.count<1)
   throw Error('Could not confirm the proposed task.')
  const route=routes[tool],card=line('','skillProposal'),head=line('','skillHead')
  card.setAttribute('role','group');card.setAttribute('aria-label','Proposed task')
  const title=line('','skillHeading')
  title.append(make('h3',route.title),make('small','Suggested by '+plain(model)))
  const record=evidence('Task proposal · '+plain(model),anchor)
  head.append(title)
  const receipt=addButton(head,'Proposal receipt',()=>openReceipt(record))
  receipt.title='Review the original model proposal in Receipts'
  const content=line('','skillBody')
  content.append(make('p',route.scope,'skillScope'))
  const fields=line('','skillFields')
  const label=(text,field)=>{
   const wrapper=make('label',text)
   wrapper.append(field);fields.append(wrapper)
   return field
  }
  let input,quantity,pending=false,settled=false,edits=false
  const edited=make('small','The receipt covers the original proposal. Review your edits before continuing.','skillEdited')
  edited.hidden=true
  const feedback=line('','skillFeedback')
  feedback.setAttribute('role','status')
  function onInput(){
   edits=true;edited.hidden=false;feedback.textContent=''
   this.removeAttribute('aria-invalid')
  }
  if(route.field){
   input=label(route.field,make(tool==='notepad'?'textarea':'input'))
   if(tool==='notepad')input.rows=3
   // Expose hidden model-supplied characters. A single-line input would
   // otherwise silently join unrelated fragments around a newline.
   const initialText=tool==='notepad'?subject.replace(/\r\n?/g,'\n'):subject.replace(/[\n\r\t]/g,'�')
   input.value=plain(initialText);input.autocomplete='off';input.spellcheck=false
   if(input.value.includes('�')){
    feedback.textContent='Check the text before continuing. Hidden formatting was removed.'
    input.setAttribute('aria-invalid','true')
   }
   input.oninput=onInput
   if(tool==='photos'){
    quantity=label('Pictures',make('input'))
    quantity.type='number';quantity.min='1';quantity.max='12';quantity.step='1'
    quantity.value=String(count);quantity.oninput=onInput
   }
   content.append(fields,edited)
  }
  const actions=line('','skillActions')
  const review=addButton(actions,route.button,()=>handoff(true),'primary')
  const discuss=addButton(actions,'Discuss instead',()=>handoff(false))
  for(const button of [review,discuss,receipt])button.type='button'
  content.append(feedback,actions)
  card.append(head,content)
  const initial='Suggested task · Choose how to continue'
  panel.status.textContent=initial
  panel.node.append(card)
  if(current==='chat'&&card.isConnected)card.scrollIntoView({block:card.clientHeight>$('stream').clientHeight?'start':'nearest'})
  const invalid=(control,message)=>{
   control.setAttribute('aria-invalid','true')
   feedback.textContent=message
   control.focus()
  }
  async function handoff(usingTool){
   if(pending||settled||busy||scanning||!card.isConnected)return
   const value=input?(tool==='notepad'?input.value:input.value.trim()):subject
   const n=quantity?quantity.valueAsNumber:count
   if(usingTool&&input){
    if(value.includes('�'))return invalid(input,'Replace the unreadable characters before continuing.')
    const issue=problem(tool,value,route.limit)
    if(issue)return invalid(input,issue)
    if(quantity&&(!Number.isInteger(n)||n<1||n>12))
     return invalid(quantity,'Choose 1 to 12 pictures.')
   }
   const controls=[review,discuss,input,quantity].filter(Boolean)
   pending=true
   controls.forEach(e=>e.disabled=true)
   feedback.textContent=usingTool?'Preparing review…':'Opening discussion…'
   try{
    if(usingTool)await handlers.review({tool,subject:value,count:n})
    else await handlers.chat()
    settled=true
    content.remove()
    card.classList.add('skillDecided')
    if(panel.status.textContent===initial)
     panel.status.textContent=usingTool?'Review requested'+(edits?' · Edited':''):'Discussion requested'
   }catch{
    feedback.textContent='Could not continue. Check the request and try again.'
    for(const control of controls)control.disabled=false
    if(current==='chat'&&card.isConnected)(usingTool?review:discuss).focus()
   }finally{pending=false}
  }
 }
}
