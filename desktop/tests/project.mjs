// SPDX-License-Identifier: MIT
// node desktop/tests/project.mjs
// Run real UI decision and dispatch functions against a tiny DOM and IPC spy.
// No model, files, Windows companion or backend are invoked.
import fs from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'

const read=file=>fs.readFileSync(new URL('../ui/'+file,import.meta.url),'utf8')
const source=read('chat.js')
const html=read('index.html')
function extract(from,to){
  const a=source.indexOf(from), b=source.indexOf(to,a+1)
  assert(a>=0&&b>a,'Review UI boundaries at '+from)
  return source.slice(a,b)
}
const code=read('intents.js')+'\n'+extract('let displays=', 'window.syncChat=')+
  extract('function projectReady(', 'const hostEvents=')+
  extract('function hostRun(', "sizing();inventory('scan')")
function make(tag,textContent='',className=''){
  return {
    tag,textContent,className,children:[],dataset:{},style:{},open:false,value:'',
    setAttribute(name,val){this[name]=val},
    append(...nodes){this.children.push(...nodes)},
    replaceChildren(){this.children=[]},
    before(node){this.projectFirst=node===get('csvProject')},
    after(node){this.projectFirst=node!==get('csvProject')},
    querySelectorAll(name){return this.children.filter(c=>c.tag===name)},
    click(){if(!this.disabled)this.onclick()}
  }
}
const elements=new Map()
for(const [,tag,id] of html.matchAll(/<(\w+)[^>]*?\sid="([^"]+)"/g)){
  assert(!elements.has(id),'Duplicate id '+id)
  elements.set(id,make(tag))
}
function get(id){
  assert(elements.has(id),'Missing element '+id)
  return elements.get(id)
}
const calls=[],proof=[]
const main={id:'DISPLAY1',x:0,y:0,width:1920,height:1040,dpi:96,primary:true}
const second={id:'DISPLAY2',x:-1920,y:-200,width:1920,height:1080,dpi:144,primary:false}
let screens=[main]
let job,warning=''
const sandbox={
  $:get,make,line:(t,c)=>make('div',t,c),window:{},
  addButton:(parent,label,onclick)=>{const b=make('button',label);b.onclick=onclick;parent.append(b);return b},
  document:{querySelectorAll:()=>[]},
  text:(id,t)=>get(id).textContent=t,
  current:'panels',selected:null,hostTurn:null,hostEvents:Promise.resolve(),busy:'',scanning:false,stopGeneration:0,
  evidence:label=>proof.push(label),notice:t=>{warning=t},
  action:(_,fn)=>{job=fn()},
  invoke:async(cmd,args)=>{
    if(cmd==='displays')return screens.slice()
    calls.push([cmd,{...args}])
    return {anchor:{},message:'finished',folder:'test'}
  }
}
vm.runInNewContext(code,sandbox,{timeout:250,contextCodeGeneration:{strings:false,wasm:false}})
sandbox.syncChat()
await sandbox.refreshDisplays()
assert(get('launchNotes').disabled&&get('launchProject').disabled)
let cases=0
for(const analysis of [null,{summary:'3 rows · 1 blank',anchor:{final_hash:'0123456789abcdef'}}]){
  for(let count=0;count<=4;count++){
    const id='turn-'+cases
    const agents=Array.from({length:count},(_,i)=>({role:'Role'+i,output:'Output '+i}))
    const expected=!!analysis&&count>=2
    calls.length=0
    sandbox.prepareHost({id,analysis,agents,answer:'Direct answer'})
    const preview=get('projectPreview'), notes=get('nativePreview')
    assert.equal(preview.hidden,!expected)
    assert.equal(get('projectSetup').hidden,expected)
    assert.equal(get('notesWorkspace').projectFirst,expected)
    assert.equal(get('launchProject').disabled,!expected)
    assert.equal(notes.children.length,Math.max(1,count))
    assert.equal(preview.children.length,expected?count+1:0)
    if(expected){
      assert.equal(preview.children[0].children[1].textContent,analysis.summary)
      const files=['Table.tsv','Checks.txt','Agent-3.txt','Agent-4.txt']
      agents.forEach((a,i)=>{
        const item=preview.children[i+1].children[1]
        assert.equal(item.children[0].textContent,a.role+' → '+files[i])
        if(i>=2)assert.equal(item.children[1].children[1].textContent,a.output)
      })
    }
    sandbox.busy='Thinking'
    sandbox.syncChat()
    get('launchProject').click()
    get('launchNotes').click()
    sandbox.busy=''
    sandbox.syncChat()
    sandbox.hostRun('stale-id','',true)
    await job
    assert.equal(calls.length,0,'Preview, frozen or stale interaction triggered a host action')
    get('launchNotes').click()
    await job
    assert.deepEqual(calls,[['host_action',{id,expr:'',project:false,display:null}]])
    assert(notes.children.every(r=>r.open))
    assert.equal(proof.at(-1),'Windows · Notes')
    get('launchProject').click()
    await job
    assert.equal(calls.length,expected?2:1)
    if(expected){
      assert.deepEqual(calls[1],['host_action',{id,expr:'',project:true,display:null}])
      assert(notes.children.every(r=>!r.open))
      assert.equal(proof.at(-1),'Windows · CSV report')
    }
    cases++
  }
}
calls.length=0
for(const expr of ['2;run','14 × 27']){
  get('expr').value=expr
  get('calc').onsubmit({preventDefault(){}})
  await job
}
assert(warning)
assert.deepEqual(calls,[['host_action',{id:null,expr:'14*27',project:false,display:null}]])
assert.equal(proof.at(-1),'Windows · Calculator')
calls.length=0
get('launchNotes').click()
sandbox.stopGeneration++
await job
assert.equal(calls.length,0,'Stop during display preflight failed to cancel the launch')
screens=[main,second]
await sandbox.refreshDisplays()
assert(get('launchNotes').disabled&&get('launchProject').disabled)
get('calc').onsubmit({preventDefault(){}})
await job
assert.equal(calls.length,0)
get('displayMap').children[0].click()
get('launchProject').click()
await job
assert.deepEqual(calls.pop(),['host_action',{id:'turn-9',expr:'',project:true,display:second}])
screens=[main]
get('launchNotes').click()
await job
assert.equal(calls.length,0,'stale display triggered an action')
assert(get('launchNotes').disabled&&get('launchProject').disabled)
get('display').value=main.id
get('display').onchange()
get('launchNotes').click()
await job
assert.deepEqual(calls.pop(),['host_action',{id:'turn-9',expr:'',project:false,display:main}])
screens=[]
await sandbox.refreshDisplays()
assert(get('launchNotes').disabled&&get('launchProject').disabled)
console.log(cases+'/10 CSV approval combinations passed plus display selection, disconnection, preflight Stop, busy and calculator routing checks')
