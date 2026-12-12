// SPDX-License-Identifier: MIT
// Real picker code with a private DOM and strict IPC doubles. No native calls.
'use strict'
const vm=require('node:vm'),fs=require('node:fs'),path=require('node:path')
const assert=require('node:assert/strict')
const source=require('./receipt-fields.cjs')+'\n'+fs.readFileSync(path.resolve(__dirname,'../ui/launch.js'),'utf8')
class El{
 constructor(tag,text=''){this.tag=tag;this.textContent=text;this.children=[];this.attr={};this.isConnected=true}
 setAttribute(k,v){this.attr[k]=v}
 append(...xs){this.children.push(...xs)}
 replaceChildren(...xs){this.children=xs}
 addEventListener(k,fn){this['on'+k]=fn}
 scrollIntoView(){}
 contains(v){return this===v||this.children.some(c=>c.contains(v))}
 get all(){return this.children.flatMap(c=>[c,...c.all])}
 querySelectorAll(sel){return this.all.filter(c=>sel==='input,button'?['input','button'].includes(c.tag):c.attr['aria-disabled']==='true')}
}
async function scenario(mode){
 const node=new El('div'),status=new El('p'),calls=[],proofs=[],handoffs=[],errors=[]
 const list=['Paint','Word','Google Chrome','Excel','Notepad','Notepad++'].map((name,i)=>({name,id:String(i).repeat(64),kind:i?'desktop':'packaged'}))
 if(mode==='ambiguous')list.push({...list[0],id:'a'.repeat(64)})
 const pin='a'.repeat(64),run='b'.repeat(32)
 let time=1000,review
 const ctx={busy:'',current:'chat',stopGeneration:0,document:{},Date:{now:()=>time},
  make:(tag,text)=>new El(tag,text),line:text=>new El('div',text),
  addButton:(parent,text,onclick)=>{const b=new El('button',text);b.onclick=onclick;parent.append(b);return b},
  openAccess:scope=>handoffs.push(structuredClone(scope)),
  evidence:(label,anchor)=>proofs.push(anchor),
  action:async(label,fn)=>{
   assert(!ctx.busy)
   ctx.busy=label
   try{await fn()}catch(err){errors.push(err)}finally{ctx.busy=''}
  },
  invoke:async(cmd,args)=>{
   calls.push([cmd,structuredClone(args)])
   if(cmd==='launch_list')return structuredClone(list)
   if(cmd==='launch_batch_preview'){
    const entries=args.ids.map(id=>({...list.find(a=>a.id===id)}))
    review={approval:pin,entries,expires_utc_ms:time+90000,run}
    if(mode==='reordered')entries.reverse()
    if(mode==='wrong-label')entries[0].name='Other'
    if(mode==='stopped')ctx.stopGeneration++
    return review
   }
   assert.equal(cmd,'launch_batch_run')
   assert.deepEqual(structuredClone(args),{approval:pin})
   if(mode==='declined')throw Error('Cancelled by the operator')
   const results=review.entries.map(a=>({...a,status:'accepted'}))
   const anchor={v:1,run,public_key:pin,nonce:pin,final_hash:pin,count:results.length+1}
   if(mode==='wrong-result')results[0].id=pin
   if(mode==='bad-proof')anchor.count--
   if(mode==='wrong-run')anchor.run='e'.repeat(32)
   if(mode==='different-plan')return {approval:run,anchor,results}
   if(mode==='bad-order')results[0].status='blocked'
   if(mode==='skipped')results[0].status='not_requested'
   if(mode==='partial'){results[1].status='unknown';results[2].status='not_requested'}
   if(mode==='tpm')anchor.public_key='04'+pin+pin
   return {approval:pin,anchor,results}
  }
 }
 ctx.window=ctx
 vm.runInNewContext(source,ctx)
 const hinted=mode!=='manual'
 await ctx.runLauncher(hinted?{query:'Word, Paint and chrome',apps:['Word','Paint','chrome']}:{query:'Word'},{node,status})
 const buttons=()=>node.all.filter(b=>b.tag==='button')
 const by=label=>buttons().find(b=>b.textContent===label)
 const tap=async b=>{assert(b&&!b.disabled,b?.textContent||mode);b.onclick();await new Promise(setImmediate)}
 if(mode==='ambiguous'){
  assert(node.all.some(n=>n.textContent.includes('repeated · Paint')))
  assert(!buttons().some(b=>b.textContent.includes('Paint ×')))
  assert.equal(calls.length,1)
  return
 }
 if(!hinted){
  await tap(by('Select multiple apps'))
  assert(by('Review launches').disabled)
  for(const n of ['Paint','Word','Google Chrome','Excel'])await tap(buttons().find(b=>b.attr['aria-label']?.startsWith('Add '+n+' · ')))
  assert(buttons().filter(b=>b.textContent==='Add').every(b=>b.disabled))
  await tap(by('4  Excel ×'))
 }
 assert.deepEqual(calls,[['launch_list',undefined]])
 await tap(by('Review launches'))
 assert.deepEqual(calls[1],['launch_batch_preview',{ids:(hinted?[1,0,2]:[0,1,2]).map(i=>list[i].id)}])
 if(['stopped','wrong-label','reordered'].includes(mode)){
  assert.equal(errors.length,1);assert(!by('Continue to Windows'));return
 }
 const send=by('Continue to Windows')
 if(mode==='expired')time+=90001
 if(mode==='edited')await tap(by('Edit selection'))
 await tap(send)
 if(['expired','edited'].includes(mode)){assert.equal(calls.length,2);return}
 assert.equal(calls.length,3)
 assert.equal(handoffs.length,0)
 if(['bad-order','skipped','bad-proof','wrong-run','wrong-result','different-plan','declined'].includes(mode)){
  assert.equal(errors.length,1);assert.equal(proofs.length,0);assert(!by('Choose windows to compare'));return
 }
 assert.equal(errors.length,0)
 assert.equal(proofs.length,1)
 assert.match(status.textContent,mode==='partial'?/stopped/:/accepted/)
 await tap(by('Choose windows to compare'))
 assert.deepEqual(handoffs,[{compare:true}])
 assert.equal(calls.length,3)
}
;(async()=>{
 const cases=['ok','manual','ambiguous','tpm','edited','expired','stopped','reordered','wrong-label','bad-order','skipped','bad-proof','wrong-run','wrong-result','different-plan','declined','partial']
 for(const mode of cases)await scenario(mode)
 console.log('PASS '+cases.length+' batch picker and approval cases without launching any apps.')
})().catch(e=>{console.error(e);process.exitCode=1})
