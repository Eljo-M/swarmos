// SPDX-License-Identifier: MIT
// Offline, synthetic GitHub issue comments only. No API credentials or repo access.
import assert from 'node:assert/strict'
import { evaluate, encode, decode, validToken } from './link-protocol.mjs'

const challenge = 'fce35c4dac9e48aaafc4273cb69c761c'
const nonce = '4c21691a45df416d8360c871d93f8204'
const other = '130af80d612845a98adb48bba07fd9a2'
const start = Date.parse('2026-12-12T09:00:00Z')
const at = seconds => new Date(start + seconds * 1000).toISOString().replace('.000Z', 'Z')
const policy = {now: at(90), from: 'Frensissss', to: 'Eljo-M', fromId: 161972985, toId: 22, ttl: 900}
const sender = {login: policy.from, id: policy.fromId}
const peer = {login: policy.to, id: policy.toId}
const note = 'Checked the latest workspace receipt.'
const msg = (id, user, time, header) => ({
  id, user, created_at: at(time), updated_at: at(time), body: header + '\n' + note,
})
const ping = msg(120, sender, 0, 'SWARMOS/1 PING ' + challenge)
const pong = msg(240, peer, 30, 'SWARMOS/1 PONG ' + challenge + ' ' + nonce)
const confirm = msg(360, sender, 60, 'SWARMOS/1 CONFIRM ' + challenge + ' ' + nonce)
const noise = msg(156, peer, 3, 'Unrelated status update')
const chain = [ping,pong,confirm]
const states = ['missing','awaiting','answered','confirmed','stale']
const untrusted = ['missing','awaiting','stale']
const rename = (e, from, to) => ({...e, body:e.body.replace(from,to)})
const retime = (e,time) => ({...e,created_at:time,updated_at:time})
const change = (idx,value) => chain.map((e,i) => i === idx ? value : e)
let checks = 0, failures = 0
function test(name, comments, expected, options={}, ...customKey) {
  checks++
  try {
    const key = customKey.length ? customKey[0] : challenge
    const actual = evaluate(structuredClone(comments),key,{...policy,...options})?.state
    assert(states.includes(actual), 'invalid state ' + String(actual))
    const allowed = Array.isArray(expected) ? expected : [expected]
    assert(allowed.includes(actual), 'expected ' + allowed.join('/') + ', got ' + actual)
  } catch (error) {
    failures++
    console.error('FAIL ' + name + ' — ' + error.message)
  }
}

test('empty feed', [], 'missing')
test('response without request', [pong,confirm], 'missing')
test('request only', [ping], 'awaiting')
test('confirmation without reply', [ping,confirm], 'awaiting')
test('authentic response', [ping,pong], 'answered')
test('two-way confirmation', chain, 'confirmed')
test('unordered API pages', [confirm,pong,noise,ping], 'confirmed')
test('same-second advancing IDs', chain.map(e => retime(e,at(0))), 'confirmed')
test('UTC millisecond precision', chain.map(e => retime(e,e.created_at.replace('Z','.000Z'))), 'confirmed')
test('clock millisecond precision', chain, 'confirmed', {now:at(60).replace('Z','.000Z')})
test('expiry still pending', chain, 'confirmed', {now:at(899)})
test('expires at exact TTL', chain, 'stale', {now:at(900)})
test('custom TTL respected', chain, 'stale', {now:at(90),ttl:90})
test('expired even if fully confirmed', chain, 'stale', {now:at(901)})
test('expired request alone', [ping], 'stale', {now:at(901)})
test('late reply cannot refresh request', [ping,retime(pong,at(955))], 'stale', {now:at(960)})
test('late confirmation cannot refresh request', [ping,pong,retime(confirm,at(903))], 'stale', {now:at(905)})
test('fresh unrelated request is independent', [...chain, rename({...ping,id:435},challenge,other)], 'confirmed')
test('duplicate unrelated noise has no authority', [noise,noise,...chain], 'confirmed')
test('missing and invalid comments have no authority', [null,{},false,...chain], 'confirmed')
test('all records in future', chain, 'missing', {now:at(-1)})
test('can observe only first record so far', chain, 'awaiting', {now:at(5)})
test('can observe only two records so far', chain, 'answered', {now:at(45)})
test('invalid February day cannot roll into March',
  chain.map(e=>retime(e,e.created_at.replace('2026-12-12','2026-02-30'))),
  'missing', {now:'2026-03-02T09:01:30Z'})
