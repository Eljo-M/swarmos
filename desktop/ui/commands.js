// SPDX-License-Identifier: MIT
'use strict'
// Only navigation, previews and view options belong here. All writes, model
// requests and host approvals stay behind their original controls.
{
 const dialog=$('commands'),input=$('actionSearch'),list=$('actionList')
 let commands=[],matches=[],selectedIndex=-1,appsOnly=false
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
  const add=(name,group,run,aliases='')=>choices.push({name,group,run,aliases})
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
  add('Plan and review work','Workspace',()=>view('work'),'agents swarm files deliverables jobs')
  add('Reconcile statement and ledger','Draft in Chat',()=>window.draftTask('Reconcile statement and ledger',true),'match amounts PDF Excel XLSX CSV compare references')
  add('Build & test a web app','Workspace',()=>window.buildLab?.open($('prompt').value.trim()),'code browser local project HTML CSS JavaScript')
  add('Manage MCP connections','Work',()=>window.openMcpConnections($('prompt').value),'connected apps connectors tools')
  if(!scanning)add('Choose a model','Workspace',()=>$('library').click())
  // These shortcuts only focus existing review screens or prepare a draft.
  const app=(label,fn,aliases='')=>add(label,'Windows apps',fn,'use this pc '+aliases)
  app('Inspect an open window',()=>window.openAccess(),'controls UI automation')
  app('Compare open windows',()=>window.openAccess({compare:true}),'read only inspect multiple parallel controls')
  app('Arrange open windows',()=>window.openAccess({arrange:true}),'tile move resize restore positions side by side')
  app('Start a manual task queue',()=>window.startManualQueue(),'plan multiple tasks connected tools multi app')
  app('Prepare a Notepad draft',()=>window.openNotepad(),'write text editor')
  app('Create files in Excel or Word',()=>window.openOffice(),'office spreadsheet document')
  app('Set up Calculator',()=>{tab('pc');visit($('expr'))},'calculate arithmetic')
  // App-specific actions take priority over examples that mention several apps.
  app('Draft “Open Calculator and Notepad”',()=>window.draftTask('Open Calculator and Notepad',true),'multi app launch together')
  app('Draft a request to open Paint',()=>window.draftTask('Open Paint',true),'launch')
  add('Deep research','Draft in Chat',()=>window.draftTask('Deep research on '),'papers Crossref OpenAlex study sources')
  add('Read public websites','Draft in Chat',()=>window.draftTask('Read '),'pages url https links')
  add('Search Wikipedia','Draft in Chat',()=>window.draftTask('Search Wikipedia for '),'encyclopedia')
  add('Find pictures','Draft in Chat',()=>window.draftTask('Find pictures of '),'images gallery photos')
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
  matches=commands.filter(c=>(!appsOnly||c.group==='Windows apps')&&
   words.every(q=>(c.name+' '+c.group+' '+c.aliases).toLowerCase().includes(q)))
  if(appsOnly&&input.value.trim()){
   const target=input.value.trim().replace(/^(?:open|launch|start)\s+/i,'')
   const draft='Open '+target,route=window.taskIntent.parse(draft)
   if(route?.kind==='launch'&&route.query===target&&!matches.some(m=>m.name.toLowerCase().endsWith('open '+target.toLowerCase())))
    matches.push({name:'Draft “'+draft+'”',group:'In Chat',run:()=>window.draftTask(draft,true)})
  }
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
 function open(windows=false){
  if(busy||document.querySelector('dialog[open]'))return
  appsOnly=windows===true
  input.placeholder=appsOnly?'Type an app name or choose a task…':'Find an action…'
  input.setAttribute('aria-label',appsOnly?'Find a Windows task or draft an app request':'Find an action')
  dialog.setAttribute('aria-label',appsOnly?'Windows apps':'Actions')
  $('appChoiceHelp').hidden=!appsOnly
  commands=context()
  input.value=''
  dialog.showModal()
  input.focus();filter()
 }
 $('actionsMenu').onclick=open
 $('windowsActions').onclick=()=>open(true)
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
