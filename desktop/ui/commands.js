// SPDX-License-Identifier: MIT
'use strict'
// Only navigation, previews and view options belong here. All writes, model
// requests and host approvals stay behind their original controls.
{
 const dialog=$('commands'),input=$('actionSearch'),list=$('actionList')
 let commands=[],matches=[],selectedIndex=-1
 function visit(node){
  if(!node?.isConnected)return
  if(node.tabIndex<0)node.tabIndex=-1
  node.focus({preventScroll:true})
  node.scrollIntoView({block:'nearest'})
 }
 function view(name){
  tab(name)
  visit(name==='chat'?$('prompt'):$('title'))
 }
 function context(){
  const choices=[]
  const add=(name,group,run)=>choices.push({name,group,run})
  const selection=window.getSelection()
  const selectedNode=selection&&!selection.isCollapsed?selection.anchorNode?.parentElement:null
  const source=selectedNode?.closest('.turn,.screen,.row')||document.activeElement
  const reply=current==='chat'&&chatTurns.get(source?.closest('.turn'))
  const turn=reply||hostTurn
  if(turn){
   const group=reply?'Selected reply':'Current reply'
   const preview=id=>{
    prepareHost(turn)
    tab('panels')
    visit($(id).querySelector('h2'))
   }
   if(projectReady(turn))add('Preview CSV report',group,()=>preview('csvProject'))
   add('Preview notes in SwarmOS panels',group,()=>preview('notesWorkspace'))
   add('Preview in Microsoft Office',group,()=>{prepareHost(turn);window.openOffice('chat')})
  }
  if(!$('pcReceipt').hidden)add('View Windows receipt','Completed run',()=>$('pcReceipt').click())
  if(!$('hostDetails').hidden)add('Inspect Windows steps','Current run',()=>{
   tab($('pcActivity').parentElement.id);$('hostDetails').open=true;visit($('hostDetails').querySelector('summary'))
  })
  if(plan){
   const selected=source?.closest('#rows .row')||document.querySelector('#rows input:checked')?.closest('.row')
   const rows=[...document.querySelectorAll('#rows .row')]
   const ix=rows.indexOf(selected)
   if(ix>=0)add('Inspect '+plan.items[ix].name,'File plan',()=>{tab('files');visit(selected.querySelector('label'))})
   if(out)add('Inspect file receipts','File plan',()=>{tab('log');visit($('proofTop'))})
  }
  if(focused&&cards.has(focused))add('Show all agent editors','Computers',()=>{
   tab('seats')
   const button=cards.get(focused).card.querySelector('button')
   button.click();visit(button)
  })
  for(const [role,c] of cards){
   const group=source?.closest('.screen')===c.card?'Selected editor':'Computers'
   add('Focus '+roles[role],group,()=>{
    tab('seats')
    const button=c.card.querySelector('button')
    if(focused!==role)button.click()
    visit(button)
   })
  }
  add('Continue in Chat','Workspace',()=>view('chat'))
  add('Plan and review work','Workspace',()=>view('work'))
  if(!scanning)add('Choose a model','Workspace',()=>$('library').click())
  add('Review Windows controls','Use this PC',()=>view('pc'))
  add('Review in SwarmOS panels','Workspace',()=>view('panels'))
  add('View agent computers','Workspace',()=>view('seats'))
  add('Check app availability','Computers',()=>{
   tab('seats');$('appsPanel').open=true;visit($('appsPanel').querySelector('summary'))
  })
  add('Review file tools','Workspace',()=>view('files'))
  add('Browse receipts','Workspace',()=>view('log'))
  add('Switch to '+(document.documentElement.classList.contains('light')?'dark':'light')+' mode','Appearance',()=>$('theme').click())
  return choices
 }
 function highlight(index){
  if(!matches.length){input.removeAttribute('aria-activedescendant');selectedIndex=-1;return}
  if(selectedIndex>=0)list.children[selectedIndex]?.setAttribute('aria-selected','false')
  selectedIndex=(index+matches.length)%matches.length
  const option=list.children[selectedIndex]
  option.setAttribute('aria-selected','true')
  input.setAttribute('aria-activedescendant',option.id)
  option.scrollIntoView({block:'nearest'})
 }
 function choose(index){
  const command=matches[index]
  if(!command||busy||!dialog.open)return
  dialog.close()
  command.run()
 }
 function filter(){
  const words=input.value.toLowerCase().trim().split(/\s+/)
  matches=commands.filter(c=>words.every(q=>(c.name+' '+c.group).toLowerCase().includes(q)))
  list.replaceChildren()
  for(const [i,c] of matches.entries()){
   const option=line('')
   option.id='action-'+i
   option.setAttribute('role','option')
   option.setAttribute('aria-selected','false')
   option.append(make('span',c.name),make('small',c.group))
   option.onclick=()=>choose(i)
   list.append(option)
  }
  $('noActions').hidden=!!matches.length
  highlight(0)
 }
 function open(){
  if(busy||document.querySelector('dialog[open]'))return
  commands=context()
  input.value=''
  dialog.showModal()
  input.focus();filter()
 }
 $('actionsMenu').onclick=open
 $('dismissActions').onclick=()=>dialog.close()
 input.oninput=filter
 input.onkeydown=e=>{
  if(e.isComposing)return
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
   e.preventDefault();highlight(selectedIndex+(e.key==='ArrowDown'?1:-1))
  }else if(e.key==='Enter'){e.preventDefault();choose(selectedIndex)}
 }
 document.addEventListener('keydown',e=>{
  if(e.isComposing||!e.ctrlKey||e.altKey||e.shiftKey)return
  const key=e.key.toLowerCase()
  if(key==='k'){
   e.preventDefault()
   if(!e.repeat)dialog.open?dialog.close():open()
  }else if((key==='o'||key==='n')&&document.querySelector('dialog[open]')){
   e.preventDefault();e.stopImmediatePropagation()
  }
 },true)
}
