// SPDX-License-Identifier: MIT
// Session settings only. Reading hardware info or choosing a preference must
// never select a model, start inference or reconfigure a remote endpoint.
'use strict'
{
 const picker=$('picker'),local=$('localModels')
 const line=(value,cls)=>make('div',value,cls)
 const card=line('','computePanel'),head=line('','computeHead')
 card.id='computePanel'
 const modes={auto:'Auto',cpu:'CPU',gpu:'GPU'}
 const switches=line('','computeModes')
 switches.setAttribute('role','group')
 switches.setAttribute('aria-label','Built-in GGUF runner preference for this session')
 const buttons={}
 for(const [mode,name] of Object.entries(modes)){
  const button=addButton(switches,name,()=>setMode(mode))
  button.id='compute'+name
  button.setAttribute('aria-pressed','false')
  buttons[mode]=button
 }
 const desc=line('Applies to the next GGUF launch this session. Servers and cloud models use their own settings.','computeHelp')
 const profiles=line('','computeProfiles')
 const quiet=addButton(profiles,'Low impact',()=>profile('cpu',25,1))
 const balanced=addButton(profiles,'Balanced',()=>profile('auto',60,2))
 quiet.id='computeQuiet';balanced.id='computeBalanced'
 quiet.title='CPU only · 25% ceiling · One generation at a time'
 balanced.title='Auto · 60% CPU ceiling · Up to two generations'
 const preset=line('','computePreset')
 profiles.append(preset)
 const budget=line('','computeBudget'),cap=make('input'),value=make('output')
 const label=make('label','CPU limit')
 const hint=line('The CPU limit also applies in GPU mode. It does not cap GPU time or VRAM.','computeHelp')
 cap.type='range';cap.min='10';cap.max='90';cap.step='5';cap.id='computeCap'
 label.htmlFor=cap.id;value.setAttribute('for',cap.id);value.id='computePercent'
 hint.id='computeBudgetHint';cap.setAttribute('aria-describedby',hint.id)
 budget.append(label,cap,value,hint)
 const concurrency=line('','computeSlots'),slots=make('select'),slotLabel=make('label','Generations')
 slots.id='computeSlots';slotLabel.htmlFor=slots.id
 slots.append(new Option('One at a time','1'),new Option('Up to two at once','2'))
 const explanation=line('Extra tasks queue. The swarm size stays the same.','computeHelp')
 explanation.id='computeSlotsHint';slots.setAttribute('aria-describedby',explanation.id)
 concurrency.append(slotLabel,slots,explanation)
 slots.onchange=()=>{
  const n=Number(slots.value)
  if(request||!last||slots.disabled||!picker.open||local.hidden||![1,2].includes(n)||last.slots===n)return
  update(last.mode,undefined,n)
 }
 const validCap=n=>Number.isSafeInteger(n)&&n>=10&&n<=90&&n%5===0
 function showCap(n){
  cap.value=String(n);value.textContent=n+'%'
  cap.setAttribute('aria-valuetext',n+' percent CPU limit')
 }
 cap.oninput=()=>showCap(cap.valueAsNumber)
 cap.onchange=()=>{
  const n=cap.valueAsNumber
  if(request||!last||cap.disabled||!picker.open||local.hidden||!validCap(n)||last.cpu_percent===n)return
  update(last.mode,n)
 }
 const status=line('','computeStatus')
 status.id='computeStatus';status.setAttribute('role','status')
 const details=make('details','','computeDetails')
 const memory=make('summary'),hardware=line('','computeHardware')
 details.append(memory,hardware)
 const toolbar=line('','computeBar')
 const refresh=addButton(toolbar,'Refresh',()=>window.refreshCompute())
 refresh.id='computeRefresh';refresh.setAttribute('aria-label','Refresh local hardware information')
 head.append(make('b','GGUF runner'),switches)
 toolbar.prepend(details)
 card.append(head,desc,profiles,budget,concurrency,toolbar,status)
 $('choices').before(card)
 let last=null,request=null
 const size=n=>Number.isSafeInteger(n)&&n>=0
 function verified(info){
  if(!info||!Object.hasOwn(modes,info.mode)||!size(info.threads)||!info.threads||
     info.cpu_percent!==undefined&&!validCap(info.cpu_percent)||
     info.slots!==undefined&&(![1,2].includes(info.slots)||!validCap(info.cpu_percent))||
     !size(info.ram_mib)||!size(info.free_mib)||info.free_mib>info.ram_mib||
     ['vulkan','can_gpu','recommend_4b'].some(k=>typeof info[k]!=='boolean')||
     !Array.isArray(info.adapters)||info.adapters.some(a=>typeof a?.name!=='string'||
       !size(a.dedicated_mib)||!size(a.budget_mib)||!size(a.available_mib))||
     info.can_gpu&&(!info.vulkan||!info.adapters.length))throw Error('Invalid runtime information')
  return Object.freeze({...info,adapters:Object.freeze(info.adapters.map(a=>Object.freeze({...a})))})
 }
 const amount=n=>n<1024?n+' MiB':(n/1024).toFixed(1)+' GiB'
 const clean=value=>value.replace(/[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,' ').trim()
 function render(){
  for(const [key,button] of Object.entries(buttons)){
   button.setAttribute('aria-pressed',String(last?.mode===key))
   button.disabled=!!request||!last||key==='gpu'&&!last.can_gpu
  }
  refresh.disabled=!!request
  budget.hidden=!validCap(last?.cpu_percent)
  cap.disabled=!!request||budget.hidden||last?.mode==='gpu'&&!last.can_gpu
  if(!budget.hidden&&!request)showCap(last.cpu_percent)
  profiles.hidden=concurrency.hidden=last?.slots===undefined
  slots.disabled=!!request||concurrency.hidden||last?.mode==='gpu'&&!last.can_gpu
  quiet.disabled=balanced.disabled=!!request||profiles.hidden
  if(!concurrency.hidden&&!request){
   slots.value=String(last.slots)
   const low=last.mode==='cpu'&&last.cpu_percent===25&&last.slots===1
   const normal=last.mode==='auto'&&last.cpu_percent===60&&last.slots===2
   quiet.classList.toggle('applied',low);balanced.classList.toggle('applied',normal)
   preset.textContent=low?'CPU · 25% · 1 slot':normal?'Auto · 60% · 2 slots':'Custom'
  }
  details.hidden=!last
  card.setAttribute('aria-busy',String(!!request))
  if(!last)return
  const {adapters,threads,free_mib,ram_mib,vulkan,can_gpu}=last
  memory.textContent=amount(free_mib)+' RAM free · '+adapters.length+(adapters.length===1?' adapter':' adapters')
  hardware.replaceChildren(line(threads+' CPU threads · '+amount(ram_mib)+' total RAM'),
   line(vulkan?'Vulkan runtime available':'No supported Vulkan runtime'))
  for(const a of adapters){
   const row=line('')
   row.append(make('b',clean(a.name)||'Unnamed adapter'),
    line((a.budget_mib?amount(a.available_mib)+' budget headroom · '+amount(a.budget_mib)+' DXGI budget':'DXGI budget unavailable')+' · '+amount(a.dedicated_mib)+' dedicated'))
   hardware.append(row)
  }
  if(adapters.length)hardware.append(line('DXGI reports the desktop app’s budget. The runner checks Vulkan memory separately at launch.'))
  buttons.gpu.title=can_gpu?'Require GPU for the built-in runner. The selected file must fit at launch.':
   !vulkan?'The built-in runner needs a supported Vulkan runtime.':'No adapter has enough available dedicated budget.'
 }
 function description(){
  if(!last)return 'Hardware details unavailable. Refresh to check again.'
  if(last.mode==='gpu'&&!last.can_gpu)return 'GPU is required but unavailable. Choose Auto or CPU to continue.'
  if(last.mode==='gpu')return 'GPU required. A file that exceeds the available budget will not run.'
  if(!last.can_gpu)return !last.vulkan?'GPU unavailable · No supported Vulkan runtime.':'GPU unavailable · Insufficient dedicated memory budget.'
  return last.mode==='auto'?'Auto can fall back to CPU if the model does not fit.':'CPU selected for this session.'
 }
 function profile(mode,cpuPercent,count){
  if(request||!last||profiles.hidden||local.hidden||!picker.open)return
  if(mode!==last.mode||cpuPercent!==last.cpu_percent||count!==last.slots)return update(mode,cpuPercent,count)
 }
 function update(mode,cpuPercent,count){
  if(request)return request
  const active=document.activeElement
  const read=async()=>verified(await invoke('compute_info',{}))
  status.textContent=mode?'Updating preference…':'Checking local hardware…'
  request=(async()=>{
   try{
    const args={mode}
    if(cpuPercent!==undefined)args.cpuPercent=cpuPercent
    if(count!==undefined)args.slots=count
    last=mode?verified(await invoke('compute_set',args)):await read()
    if(mode&&last.mode!==mode)throw Error()
    if(cpuPercent!==undefined&&last.cpu_percent!==cpuPercent)throw Error()
    if(count!==undefined&&last.slots!==count)throw Error()
    status.textContent=description()
   }catch{
    // A set might have succeeded before the reply was interrupted. Read
    // back the actual session preference rather than guessing a fallback.
    last=mode?await read().catch(()=>null):null
    status.textContent=(mode?'Change unconfirmed. ':'')+description()
   }finally{
    request=null
    render()
    if(picker.open&&!local.hidden&&card.contains(active)&&[picker,document.body].includes(document.activeElement))
     (active.disabled?refresh:active).focus({preventScroll:true})
   }
   return last
  })()
  render()
  return request
 }
 function setMode(mode){
  if(request||!last||mode===last.mode||mode==='gpu'&&!last.can_gpu||local.hidden||!picker.open)return
  return update(mode)
 }
 window.currentCompute=()=>last
 window.refreshCompute=()=>update()
 render()
 const watch=new MutationObserver(()=>{
  if(picker.open&&!local.hidden)window.refreshCompute()
 })
 watch.observe(picker,{attributes:true,attributeFilter:['open']})
 watch.observe(local,{attributes:true,attributeFilter:['hidden']})
}
