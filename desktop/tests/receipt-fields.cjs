// SPDX-License-Identifier: MIT
// Exact native wire shapes and display wording only. These tests do not
// verify cryptography or attest a physical TPM.
'use strict'
const fs=require('node:fs'), path=require('node:path'), vm=require('node:vm')
const assert=require('node:assert/strict')
function slice(file,start,end){
 const source=fs.readFileSync(path.resolve(__dirname,'../ui/'+file+'.js'),'utf8')
 const from=source.indexOf(start),to=source.indexOf(end,from)
 assert(from>=0&&to>from)
 return source.slice(from,to)
}
const fields=slice('app','function receiptSigner(','const icons=')
module.exports=fields
if(require.main===module){
 const block=slice('chat','function evidence(','function openReceipt(')
 const elements=[]
 const ctx={make:(type,text)=>({type,text,append(...items){this.items=items}}),$:()=>({prepend:e=>elements.push(e)})}
 vm.runInNewContext(fields+'\n'+block,ctx)
 const digest='abcd'.repeat(16)
 const point='04'+digest+digest
 const anchor={count:1,run:'a'.repeat(32),v:1,nonce:digest,final_hash:digest,public_key:digest}
 for(const [key,alg] of [[digest,'Ed25519-SW'],[point,'ES256-TPM-PCP']]){
  const a={...anchor,public_key:key}
  assert.equal(ctx.receiptSigner(key),alg)
  assert.equal(ctx.receiptFields(a),true)
  ctx.evidence('Example',a)
  const [summary,note,raw]=elements.at(-1).items
  assert.match(summary.text,/1 signed record$/)
  assert(note.text.includes(alg))
  assert.match(note.text,key===point?/P-256.*not been independently verified/:/software key.*No hardware attestation/)
  assert.deepEqual(JSON.parse(raw.text),a)
  for(const column of ['nonce','final_hash']){
   for(const value of [point,null,digest.toUpperCase(),digest.slice(1),digest+'0',[digest],42]){
    assert.equal(ctx.receiptFields({...a,[column]:value}),false)
   }
  }
 }
 for(const key of [null,undefined,'',[digest],digest.toUpperCase(),digest+'\n',digest.slice(1),
  point.slice(2),point+'0',point.slice(0,-1),point.toUpperCase(),'02'+digest+digest,'03'+digest]){
  assert.equal(ctx.receiptSigner(key),null)
  assert.equal(ctx.receiptFields({...anchor,public_key:key}),false)
  ctx.evidence('Invalid',{...anchor,public_key:key})
  assert.doesNotMatch(elements.at(-1).items[0].text,/signed/)
  assert.match(elements.at(-1).items[1].text,/unavailable/)
 }
 console.log('PASS receipt signer wire formats, exact digests, hardware caution and unknown keys')
}
