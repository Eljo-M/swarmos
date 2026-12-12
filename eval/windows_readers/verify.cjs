// SPDX-License-Identifier: MIT
// Offline, synthetic fixture only. Uses Node built-ins. No input paths, URLs or app calls.
'use strict'
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
const crypto=require('node:crypto')
const pin='f3b5dbf733d2c22f4a8751f049a8c65420aa0dfe23b8632fa07c54bade2d9714'
const hash=(...data)=>data.reduce((h,x)=>h.update(x),crypto.createHash('sha256')).digest('hex')
const jsonHash=x=>hash(JSON.stringify(x))
const hex=v=>Buffer.from(v,'hex')
const verbs=['access.readers.review','access.readers.authorize','access.reader.0','access.reader.1','access.readers.finish']
const states=['prepared','verified','observed','observed','verified']
const labels=['Show grid','Show details','Notes','Show preview','Show ruler','Word wrap']
function tree(level){
 while(level.length>1){
  const next=[]
  for(let i=0;i<level.length;i+=2)
   next.push(i+1===level.length?level[i]:hash(Buffer.from([1]),hex(level[i]),hex(level[i+1])))
  level=next
 }
 return level[0]
}
function decode(line){
 const row=JSON.parse(line)
 assert.equal(JSON.stringify(row),line)
 assert.deepEqual(Object.keys(row),['alg','public_key','body','signature'])
 assert.match(row.public_key,/^(?:[0-9a-f]{64}|04[0-9a-f]{128})$/)
 assert.match(row.signature,/^[0-9a-f]{128}$/)
 assert.match(row.body,/^(?:[0-9a-f]{2})+$/)
 return row
}
// Choose the one accepted algorithm from an independent anchor. Never use a
// receipt's own algorithm field to choose its verifier or retry another scheme.
function authenticated(pin,row){
 assert.equal(row.public_key,pin)
 assert.match(row.signature,/^[0-9a-f]{128}$/)
 const body=hex(row.body)
 const input=Buffer.concat([Buffer.from('SwarmOS/receipt/v1\0'),body])
 if(/^[0-9a-f]{64}$/.test(pin)){
  assert.equal(row.alg,'Ed25519-SW')
  const key=crypto.createPublicKey({key:hex('302a300506032b6570032100'+pin),format:'der',type:'spki'})
  assert(crypto.verify(null,input,key,hex(row.signature)))
 }else{
  assert.match(pin,/^04[0-9a-f]{128}$/)
  assert.equal(row.alg,'ES256-TPM-PCP')
  const key=crypto.createPublicKey({key:hex('3059301306072a8648ce3d020106082a8648ce3d030107034200'+pin),format:'der',type:'spki'})
  assert(crypto.verify('sha256',input,{key,dsaEncoding:'ieee-p1363'},hex(row.signature)))
 }
 return body
}
function chain(anchor,receipts,plan,policy,ops,statuses,outputs){
 assert.equal(anchor.count,ops.length)
 assert.equal(anchor.v,1)
 const lines=receipts.toString('utf8').split('\n')
 assert.equal(lines.pop(),'')
 assert.equal(lines.length,ops.length)
 let previous='0'.repeat(64),pre=hash('windows.uia.initial')
 const leaves=[]
 for(const [i,line] of lines.entries()){
  const body=authenticated(anchor.public_key,decode(line))
  assert.match(outputs[i],/^[a-f0-9]{64}$/)
  leaves.push(hash(Buffer.from([0]),hex(outputs[i])))
  const expected={v:1,run:anchor.run,seq:i,nonce:anchor.nonce,plan_hash:plan,
    pre_state_hash:pre,post_state_hash:outputs[i],tool_invocations:[ops[i]],policy_proof:policy,
    rollback_pointer:'none',previous,merkle_root:tree(leaves),status:statuses[i]}
  assert.equal(body.toString('utf8'),JSON.stringify(expected))
  previous=hash(body);pre=outputs[i]
 }
 assert.equal(previous,anchor.final_hash)
}
function checkScan(data,on){
 assert.equal(data.version,1)
 assert.deepEqual(data.lanes.map(l=>l.slot),[0,1])
 const reads=data.lanes.map(l=>l.scan)
 const sorted=[...labels].sort()
 for(const [i,s] of reads.entries()){
  assert(Number.isSafeInteger(s.start_us)&&Number.isSafeInteger(s.end_us)&&s.start_us>=0&&s.end_us>s.start_us)
  assert.deepEqual(s.controls.map(c=>c.label).sort(),sorted)
  for(const c of s.controls){
   const [role,state]=c.label==='Notes'?['Edit','empty']:c.label==='Show details'?['Button','ready']:['CheckBox','off']
   assert.deepEqual(c,{role,label:c.label,state})
  }
  // Rust sorts controls spatially. Markers retain the order of native UIA observation.
  assert.deepEqual(s.markers.map(m=>s.controls[m.index].label),on?labels:[])
  let prev=Math.floor((s.end_us-s.start_us)/1000)
  for(const m of s.markers){
   assert([m.index,m.x,m.y,m.elapsed_ms].every(Number.isSafeInteger))
   assert(m.elapsed_ms>=prev&&m.elapsed_ms<=14500)
   prev=m.elapsed_ms
  }
 }
 const overlap=Math.min(...reads.map(s=>s.end_us))-Math.max(...reads.map(s=>s.start_us))
 assert.equal(data.max_pair_overlap_us,overlap)
 assert(overlap>0)
 const times=reads.map(s=>s.markers.map(m=>m.elapsed_ms))
 if(on)assert.notDeepEqual(times[0],times[1])
 return {overlay:on,overlap_us:overlap,scan_us:reads.map(s=>s.end_us-s.start_us),
   counts:reads.map(s=>s.controls.length),arrivals_ms:times}
}
function get(file){
 const dir=path.join(__dirname,'evidence'),p=path.join(dir,file)
 for(const part of [dir,path.dirname(p)])assert(fs.lstatSync(part).isDirectory())
 const info=fs.lstatSync(p)
 assert(info.isFile()&&info.size>0&&info.size<=131072)
 return fs.readFileSync(p)
}
function verify(){
 // Separate public P-256 signature vector. It makes no hardware assertion.
 const point='048723edf0685ded5d334fe33f980ed5daa59864ff5459fb558201d8e7018f5e906562fa4b02c8adbdabbb0a21e37146275a2580d238ca1d82212b564a440a53fa'
 const vector=JSON.parse(fs.readFileSync(path.join(__dirname,'../receipt_verifier/vectors/receipt.jsonl')))
 assert.equal(hash(authenticated(point,vector)),'8159630e5bb11a679f58a217e66cf47e820ec36380e52b6e8c4065a898cf0f55')
 assert.throws(()=>authenticated(point,{...vector,alg:'Ed25519-SW'}))
 assert.throws(()=>authenticated(point,{...vector,signature:'00'.repeat(64)}))
 assert.throws(()=>authenticated(point,{...vector,body:vector.body+'00'}))
 const result=get('result.json')
 assert.equal(hash(result),pin)
 const {test_only,sha256,report,fixture_edits_and_activations}=JSON.parse(result)
 assert.equal(test_only,true)
 assert.equal(fixture_edits_and_activations,0)
 assert.deepEqual(report.map(r=>r.overlay),[false,true])
 const key=report[0].anchor.public_key,runs=new Set()
 for(const r of report){
  const on=r.overlay,label=on?'on':'off'
  assert(r.stale_refused)
  for(const [dir,anchor] of [[label,r.anchor],[label+'-listing',r.listing_anchor]]){
   assert.deepEqual(get(dir+'/anchor.json'),Buffer.from(JSON.stringify(anchor)))
   assert.equal(anchor.public_key,key)
   assert(!runs.has(anchor.run));runs.add(anchor.run)
  }
  // A redacted bundle can authenticate a commitment but cannot reconstruct
  // the omitted display, process identities or live protected source windows.
  const listing=get(label+'-listing/receipts.jsonl')
  const complete=listing.toString().trimEnd().split('\n').map(s=>JSON.parse(hex(decode(s).body)))
  const listingOutputs=complete.map(b=>b.post_state_hash)
  chain(r.listing_anchor,listing,listingOutputs[0],jsonHash(['windows.uia.v1',sha256.testOnly,'one-display','no-input-injection','no-retry']),
        ['access.list','access.list'],['prepared','observed'],listingOutputs)
  const bytes=get(label+'/timeline.json'),data=JSON.parse(bytes)
  const outputs=[r.plan_hash,r.plan_hash,...data.lanes.map(jsonHash),hash(bytes)]
  const policy=jsonHash(['windows.uia.readers.v1','visible-controls-only','distinct-processes','no-input',on,sha256.testOnly])
  const receipts=get(label+'/receipts.jsonl')
  const check=(body,results)=>chain(r.anchor,body,r.plan_hash,policy,verbs,states,results)
  check(receipts,outputs)
  for(const [field,value] of Object.entries(checkScan(data,on)))assert.deepEqual(r[field],value)
  assert.deepEqual(r.events.map(e=>e.slot+'-'+e.stage).sort(),['0-observed','0-starting','1-observed','1-starting'])
  assert(r.events.every(e=>e.run===r.anchor.run))
  const damaged=outputs.slice();damaged[4]=hash('changed timeline')
  assert.throws(()=>check(receipts,damaged))
  assert.throws(()=>check(receipts.subarray(0,-1),outputs))
  const invalid=receipts.toString().replace(/"signature":"(.)/,(_,s)=>'"signature":"'+(s==='0'?'1':'0'))
  assert.throws(()=>check(Buffer.from(invalid),outputs))
  assert.throws(()=>check(get((on?'off':'on')+'/receipts.jsonl'),outputs))
 }
 console.log('PASS synthetic fixture only. 14 signed records, 4 chains, 2 timelines, separate P-256 vector, 11 rejection tests.')
}
module.exports={hash,jsonHash,chain,checkScan,verbs,states}
if(require.main===module)verify()
