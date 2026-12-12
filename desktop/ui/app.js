'use strict'
const $=id=>document.getElementById(id)
const {invoke}=window.__TAURI__.core
// Shape check for native receipt payloads. Signature verification belongs to
// the native verifier. A public point alone cannot attest its hardware origin.
function receiptSigner(key){
 if(typeof key!=='string')return null
 if(/^[0-9a-f]{64}$/.test(key))return 'Ed25519-SW'
 if(/^04[0-9a-f]{128}$/.test(key))return 'ES256-TPM-PCP'
 return null
}
function receiptFields(a){
 return !!receiptSigner(a?.public_key)&&[a.nonce,a.final_hash].every(s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s))
}
function receiptLabel(a){
 if(!receiptFields(a))return 'Receipt key or digest unavailable. Verify the original evidence before relying on it.'
 return receiptSigner(a.public_key)==='ES256-TPM-PCP'
  ?'Signer · ES256-TPM-PCP · ECDSA P-256 public key. Hardware origin has not been independently verified. For offline verification, add --algorithm ES256-TPM-PCP.'
  :'Signer · Ed25519-SW · Ed25519 software key. No hardware attestation.'
}
const icons={
 code:'M7 6 1 12l6 6M17 6l6 6-6 6M14 3l-4 18',
 pointer:'M3 3l18 8-8 2-3 8z M14 14l6 6',
 chat:'M4 4h16v13H9l-5 4z M8 9h8 M8 12h5',
 cube:'M12 2 3 7v10l9 5 9-5V7z M3 7l9 5 9-5 M12 12v10 M7 5l9 5',
 up:'M12 20V4m-7 7 7-7 7 7',
 monitor:'M3 3h18v14H3z M8 21h8 M12 17v4',
 lock:'M5 10h14v11H5z M8 10V7a4 4 0 0 1 8 0v3 M12 14v3',
 arrow:'M4 12h16m-6-6 6 6-6 6',plus:'M5 12h14M12 5v14',
 shield:'M12 2 4 5v6q0 7 8 11 8-4 8-11V5z M8 12l3 3 5-6',
 folder:'M2 5h8l2 3h10v12H2z M2 10h20',
 files:'M9 3h8l4 4v11H9z M16 3v5h5 M4 7v15h12',
 sun:'M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1',
 sliders:'M4 7h8m4 0h4M4 17h4m4 0h8M12 5h4v4h-4zM8 15h4v4H8z'}
