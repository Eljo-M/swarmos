// SPDX-License-Identifier: MIT
// No tool dispatch. A single-use Ed25519 key proves only this handshake.
import {readFileSync,writeFileSync,mkdirSync,openSync,fsyncSync,closeSync} from 'node:fs'
import {join} from 'node:path'
import {strict as assert} from 'node:assert'
import {createHash,generateKeyPairSync,randomBytes,sign,verify,createPublicKey} from 'node:crypto'

const bytes=o=>Buffer.from(JSON.stringify(o))
const digest=b=>createHash('sha256').update(b).digest('hex')
const prefix=Buffer.from('SwarmOS/mesh/v1\0')
const grant=digest('evidence-only')
const origin='laptop-2', peer='laptop-1'
const hex=(s,len)=>typeof s==='string'&&s.length===len&&/^[0-9a-f]+$/.test(s)
const read=p=>{const b=readFileSync(p);assert(b.length<5000);const v=JSON.parse(b);assert(bytes(v).equals(b));return v}
const write=(p,v)=>writeFileSync(p,bytes(v),{flag:'wx'})
function send(path,from,to,nonce,kind,payload_hash){
 const {publicKey,privateKey}=generateKeyPairSync('ed25519')
 const key=publicKey.export({format:'der',type:'spki'}).subarray(-32).toString('hex')
 const header={v:1,id:randomBytes(16).toString('hex'),from,to,nonce,expires_utc_ms:Date.now()+1800000,kind,payload_hash,grant_hash:grant}
 const signature=sign(null,Buffer.concat([prefix,bytes(header)]),privateKey).toString('hex')
 write(path,{header,key,signature})
 console.log('One-use public pin',key,'message digest',digest(bytes(header)))
}
function accept(v,pin,expected,replays){
 assert.deepEqual(Object.keys(v),['header','key','signature'])
 const {header:h,key,signature}=v
 assert(hex(pin,64)&&key===pin&&hex(signature,128))
 assert.deepEqual(Object.keys(h),['v','id','from','to','nonce','expires_utc_ms','kind','payload_hash','grant_hash'])
 assert(h.v===1&&hex(h.id,32)&&hex(h.nonce,64)&&h.grant_hash===grant)
 assert(Number.isSafeInteger(h.expires_utc_ms)&&h.expires_utc_ms>Date.now()&&h.expires_utc_ms<=Date.now()+1860000)
 for(const [k,x] of Object.entries(expected))assert.equal(h[k],x)
 const publicKey=createPublicKey({key:Buffer.from('302a300506032b6570032100'+key,'hex'),type:'spki',format:'der'})
 assert(verify(null,Buffer.concat([prefix,bytes(h)]),publicKey,Buffer.from(signature,'hex')))
 mkdirSync(replays,{recursive:true})
 const fd=openSync(join(replays,digest(key+h.nonce)),'wx')
 try{fsyncSync(fd)}finally{closeSync(fd)}
 return h
}
function negatives(m,pin,expected,ledger){
 const now=Date.now()
 for(const alt of [{to:'unknown'},{nonce:'0'.repeat(64)},{grant_hash:'1'.repeat(64)},{expires_utc_ms:now-1},{payload_hash:'0'.repeat(64)}]){
  assert.throws(()=>accept({...m,header:{...m.header,...alt}},pin,expected,ledger))
 }
 assert.throws(()=>accept({...m,signature:'0'.repeat(128)},pin,expected,ledger))
 assert.throws(()=>accept(m,'0'.repeat(64),expected,ledger))
 const h=accept(m,pin,expected,ledger)
 assert.throws(()=>accept(m,pin,expected,ledger),{code:'EEXIST'})
 console.log('PASS signature, audience, nonce, expiry, grant, payload, pin and replay gates')
 return h
}
const [mode,challenge,reply,pin,ledger]=process.argv.slice(2)
const claim=digest('SwarmOS cross-device evidence check v1')
if(mode==='init')send(challenge,origin,peer,randomBytes(32).toString('hex'),'challenge',claim)
else if(mode==='answer'){
 const h=negatives(read(challenge),pin,{from:origin,to:peer,kind:'challenge',payload_hash:claim},ledger)
 send(reply,peer,origin,h.nonce,'evidence',digest(bytes(h)))
}else if(mode==='check'){
 const h=read(challenge).header
 assert(h.expires_utc_ms>Date.now())
 negatives(read(reply),pin,{from:peer,to:origin,kind:'evidence',payload_hash:digest(bytes(h)),nonce:h.nonce},ledger)
}else throw Error('Expected init, answer or check')