test('unrelated edited chatter', [{...noise,updated_at:at(55)},...chain], 'confirmed')
test('nonmatching nonce cannot close exchange', [ping,pong,rename(confirm,nonce,other)], 'answered')
test('response from a different challenge', [ping,rename(pong,challenge,other),confirm], 'awaiting')
test('confirmation from a different challenge', [ping,pong,rename(confirm,challenge,other)], 'answered')
test('nonce cannot echo challenge', [ping,rename(pong,nonce,challenge),rename(confirm,nonce,challenge)], untrusted)
test('malformed nonce', [ping,rename(pong,nonce,nonce.slice(1)),confirm], 'awaiting')
test('uppercase nonce', [ping,rename(pong,nonce,nonce.toUpperCase()),rename(confirm,nonce,nonce.toUpperCase())], untrusted)
test('request must precede reply by ID', change(1,{...pong,id:110}), 'awaiting')
test('request must precede reply by time', change(1,retime(pong,at(-3))), 'awaiting')
test('pre-published confirmation reveals reply nonce', change(2,{...confirm,id:200}), 'awaiting')
test('reply must precede confirmation by time', change(2,retime(confirm,at(15))), 'answered')
test('repeated challenge with new ID before response', [ping,{...ping,id:130},pong,confirm], untrusted)
test('repeated challenge after completion', [...chain,retime({...ping,id:440},at(75))], untrusted)
test('previously expired challenge reused', [retime({...ping,id:20},at(-2000)),...chain], untrusted)
test('spoofed duplicate request cannot displace real one', [ping,{...ping,user:peer,id:149},pong,confirm], 'confirmed')
test('duplicate peer reply with a fresh ID', [...chain,{...pong,id:305}], 'awaiting')
test('conflicting peer replies', [...chain,rename({...pong,id:305},nonce,other)], 'awaiting')
test('duplicate sender confirmation with fresh ID', [...chain,{...confirm,id:420}], 'answered')
test('nonce used as previous challenge', [rename({...ping,id:15},challenge,nonce),...chain], 'awaiting')
test('nonce reused from another exchange', [rename({...pong,id:130},challenge,other),...chain], 'awaiting')
// A new PING must be fresh even when its bytes were previously used as a
// response to a different request. Include an otherwise valid prior exchange.
const earlierPing = retime(rename({...ping,id:15},challenge,other),at(-2))
const earlierPong = retime(rename(rename({...pong,id:16},challenge,other),nonce,challenge),at(-1))
test('challenge reuses earlier valid PONG nonce', [earlierPing,earlierPong,...chain], 'missing')
test('unrelated previous handshake', [rename({...ping,id:15},challenge,other),...chain], 'confirmed')
test('reply followed by wrong matching account', [ping,pong,{...confirm,user:peer}], 'answered')
test('reverse direction authentic', chain.map((c,i)=>({...c,user:i===1?sender:peer})), 'confirmed',
     {from:policy.to,fromId:policy.toId,to:policy.from,toId:policy.fromId})
test('unmodified exchange cannot be reflected', chain, 'missing',
     {from:policy.to,fromId:policy.toId,to:policy.from,toId:policy.fromId})
for (const config of [
  {ttl:0},{ttl:-1},{ttl:1.5},{ttl:86401},{ttl:'900'},{ttl:null},{ttl:Infinity},
  {from:''},{to:''},{fromId:0},{toId:'22'},{toId:policy.fromId},{from:policy.to},
]) test('invalid policy '+JSON.stringify(config),chain,'missing',config)
for (const options of [null,undefined,{},false]) {
  assert.equal(evaluate(chain,challenge,options)?.state,'missing')
  checks++
}

for (const bad of [null,undefined,{},'text',true,42,[null,{},'',false]]) {
  test('malformed feed ' + JSON.stringify(bad),bad,'missing')
}
for (const key of [null,undefined,{},'',challenge.slice(1),challenge+'0',challenge.toUpperCase(),challenge+'\n','z'.repeat(32)]) {
  test('invalid external challenge ' + JSON.stringify(key),chain.map(e=>rename(e,challenge,String(key))),'missing',{},key)
}
for (const now of ['2026-12-12','2026-12-12T09:01:30','2026-12-12T09:01:30+00:00','garbage',null]) {
  test('malformed clock ' + String(now),chain,untrusted,{now})
}

