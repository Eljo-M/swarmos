// SPDX-License-Identifier: MIT
// Offline DOM and IPC doubles. Does not start a webview, capture or load a model.
'use strict'
const vm=require('node:vm')
const fs=require('node:fs')
const path=require('node:path')
const assert=require('node:assert/strict')
const code=fs.readFileSync(path.resolve(__dirname,'../ui/access.js'),'utf8')
const pin='b'.repeat(64)
async function scenario(mode,propose=false,compare=false){
 const active=['selected','selected-drift'].includes(mode)
 const query=active?'OVERVIEW':'SHOW grid'
 const nodes=new Map(),calls=[],proofs=[]
 const anchor={v:1,run:'a'.repeat(32),count:2,nonce:pin,final_hash:pin,public_key:pin}
 const app=mode==='unsupported'?'PowerShell':mode==='hosted'?'dotnet':'CalculatorApp'
 const win={id:'approved-window-only',app,title:'Calculator <b>Title</b>'}
 let now=3000
 class Element {
  constructor(id='',text=''){this.textContent=text;this.value='';this.children=[];this.parentElement={};this.hidden=false;this.disabled=false;if(id)this.id=id}
  set id(id){nodes.set(id,this)}
  get childElementCount(){return this.children.length}
  focus(){} scrollIntoView(){} setAttribute(){} after(el){this.next=el}
  append(...args){this.children.push(...args)}
  prepend(...args){this.children.unshift(...args)}
  replaceChildren(...args){this.children=[...args]}
 }
 const $=id=>nodes.get(id)||new Element(id)
 const make=(name,text='')=>new Element('',text)
 const ctx={$,make,console,Date:{now:()=>now},setTimeout:()=>1,clearTimeout(){},
  text:(id,text)=>$(id).textContent=text,
  addButton:(parent,text,onclick)=>{let e=make('button',text);e.onclick=onclick;parent.append(e);return e},
  document:{querySelectorAll:()=>[]},current:'pc',stopGeneration:1,busy:'',scanning:false,readingDisplays:false,
  displayReady:()=>true,targetDisplay:null,displays:[{id:'DISPLAY1',width:1440,height:900}],
  layoutKey:JSON.stringify,refreshDisplays:async()=>true,
  __TAURI__:{event:{listen:()=>Promise.resolve(()=>{})}},
  evidence:(name,p)=>{proofs.push([name,p])},openReceipt(){},line:s=>make('p',s),
  resetActivity:()=>{$('pcReceipt').hidden=true;$('hostLog').replaceChildren()},
  action:async(label,fn)=>{
   assert(!ctx.busy)
   ctx.busy=label;ctx.syncConnections()
   try{await fn()}finally{ctx.busy='';ctx.syncConnections()}
  },
  invoke:async(command,payload)=>{
   calls.push([command,JSON.stringify(payload)])
   if(command==='access_list'){
    const editors=[{id:'first',app:'Notepad',title:'Title A'},{id:'second',app:'Notepad++',title:'Title B'}]
    if(mode==='duplicate')editors[1]={...editors[0],id:'second'}
    if(mode==='lookalike')editors[1].app='Notepad+'
    return {windows:compare?[win,...editors]:[win],anchor}
   }
   if(compare){
    assert.equal(command,'selection_compare')
    assert.deepEqual(structuredClone(payload),{left:'first',right:'second'})
    if(mode==='declined')throw Error('Approval declined')
    if(mode==='stopped')ctx.stopGeneration++
    if(mode==='drift')$('selectionLeft').value='second'
    const right={id:'second',bytes:18,lines:2}
    if(mode==='wrong-editor')right.id='first'
    if(mode==='wrong-size')right.bytes=19
    if(mode==='oversize')right.bytes=4097
    if(mode==='overlines')right.lines=33
    if(mode==='expired')now+=181000
    if(mode==='hardware')anchor.public_key='04'+pin+pin
    return {left:{id:'first',bytes:18,lines:2},right,equal:mode!=='different',
     anchor:{...anchor,count:mode==='missing'?3:4}}
   }
   const control=active?{id:'opaque-control',label:'Overview',role:'TabItem',state:'selected',actions:[],x:22,y:44}:
    {id:'opaque-control',label:'Show grid',role:'CheckBox',state:'off',actions:['toggle'],x:44,y:80}
   const controls=mode==='twins'?[control,{...control,id:'other'}]:[control]
   if(mode==='ok')controls.push({...control,id:'unsupported',actions:['unsupported']},
    {...control,id:'mixed',actions:['toggle','unsupported']})
   if(command==='access_inspect')return {window:{...win},controls:propose?controls:[],anchor}
   if(propose){
    assert.equal(command,'access_propose')
    assert.equal(JSON.stringify(payload),JSON.stringify({target:win.id,label:query}))
    const result={window:{...win},control:{...control},anchor}
    if(mode==='ambiguous')result.control=null
    if(mode==='wrong-window')result.window.title='Another'
    if(mode==='wrong-control')result.control.id='new'
    if(mode==='wrong-action')result.control.actions=['write']
    if(mode==='selected-drift')result.control.actions=['select']
    if(mode==='drift')result.control.x++
    if(mode==='state')result.control.state='on'
    if(mode==='missing')result.anchor={run:anchor.run}
    if(mode==='denied')throw Error('Denied')
    if(mode==='late')now+=181000
    if(mode==='stopped')ctx.stopGeneration++
    if(mode==='different')$('accessIntent').value='Show rulers'
    return result
   }
   assert.equal(command,'capture_once')
   assert.equal(JSON.stringify(payload),JSON.stringify({target:win.id}))
   if(mode==='declined')throw new Error('Approval declined or interrupted.')
   if(mode==='secret')throw new Error('Windows could not verify the app signature or access this control.')
   if(mode==='obscured')throw new Error('Window unavailable, obscured or focus changed.')
   if(mode==='stopped')ctx.stopGeneration++
   const report={app,width:488,height:313,sha256:pin,anchor}
   if(mode==='forged')report.app='Clock'
   if(mode==='missing')report.anchor={run:'other'}
   if(mode==='pixel')report.sha256='fake'
   if(mode==='dimensions')report.height=9000
   if(mode==='late')now+=181000
   return report
  }
 }
 ctx.window=ctx
 vm.runInNewContext(require('./receipt-fields.cjs')+'\n'+code,ctx)
 assert.equal(calls.length,0)
 $('findWindows').onclick()
 await new Promise(setImmediate)
 assert.equal(calls.length,1)
 if(compare){
  const panel=$('selectionCompare'),left=$('selectionLeft'),right=$('selectionRight'),button=$('compareSelections')
  if(mode==='duplicate'||mode==='lookalike'){assert(panel.hidden);return}
  assert(!panel.hidden)
  panel.open=true
  assert.deepEqual([left.value,right.value],['',''])
  left.value=right.value='first';left.onchange()
  assert(button.disabled)
  await button.onclick()
  right.value='approved-window-only';right.onchange()
  await button.onclick()
  assert.equal(calls.length,1)
  right.value='second';right.onchange()
  assert(!button.disabled)
  await button.onclick()
  const good=['ok','different','hardware'].includes(mode)
  assert.equal(calls.length,2)
  assert.equal(proofs.length,good?2:1)
  assert.equal(panel.hidden,true)
  assert.equal(/Selections (match exactly|differ)/.test($('pcResult').textContent),good)
  if(good)assert($('pcResult').textContent.includes(mode==='different'?'differ':'match exactly'))
  return
 }
 $('accessWindows').children[0].onclick()
 await new Promise(setImmediate)
 assert.equal(calls.length,2)
 if(propose){
   for(const s of ['Show',' Show grid','Show  grid','Show grid ','Show\u200b grid','Show grid\n','Ｓhow grid']){
    $('accessIntent').value=s
    $('accessIntent').oninput()
    await $('checkExact').onclick()
    assert.equal(calls.length,2)
   }
   $('accessIntent').value=query
   $('accessIntent').oninput()
   assert.equal($('checkExact').disabled,false)
   await $('checkExact').onclick()
   assert.equal(calls.length,3)
   const valid=mode==='ok'||mode==='ambiguous'||mode==='hosted'||mode==='selected'
   assert.equal(proofs.length,valid?3:2,mode)
   assert.equal($('accessInspection').hidden,!valid,mode)
   assert.equal($('accessSelection').hidden,true)
   assert.equal($('accessPreview').disabled,true)
   assert.equal($('pcResult').textContent.includes('Exact match'),mode==='ok'||mode==='hosted'||mode==='selected')
   if(mode==='selected'){
    assert.match($('pcResult').textContent,/No action taken/)
    assert.equal($('accessControls').children.length,1)
    const row=$('accessControls').children[0]
    assert.match(row.children[1].textContent,/Selected · Read only/)
    assert.equal(row.onclick,undefined)
   }
   if(mode==='hosted'){
    assert.match($('accessTitleText').textContent,/host executable/)
    assert.match($('pcResult').textContent,/No action taken/)
    assert.equal($('accessControls').children.length,1)
    assert.equal($('accessControls').children[0].onclick,undefined)
   }
   if(mode==='ok'){
    assert.equal($('accessControls').children.length,1)
    $('accessControls').children[0].onclick()
    assert.equal($('accessSelection').hidden,false)
    assert.equal(calls.length,3)
   }
   return
 }
 if(mode==='expired')now+=181000
 if(mode==='display')ctx.displays[0].width-=2
 await $('checkFrame').onclick()
 const blocked=['expired','display','unsupported'].includes(mode)
 assert.equal(calls.length,blocked?2:3)
 assert.equal(proofs.length,mode==='ok'?3:2)
 if(mode==='ok'){
   assert($('pcResult').textContent.includes('488 × 313'))
   assert($('hostLog').children[0].textContent.includes(pin))
   assert(!$('pcReceipt').hidden)
   assert(calls.every(([cmd])=>!cmd.includes('model')))
 }else if(!blocked){
   assert($('pcReceipt').hidden)
   assert(!String($('pcResult').textContent).includes('checked locally'))
   if(mode==='declined')assert($('pcResult').textContent.includes('cancelled'))
   if(mode==='secret')assert($('pcResult').textContent.includes('blocked'))
 }
 await $('checkFrame').onclick()
 assert.equal(calls.length,blocked?2:3)
}
;(async()=>{
 const tests=['ok','declined','secret','obscured','unsupported','expired','late','display','stopped','forged','missing','pixel','dimensions']
 for(const mode of tests)await scenario(mode)
 const proposals=['ok','hosted','selected','selected-drift','ambiguous','wrong-window','wrong-control','wrong-action','drift','state','missing','late','stopped','different','denied','twins']
 for(const mode of proposals)await scenario(mode,true)
 const comparisons=['ok','different','duplicate','lookalike','wrong-editor','wrong-size','oversize','overlines','hardware','stopped','expired','declined','drift','missing']
 for(const mode of comparisons)await scenario(mode,false,true)
 console.log('PASS '+comparisons.length+' selected-range comparison scenarios using opaque IDs only.')
 console.log('PASS '+tests.length+' frame and '+proposals.length+' candidate IPC tests without a model or native action.')
})().catch(e=>{console.error(e);process.exitCode=1})