for(const el of document.querySelectorAll('[data-i]')){
 const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
 svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true')
 const path=document.createElementNS(svg.namespaceURI,'path')
 for(const [k,v] of Object.entries({d:icons[el.dataset.i],fill:'none',stroke:'currentColor','stroke-width':'1.65','stroke-linecap':'round','stroke-linejoin':'round'}))path.setAttribute(k,v)
 svg.append(path);el.prepend(svg)
}
const make=(name,text='',className='')=>{const e=document.createElement(name);e.textContent=text;e.className=className;return e}
const text=(id,v)=>{$(id).textContent=v}
const bytes=n=>n<1024?n+' B':n<1048576?(n/1024).toFixed(1)+' KiB':(n/1048576).toFixed(1)+' MiB'
const light=()=>document.documentElement.classList.toggle('light',localStorage.theme==='light')
light()
$('theme').onclick=()=>{localStorage.theme=localStorage.theme==='light'?'dark':'light';light()}
let plan=null,out=null,busy='',current='chat',summaries=[],focused='',epoch=0
const roles={writer:'Writer',reviewer:'Reviewer',inventory:'Inventory',duplicates:'Duplicates'}
const cards=new Map()
const seatInk={agent1:'#79ebc1',agent2:'#baa6ff',agent3:'#84c3ff',agent4:'#ffc188',inventory:'#79ebc1',duplicates:'#baa6ff'}
const title={pc:'Use this PC',panels:'SwarmOS panels',chat:'Chat',work:'Work',lab:'Build & test',studio:'Project studio',files:'File tools',seats:'Computers',log:'Receipts'}
function tab(next){
 if(next!=='panels')window.leaveStudioReview?.()
 if(next!=='panels')window.leaveWorkReview?.()
 if(next!=='pc')window.leaveOffice?.()
 current=next;document.body.dataset.view=next
 text("crumb",title[next])
 for(const id of Object.keys(title))$(id).hidden=id!==next
 for(const b of document.querySelectorAll('[data-tab]'))b.setAttribute('aria-current',String(b.dataset.tab===(next==='studio'?'work':next)))
 text('title',title[next])
 text('subtitle',next==='pc'?'Visible Windows controls · One-time approval':next==='files'?'Group copies by type and identify duplicate content.':next==='log'?'Review the signed observations from this local run.':'Isolated WSL editors and Windows app availability')
 document.querySelector('main').scrollTop=0
 if(next==='studio'){
  text('subtitle','Parts organizer · Local template for Bambu Studio, email and code. No model needed.')
  window.enterStudio?.()
 }
 if(next==='work'){
  text('subtitle','Plan tasks, review permissions and inspect the files your team creates.')
  window.enterWork?.()
 }
 if(next==='lab'){
  text('subtitle','Local web app · Desktop and mobile checks in isolated browsers')
  window.buildLab?.sync()
 }
 if(next==='pc'||next==='panels'){
  $(next).append($('pcActivity'))
  $(next).scrollTop=0
  text('subtitle',next==='pc'?'Installed Windows apps · One-time approval':'SwarmOS editors and review windows')
  window.refreshDisplays?.()
  if(next==='pc')window.enterOffice?.()
 }
}
for(const b of document.querySelectorAll('[data-tab]'))b.onclick=()=>tab(b.dataset.tab)
function notice(s){text('notice',String(s||''));$('notice').hidden=!s}
function addButton(parent,label,fn,cls=''){let b=make('button',label,cls);b.onclick=fn;parent.append(b);return b}
// Fixed local app metadata only. Never infer permission, a running endpoint
// or an available control bridge from an installation check.
let checkingApps=false,appInventory=null
function listApps(){
 if(!appInventory)return
 const detected=appInventory.filter(a=>a.detected)
 const selected=$('detectedOnly').checked?detected:appInventory
 const list=$('appList')
 list.replaceChildren()
 for(const app of selected){
  const item=make('li'),name=make('div'),help=make('div')
  const capability=app.capability==='handoff'?'Manual handoff':
   app.capability==='endpoint'?'Optional API':
   app.capability==='control'&&app.detected&&app.id==='calculator'?'Arithmetic with approval':
   app.capability==='control'&&app.detected&&['excel','word'].includes(app.id)?'New file with approval':'No integration'
  name.append(make('b',app.name),make('small',app.detected?'Detected':'Not detected',app.detected?'detected':''))
  help.append(make('span',capability),make('small',app.detail))
  item.append(name,help);list.append(item)
 }
 text('appSummary',detected.length+' of '+appInventory.length+' detected')
 text('appStatus',selected.length?'Showing '+selected.length+' of '+appInventory.length+' checked apps.':'No apps detected in the locations checked.')
}
async function checkApps(){
 if(checkingApps)return
 if(busy){text('appStatus','Select Refresh when the current operation finishes.');return}
 checkingApps=true;appInventory=null
 $('appFilter').hidden=true;$('refreshApps').disabled=true
 $('appList').replaceChildren()
 text('appSummary','Checking…');text('appStatus','Checking local app availability…')
 try{
  const apps=await invoke('apps')
  if(!Array.isArray(apps)||!apps.length||apps.some(a=>typeof a?.detected!=='boolean'||
     ![a.id,a.name,a.capability,a.detail].every(value=>typeof value==='string'&&value.length)))throw Error()
  appInventory=apps
  $('appFilter').hidden=false
  text('refreshApps','Refresh')
  listApps()
 }catch{
  text('appSummary','Check unavailable')
  text('appStatus','Could not check local app availability. Try again.')
  text('refreshApps','Retry')
 }finally{checkingApps=false;$('refreshApps').disabled=!!busy}
}
$('appsPanel').ontoggle=()=>{if($('appsPanel').open&&!appInventory)checkApps()}
$('refreshApps').onclick=checkApps
$('detectedOnly').onchange=listApps
function group(label,rows,extra){
 const g=make('div','','group')
 g.append(make('b',label))
 for(const [k,v] of rows){const d=make('div',k,'between');d.append(make('b',v));g.append(d)}
 if(extra)g.append(make('p',extra))
 $('details').append(g)
}
function resetSeats(){
 if(busy==='Running editors')window.swarmActivity?.startSeats()
 else window.swarmActivity?.release('seats')
 $('appsPanel').open=false
 $('suggestion').hidden=true
 $('seatIntro').textContent='Use Swarm + WSL in Chat to write notes, or run reports from a file audit.'
 epoch++;cards.clear();$('screens').replaceChildren();summaries=[];focused=''
 $('seatStart').hidden=false
 $('seats').scrollTop=0
 text('seatsCount','');$('showReports').hidden=true
}
function lock(){
 $('refreshApps').disabled=checkingApps||!!busy
 $('stop').hidden=!['Reviewing draft','Reviewing dataset','Exporting dataset','Checking dataset','Generating app','Repairing app','Reading statement and ledger','Exporting reconciliation','Testing app','Saving app','Checking browsers','Testing page','Reading public sources','Exporting research','Rendering slides','Collecting sources','Reading websites','Checking window frame','Searching files','Finding pictures','Finding sources','Looking up apps','Opening Windows app','Controlling Windows','Building project','Planning work','Running work','Thinking','Reading CSV','Reading files','Organizing','Running editors','Asking local model'].includes(busy)
 window.syncChat?.()
 window.buildLab?.sync()
 window.syncStudio?.()
 for(const el of document.querySelectorAll('#guest input,#planner input,#planner select,#planner button'))el.disabled=!!busy
 for(const id of ['pick','sample','select','runSeats'])$(id).disabled=!!busy
 $('runSeats').disabled=!!busy||!plan
 $('startDesks').disabled=$('startAudit').disabled=!!busy
 $('runSeats').hidden=!plan
 for(const item of document.querySelectorAll('#controls button,#rows input'))item.disabled=!!busy||item.dataset.frozen==='yes'
 text('progress',busy||(current!=='files'?'Ready':{organized:'Organized · file hashes verified',restored:'Restored · original tree matches',partial:'Partial run · review required',preparing:'Incomplete import'}[out?.state]||(plan?'Ready for review':'Ready')))
}
function receipt(event){
 const row=make('details')
 row.append(make('summary',String(event.seq+1).padStart(2,'0')+'   '+event.tool_invocations.join(' · ')+'   /   '+event.status))
 row.append(make('pre',JSON.stringify(event,null,2)))
 return row
}
function render(){
 const phase=out?.state
 $('start').hidden=!!plan;$('entries').hidden=!plan
 $('planner').hidden=!!out
 $('openFiles').hidden=!out
 $('rows').replaceChildren();$('details').replaceChildren();$('controls').replaceChildren();$('events').replaceChildren()
 const active=plan?.items.filter(f=>f.included)||[]
 const duplicates=active.filter(f=>f.duplicate)
 text('num',active.length||'');text('nproof',out?.events.length||'')
 text('id',plan&&current==='files'?'RUN  '+plan.run.slice(0,12):'This PC')
 text('crumb',title[current])
 text('proofTop',out?(receiptFields(out.anchor)?out.events.length+' signatures verified locally. Check the signing key independently before sharing. ':'')+receiptLabel(out.anchor):'The file receipt chain appears after an approved import. Report receipts are stored beside each report.')
 if(!plan){
 group('Access',[['Inputs','None selected'],['Network','None'],['Source files','Read only']])
 group('Workflow',[],'Review the planned folders, then approve the import. SwarmOS creates a snapshot before moving any copies.')
 group('Optional reports',[],'Two Linux editors can write an inventory and a duplicate report from the file plan.')
 }else{
 const ct=$('controls')
 for(const [i,f] of plan.items.entries()){
 const row=make('div','','row'+(!f.included?' excluded':''))
 const label=make('label'),check=make('input');check.type='checkbox';check.checked=f.included
 check.dataset.frozen=out?'yes':'no'
 check.onchange=()=>action('Updating plan',async()=>{
 const selected=plan.items.map(f=>f.included);selected[i]=check.checked
 plan=await invoke('edit',{selected});resetSeats()
 })
 const info=make('div','','meta');info.append(make('b',f.name),make('code',f.digest.slice(0,12)+' · Worker '+f.worker));info.title=f.digest
 label.append(check,info)
 const dest=!f.included?'Excluded':phase==='restored'?'Workspace':phase&&phase!=='organized'?'Check files':f.category
 row.append(label,make('small',bytes(f.size)),make('span',dest,f.duplicate?'dup':'tag'));$('rows').append(row)
 }
 text('to',phase?'Location':'Planned folder')
 group('Selection',[['Files',active.length],['Total size',bytes(plan.total)],['Duplicate copies',duplicates.length],['Repeated bytes',bytes(duplicates.reduce((s,f)=>s+f.size,0))]])
 group('Permissions',[['Originals','Read only'],['Network','None'],['Writes','Local copies']])
 group('Plan · revision '+(plan.revision+1),[['Digest',plan.plan_hash.slice(0,12)]])
 const raw=make('details');raw.append(make('summary','Inspect plan'),make('pre',JSON.stringify(plan.plan,null,2)));$('details').append(raw)
 if(!out){
 ct.append(make('p','Approve a new local workspace and snapshot. Files with matching content are kept in full. Approval expires after 10 minutes.'))
 addButton(ct,'Approve & organize',()=>action('Organizing',async()=>{out=await invoke('organize',{approval:plan.plan_hash});tab('files')}),'primary')
 }else{
 const ok=phase==='restored'&&out.current===out.baseline
 group(ok?'Restore verified':'Checkpoint',[['Signed records',out.events.length],['Key','Software'],['Status',phase]])
 if(phase==='organized'||phase==='partial'){
 ct.append(make('p','Restore moves the copies back to their imported layout. Edits block the operation. Restore is available until you leave this run.'))
 addButton(ct,'Restore snapshot',()=>action('Restoring',async()=>{out=await invoke('restore',{run:plan.run});tab('files')}),'primary')
 }
 addButton(ct,'Open evidence ↗',()=>reveal('proof'))
 const head=make('pre','Signing key   '+out.anchor.public_key+'\nFinal digest  '+out.anchor.final_hash+'\nSnapshot      '+out.baseline+'\nCurrent       '+out.current)
 $('events').append(head,...out.events.map(receipt))
 }
 addButton(ct,summaries.length?'View reports':'Write reports in Linux',()=>tab('seats'))
 }
 lock()
}
async function action(label,fn){
 if(busy)return
 window.swarmActivity?.release()
 busy=label;notice('');lock()
 try{await fn()}
 catch(e){
 notice(e)
 if(label==='Organizing'||label==='Restoring'){
 try{out=await invoke('inspect_run')}catch{notice('Cannot verify the run. Open Saved files to inspect the workspace.')}
 }
 }finally{busy='';window.swarmActivity?.settle();render()}
}
function pick(sample){
 if((out?.state==='organized'||out?.state==='partial')&&!confirm('Starting a new audit ends one-click restore for this run. Saved files and snapshots stay on disk. Continue?'))return
 action('Reading files',async()=>{
 const p=await invoke('choose',{sample});if(!p)return
 plan=p;out=null;resetSeats();tab('files')
 })
}
$('select').onclick=$('pick').onclick=()=>pick(false)
$('sample').onclick=()=>pick(true)
async function reveal(kind){try{await invoke('reveal',{kind})}catch(e){notice(e)}}
for(const b of document.querySelectorAll('[data-show]'))b.onclick=()=>reveal(b.dataset.show)
let stopGeneration=0
$('stop').onclick=async()=>{stopGeneration++;window.swarmActivity?.release();text('progress','Stop requested');await invoke('halt')}
document.addEventListener('keydown',e=>{
 if(e.key==='Escape'&&!$('stop').hidden)$('stop').click()
 if(e.ctrlKey&&e.key.toLowerCase()==='o'){e.preventDefault();if(!busy)pick(false)}
})
function makeCard(role){
 $('seatStart').hidden=true
 const card=make('div','','screen')
 card.style.setProperty('--seat',seatInk[role])
 const header=make('div','','seatHead')
 header.append(make('b',roles[role]+(role.startsWith('agent')?'  /  Notes':'  /  nano')))
 addButton(header,'Focus',()=>{
 focused=focused===role?'':role
 for(const [id,c] of cards){c.card.hidden=!!focused&&id!==focused;c.card.querySelector('button').textContent=focused===id?'Show all':'Focus'}
 })
 const canvas=make('canvas');canvas.width=648;canvas.height=360;canvas.setAttribute('aria-label',roles[role]+' editor capture')
 const foot=make('small','Connecting')
 card.append(header,canvas,foot);$('screens').append(card)
 const c={card,canvas,foot,last:-1,role};cards.set(role,c);card.hidden=!!focused&&role!==focused;return c
}
let raf
function paint(t){
 raf=null;let more=false
 for(const c of cards.values()){
 if(!c.image)continue
 const g=c.canvas.getContext('2d'),f=c.frame
 const dt=Math.min(.04,Math.max(0,(t-c.t)/1000));c.t=t
 for(const axis of ['x','y']){
 const delta=c[axis]-f[axis],vel='v'+axis
 const speed=({agent1:34,agent2:53,agent3:42,agent4:46})[c.role]||44
 const j=c[vel]+speed*delta,r=Math.exp(-speed*dt)
 c[axis]=f[axis]+(delta+j*dt)*r;c[vel]=(c[vel]-speed*j*dt)*r
 if(Math.abs(c[axis]-f[axis])>.1)more=true;else{c[axis]=f[axis];c[vel]=0}
 }
 g.drawImage(c.image,0,0)
 const color=seatInk[c.role]
 g.save();g.translate(c.x,c.y)
 g.fillStyle=color;g.strokeStyle='#091219';g.lineWidth=2
 g.beginPath();g.moveTo(0,0);g.lineTo(6,22);g.lineTo(11,13);g.lineTo(21,10);g.closePath();g.stroke();g.fill()
 const dx=c.x>510?-128:16,dy=c.y<45?Math.max(-12,4-c.y):Math.min(20,328-c.y)
 g.beginPath();g.roundRect(dx,dy,113,25,6);g.fill()
 g.fillStyle='#101318';g.font='600 14px Segoe UI';g.fillText(roles[c.role],dx+9,dy+17,97)
 g.restore()
 if(c.pendingClick && Math.hypot(c.x-c.clickX,c.y-c.clickY)<4){c.clickAt=t;c.pendingClick=false}
 const age=t-c.clickAt
 if(age>=0&&age<380){g.strokeStyle=color;g.beginPath();g.arc(c.clickX,c.clickY,4+age/16,0,2*Math.PI);g.stroke();more=true}
 window.swarmActivity?.frame(c)
 if(more===false&&c.complete)c.image=null
 }
 if(more)raf=requestAnimationFrame(paint)
}
const motion=matchMedia('(prefers-reduced-motion: reduce)')
const listen=window.__TAURI__.event.listen('seat-frame',({payload:{role,frame,seq}})=>{
 if(!(role in roles)||busy!=='Running editors')return
 const c=cards.get(role)||makeCard(role)
 const img=new Image(),ticket=epoch
 img.onload=()=>{
 if(epoch!==ticket||seq<=c.last)return
 if(!c.frame||motion.matches){c.x=frame.x;c.y=frame.y;c.vx=c.vy=0}
 if(!c.frame||!raf)c.t=performance.now()
 if(c.pendingClick&&Math.hypot(frame.x-c.clickX,frame.y-c.clickY)>4)c.pendingClick=false
 c.last=seq;c.image=img;c.frame=frame
 if((frame.op==='click'||(frame.op==='write'&&role.startsWith('agent')))&&!motion.matches){c.pendingClick=true;c.clickAt=undefined;c.clickX=frame.x;c.clickY=frame.y}
 if(!c.complete)c.foot.textContent='Frame '+(seq+1)+' · '+frame.op+' · X11'
 if(!raf)raf=requestAnimationFrame(paint)
 }
 img.src='data:image/png;base64,'+frame.png
})
const guest=()=>({distro:$('distro').value,user:$('user').value})
$('guest').oninput=()=>{text('target',guest().distro+' · '+guest().user);resetSeats()}
$('runSeats').onclick=()=>action('Running editors',async()=>{
 await listen;resetSeats()
 summaries=await invoke('reports',{approval:plan.plan_hash,guest:guest()})
 finishSeats()
})
function finishSeats(){
 for(const r of summaries){
 const card=cards.get(r.role)
 if(!card)throw Error('Report written but the live screen was unavailable.')
 card.complete=true
 card.foot.textContent='Last capture · '+r.count+' frames · '+r.anchor.count+' signed records'
 const details=make('details');details.append(make('summary','Read saved text'),make('pre',r.text));card.card.append(details)
 }
 text('seatsCount',summaries.length);$('showReports').hidden=false
 window.swarmActivity?.finishSeats(summaries)
}
$('source').onclick=()=>{$('sources').hidden=!$('sources').hidden}
$('modelType').onchange=()=>{
 const type=$('modelType').value
 $('remote').hidden=type!=='server'
 text('source',({server:'Local server',file:'Choose GGUF',built:'Bundled Qwen'})[type]+' ▾')
 $('suggestion').hidden=true
}
$('port').oninput=()=>$('model').replaceChildren()
$('probe').onclick=()=>action('Checking server',async()=>{
 $('model').replaceChildren()
 for(const name of await invoke('models',{port:Number($('port').value)}))$('model').append(make('option',name))
})
$('ask').onsubmit=e=>{
 e.preventDefault()
 const mode=$('modelType').value,request=$('request').value
 if(mode==='server'&&!$('model').value){notice('Find a local model first.');return}
 action('Asking local model',async()=>{
 const offer=$('suggestion');offer.hidden=true
 const answer=await invoke('propose',{request,port:mode==='server'?Number($('port').value):0,id:$('model').value,pick:mode==='file'})
 offer.replaceChildren(make('span',answer.filter+' · '+answer.selected.filter(Boolean).length+' selected · '+answer.anchor.count+' signed records'))
 offer.title=answer.model+' / '+answer.anchor.final_hash
 addButton(offer,'Use this selection',()=>action('Updating plan',async()=>{
 plan=await invoke('edit',{selected:answer.selected});resetSeats()
 }))
 offer.hidden=false
 })
}
$('request').oninput=()=>{$('suggestion').hidden=true}
tab('chat');render()