for (const [idx,original] of chain.entries()) {
  const role = ['PING','PONG','CONFIRM'][idx]
  const expectedNonce = idx ? nonce : undefined
  assert.equal(encode(role,challenge,expectedNonce,note),original.body)
  assert.deepEqual(decode(original.body),{kind:role,token:challenge,nonce:expectedNonce,note})
  checks+=2
  const expected = ['missing','awaiting','answered'][idx]
  const wrong = idx === 1 ? sender : peer
  const header = original.body.split('\n')[0]
  function bad(reason,override) {
    test(role + ' ' + reason, change(idx,{...original,...override}),expected)
  }
  for (const id of [null,0,-3,original.id+0.5,String(original.id),Number.MAX_SAFE_INTEGER+1]) {
    bad('invalid ID ' + JSON.stringify(id),{id})
  }
  const dupStates=idx===2?[...untrusted,'answered']:untrusted
  test(role+' repeated ID', [...chain,original],dupStates)
  test(role+' conflicting ID after record', [...chain,{...noise,id:original.id}],dupStates)
  test(role+' conflicting ID before record', [{...noise,id:original.id},...chain],dupStates)
  bad('missing author',{user:null})
  bad('wrong author',{user:wrong})
  bad('login alone',{user:{login:original.user.login}})
  bad('numeric ID alone',{user:{id:original.user.id}})
  bad('similar account ID',{user:{...original.user,id:original.user.id+1}})
  bad('string ID',{user:{...original.user,id:String(original.user.id)}})
  bad('name lookalike',{user:{...original.user,login:original.user.login+'\u200b'}})
  bad('bot',{user:{...original.user,type:'Bot'}})
  bad('edited',{updated_at:at(88)})
  bad('future',retime(original,at(91)))
  for (const time of [null,undefined,0,'2026-12-12','2026-12-12T09:00:00','2026-12-12T09:00:00+00:00','bad']) {
    bad('invalid timestamp '+String(time),retime(original,time))
  }
  bad('no update time',{updated_at:undefined})
  bad('invalid update time',{updated_at:'bad'})
  bad('absent body',{body:undefined})
  bad('non-string body',{body:[original.body]})
  for (const [label,body] of Object.entries({
    missing:header,
    empty:header+'\n',
    short:header+'\n1234567',
    shortUnicode:header+'\n'+'🐈'.repeat(7),
    long:header+'\n'+'a'.repeat(1537),
    extraLine:original.body+'\nthird line',
    trailingLF:original.body+'\n',
    carriageReturn:header+'\r\n'+note,
    tab:header+'\nHello\tthere',
    nul:original.body+'\0',
    del:original.body+'\x7f',
    c1:original.body+'\u0085',
    separator:original.body+'\u2028more',
    paragraph:original.body+'\u2029more',
    format:original.body+'\u202emore',
    invisible:original.body+'\u200bmore',
    surrogate:original.body+'\ud800more',
    trailingBlank:original.body+' ',
    leadingBlank:header+'\n '+note,
    quote:'> '+original.body,
    prefix:'Forwarded\n'+original.body,
    leadingSpace:' '+original.body,
    trailingSpaceHeader:header+' \n'+note,
    doubleSpace:original.body.replace(' ','  '),
    wrongVersion:original.body.replace('/1','/2'),
    lowercaseVerb:original.body.replace(role,role.toLowerCase()),
    unknownField:header+' extra\n'+note,
  })) bad('body '+label,{body})
  for (const [length,body] of [[8,'12345678'],[1536,'x'.repeat(1536)],[12,'Vérifié ✅ OK'],['1536 Unicode','🐈'.repeat(1536)]]) {
    test(role+' valid note size '+length,change(idx,{...original,body:header+'\n'+body}),'confirmed')
  }
}
for (const bad of [null,'',1,[],{},challenge+'\n',challenge.toUpperCase(),nonce.slice(1)]) {
  assert.equal(validToken(bad),false)
  assert.throws(()=>encode('PING',bad,null,note))
  assert.equal(decode(bad),null)
  checks+=3
}
for (const bad of [['PING',nonce,note],['PONG',challenge,note],['CONFIRM',null,note],['pong',nonce,note],
                   ['PING',null,'too few'],['PING',null,'text\ninjected']]) {
  const [kind,token,text]=bad
  assert.throws(()=>encode(kind,challenge,token,text))
  checks++
}
console.log((checks-failures) + '/' + checks + ' offline protocol checks passed')
if (failures) process.exitCode = 1
