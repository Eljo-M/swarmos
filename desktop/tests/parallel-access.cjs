// SPDX-License-Identifier: MIT
// Synthetic DOM, clock, native events and IPC only. No GUI, model or app launches.
'use strict'
const vm=require('node:vm'), assert=require('node:assert/strict')
const path=require('node:path'), fs=require('node:fs')
const sources=['parallel-access','access'].map(name=>fs.readFileSync(path.resolve(__dirname,'../ui/'+name+'.js'),'utf8'))
const run='a'.repeat(32),approval='b'.repeat(64)
const w=[0,1,2,3,4].map(i=>({id:'opaque-'+i,app:'Window '+i,title:'Example '+i}))
const anchor={v:1,run,final_hash:approval,public_key:approval,nonce:approval,count:5}
const wait=()=>new Promise(setImmediate)

async function scenario(mode){
 let now=1000
 const nodes=new Map(),calls=[],events={},records=[],errors=[]
 class Element{
  constructor(id='',text=''){this.textContent=text;this.style={};this.children=[];this.value='';this.hidden=false;this.disabled=false;this.parentElement={};if(id)this.id=id}
  set id(id){nodes.set(id,this)}
  get childElementCount(){return this.children.length}
  after(){}focus(){}setAttribute(){}scrollIntoView(){}
  append(...args){this.children.push(...args)}
  prepend(...args){this.children.unshift(...args)}
  replaceChildren(...args){this.children=[...args]}
  content(){return [this.textContent,...this.children.map(el=>el.content())].join(' ')}
 }
 const $=id=>nodes.get(id)||new Element(id)
 const make=(_,text='')=>new Element('',text)
 const overlay=mode!=='off'&&mode!=='unexpected-markers'
 const ctx={$,make,console,tab:()=>{},setTimeout:()=>1,clearTimeout(){},Date:{now:()=>now},text:(id,v)=>$(id).textContent=v,
  addButton:(parent,t,fn)=>{const b=make('button',t);b.onclick=fn;parent.append(b);return b},
  document:{querySelectorAll:()=>[]},current:'pc',busy:'',scanning:false,readingDisplays:false,
  targetDisplay:null,displays:[{id:'display1',x:-1280,y:-168,width:1280,height:800,dpi:96,primary:true}],layoutKey:JSON.stringify,displayReady:()=>true,
  refreshDisplays:async()=>true,stopGeneration:1,seatInk:{agent1:'green',agent2:'purple'},
  __TAURI__:{event:{listen:async(name,fn)=>{events[name]=fn;return ()=>{}}}},
  evidence:(name,a)=>records.push([name,a]),openReceipt(){},resetActivity(){},
  action:async(label,fn)=>{
   assert(!ctx.busy);ctx.busy=label;ctx.syncConnections()
   try{await fn()}catch(e){errors.push(String(e))}finally{ctx.busy='';ctx.syncConnections()}
  },
  invoke:async(cmd,args)=>{
   calls.push(cmd)
   switch(cmd){
    case 'access_list':return {windows:w,anchor:{...anchor,count:2}}
    case 'parallel_preview':{
     assert.equal(JSON.stringify(args),JSON.stringify({targets:[w[1].id,w[0].id],overlay}))
     const p={run,approval,overlay,expires_utc_ms:now+90000,windows:[w[1],w[0]]}
     if(mode==='swapped')p.windows.reverse()
     if(mode==='expanded')p.overlay=!p.overlay
     if(mode==='stale')p.expires_utc_ms=now-1
     return p
    }
    case 'parallel_run':{
     assert.equal(JSON.stringify(args),JSON.stringify({approval}))
     if(mode==='declined')throw Error('Declined')
     const lanes=[0,1].map(slot=>{
      events['parallel-step']({payload:{slot,run,stage:'starting',elapsed_ms:1}})
      const controls=[{label:'Ruler',role:'CheckBox',state:slot?'on':'off'}]
      const markers=mode==='off'?[]:[{index:0,x:-314,y:95,elapsed_ms:320}]
      return {slot,scan:{start_us:slot*80000,end_us:slot*80000+200000,controls,markers}}
     })
     const timeline={version:1,lanes,max_pair_overlap_us:120000}
     const report={anchor:{...anchor},approval,timeline}
     if(mode==='stop')ctx.stopGeneration++
     if(mode==='wrong-anchor')report.anchor.run='1'.repeat(32)
     if(mode==='wrong-grant')report.approval='3'.repeat(64)
     if(mode==='swapped-lanes')lanes.reverse()
     if(mode==='wrong-marker')lanes[0].scan.markers[0].index=1
     if(mode==='outside-x')lanes[0].scan.markers[0].x=0
     if(mode==='outside-y')lanes[0].scan.markers[0].y=-169
     if(mode==='too-early')lanes[0].scan.markers[0].elapsed_ms=198
     if(mode==='long-scan')lanes[0].scan.end_us=14500001
     if(mode==='wrong-overlap')timeline.max_pair_overlap_us++
     if(mode==='partial'){lanes[0].scan=null;timeline.max_pair_overlap_us=0}
     if(mode==='empty'){lanes[0].scan.controls=[];lanes[0].scan.markers=[]}
     return report
    }
    default:throw Error('Unexpected IPC '+cmd)
   }
  }
 }
 ctx.window=ctx
 const session=vm.createContext(ctx)
 vm.runInContext(require('./receipt-fields.cjs'),session)
 for(const code of sources)vm.runInContext(code,session)
 ctx.openAccess({compare:true})
 assert.deepEqual(calls,[])
 $('findWindows').onclick();await wait()
 const picker=$('parallelPicker'),rows=$('readerChoices'),result=$('readerResult')
 assert(!picker.hidden&&picker.open)
 assert(rows.children.every(row=>!row.children[0].checked))
 const pick=i=>{const f=rows.children[i].children[0];f.checked=!f.checked;f.onchange()}
 pick(1)
 assert($('readerReview').disabled)
 pick(0)
 assert(!$('readerReview').disabled)
 pick(2);pick(3);assert(rows.children[4].children[0].disabled);pick(3);pick(2)
 $('readerMarkers').checked=overlay;$('readerMarkers').onchange()
 await $('readerReview').onclick()
 assert.deepEqual(calls,['access_list','parallel_preview'])
 if(['swapped','expanded','stale'].includes(mode)){
  assert.equal(errors.length,1);assert($('readerContinue').disabled);return
 }
 assert.equal(errors.length,0)
 assert(!$('readerContinue').disabled)
 if(mode==='edit')pick(2)
 if(mode==='review-stop')ctx.stopGeneration++
 if(mode==='expiry')now+=90001
 if(mode==='leave')ctx.leaveOffice()
 await $('readerContinue').onclick()
 await $('readerContinue').onclick()
 if(['edit','expiry','leave','review-stop'].includes(mode)){
  assert.equal(calls.length,2);return
 }
 assert.deepEqual(calls,['access_list','parallel_preview','parallel_run'])
 if(['ok','partial','off','empty'].includes(mode)){
  assert.equal(errors.length,0);assert(!result.hidden)
  assert.equal(records.length,2)
  assert(result.content().includes(mode==='partial'?'Unavailable':'120 ms'))
  assert.equal(result.content().includes('ruler differs'),['ok','off'].includes(mode))
  assert.equal(result.content().includes('Shown at'),mode!=='off')
  if(mode==='empty')assert(result.content().includes('No supported controls'))
 }else{
  assert.equal(errors.length,1);assert.equal(records.length,1);assert(result.hidden)
 }
}
;(async()=>{
 const modes=['ok','partial','empty','off','swapped','stale','expanded','edit','expiry','leave','declined','stop','review-stop','wrong-anchor','wrong-grant','swapped-lanes','wrong-marker','unexpected-markers','wrong-overlap','outside-x','outside-y','too-early','long-scan']
 for(const mode of modes){try{await scenario(mode)}catch(e){console.error(mode);throw e}}
 console.log('Parallel Windows readers passed '+modes.length+' offline scenarios')
})().catch(e=>{console.error(e);process.exitCode=1})
