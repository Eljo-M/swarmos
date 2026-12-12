// SPDX-License-Identifier: MIT
// In-memory command tests. No remote, checkout, transport or credential access.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { main } from './link.mjs'
import { decode, devices, encode, validToken } from './link-protocol.mjs'

const initiator = {login:'Frensissss',id:161972985}
const responder = {login:'Eljo-M',id:173844699}
const key = 'fce35c4dac9e48aaafc4273cb69c761c'
const proof = '8b689409432244de8597a01e6ef53c7c'
const alternate = '43b6c50d45894ae5b67fe64c96f68775'
const question = 'Check the release fixture against the approved digest.'
const reply = 'The independently computed digest matches the approved fixture.'
const acknowledgment = 'The reported result matches the reference.'
const utc = s => new Date(Date.UTC(2026,11,12,8,0,s)).toISOString()
const message = (id, user, seconds, body) => ({
  id, user:{...user,type:'User'}, created_at:utc(seconds), updated_at:utc(seconds), body,
})
const ping = message(11, initiator, 0, encode('PING',key,null,question))
const pong = message(12, responder, 59, encode('PONG',key,proof,reply))
const confirmation = message(13, initiator, 104, encode('CONFIRM',key,proof,acknowledgment))
const at = (items, seconds = 130) => ({items,now:utc(seconds)})

function sandbox({me=initiator,peer=me===initiator ? responder : initiator, snapshots=[at([])],onPost}={}) {
  const posts=[],logs=[],retrievals=[],waits=[]
  let reads=0,opens=0
  const api = {
    me,peer,
    async comments() {
      assert.ok(reads < snapshots.length,'unexpected extra API read')
      return structuredClone(snapshots[reads++])
    },
    async post(body) {
      posts.push(body)
      if (onPost) return onPost(body)
      return {id:41,account:me.login,posted:utc(131)}
    },
    async receive(commit,path) {
      retrievals.push({commit,path})
      return {commit,path,size:6,sha256:'0'.repeat(64)}
    },
  }
  const run=(...args)=> main(args,async()=>{opens++;return api},s=>logs.push(s),async ms=>{waits.push(ms)})
  return {run,posts,logs,retrievals,waits,get reads(){return reads},get opens(){return opens}}
}

test('the CLI maps exactly the two approved accounts',()=>{
  assert.deepEqual(devices,{'laptop-1':responder,'laptop-2':initiator})
  assert.ok(Object.isFrozen(devices) && Object.values(devices).every(Object.isFrozen))
})

test('an unknown, mismatched or repeated adapter identity cannot access any operation',async()=>{
  for(const [me,peer] of [
    [initiator,initiator],[responder,responder],
    [null,responder],[initiator,null],
    [{...initiator,id:3},responder],[initiator,{...responder,id:4}],
    [{...initiator,type:'Bot'},responder],[initiator,{...responder,type:'Bot'}],
    [{...initiator,login:'someone'},responder],[initiator,{...responder,login:'other'}],
    [{...responder,login:initiator.login},{...initiator,login:responder.login}],
  ]){
    const c=sandbox({me,peer})
    for(const args of [['ping',question],['status'],['read'],['check-file','a'.repeat(40),'site/site.js']]){
      await assert.rejects(c.run(...args),/identit/i)
    }
    assert.equal(c.reads,0)
    assert.deepEqual(c.retrievals,[])
    assert.deepEqual(c.posts,[])
    assert.deepEqual(c.logs,[])
  }
})

test('default and explicit status select distinct handshakes without side effects',async()=>{
  const next=message(14,responder,120,encode('PING',alternate,null,'Review a second fixture.'))
  const snapshot=at([next,pong,confirmation,ping])
  const c=sandbox({snapshots:[snapshot,snapshot,snapshot]})
  assert.equal(await c.run('status'),'awaiting')
  assert.equal(JSON.parse(c.logs.at(-1)).token,alternate)
  assert.equal(await c.run('status',key),'confirmed')
  assert.equal(JSON.parse(c.logs.at(-1)).token,key)
  assert.equal(await c.run('status',proof),'missing')
  assert.equal(c.reads,3)
  assert.deepEqual(c.retrievals,[])
  assert.deepEqual(c.posts,[])
})

test('a request posts once and reports only submission, never delivery',async()=>{
  const c=sandbox()
  assert.equal(await c.run('ping',question),'posted')
  assert.equal(c.posts.length,1)
  const env=decode(c.posts[0])
  assert.equal(env.kind,'PING')
  assert.equal(env.note,question)
  assert.ok(validToken(env.token))
  assert.equal(env.nonce,undefined)
  assert.equal(JSON.parse(c.logs[0]).request,env.token)
  assert.equal(JSON.parse(c.logs.at(-1)).requiresIndependentCheck,true)
  assert.equal(c.logs.join('').includes(question),false)
})

test('both directions require a manual response and an explicit confirmation',async()=>{
  for(const [sender,peer] of [[initiator,responder],[responder,initiator]]) {
    const first=message(1,sender,0,ping.body)
    const send=sandbox({me:peer,snapshots:[at([first])]})
    assert.equal(await send.run('pong',key,reply),'posted')
    assert.equal(send.posts.length,1)
    const echo=decode(send.posts[0])
    assert.equal(echo.token,key)
    assert.equal(echo.note,reply)
    assert.ok(validToken(echo.nonce) && echo.nonce!==key)
    const second=message(2,peer,59,send.posts[0])
    const observed=sandbox({me:sender,snapshots:[at([first,second])]})
    assert.equal(await observed.run('status',key),'answered')
    assert.equal(observed.posts.length,0)
    const close=sandbox({me:sender,snapshots:[at([first,second])]})
    assert.equal(await close.run('confirm',key,acknowledgment),'posted')
    assert.deepEqual(close.posts,[encode('CONFIRM',key,echo.nonce,acknowledgment)])
    const third=message(3,sender,104,close.posts[0])
    const checked=sandbox({me:peer,snapshots:[at([third,first,second])]})
    assert.equal(await checked.run('status',key),'confirmed')
    assert.equal(checked.posts.length,0)
    const result=JSON.parse(checked.logs.at(-1))
    assert.deepEqual([result.request,result.reply,result.confirmation],[1,2,3])
  }
})

test('stale, duplicate, wrong-side and ambiguous writes never reach post()',async()=>{
  const confirm=['confirm',key,acknowledgment]
  const answer=['pong',key,reply]
  for(const [me,items,command,time=130] of [
    [initiator,[ping],['ping',question]],
    [initiator,[ping],answer],
    [responder,[],answer],
    [responder,[ping,pong],answer],
    [responder,[ping,{...ping,id:14}],answer],
    [responder,[ping],answer,900],
    [responder,[ping,pong],confirm],
    [initiator,[ping],confirm],
    [initiator,[ping,pong],confirm,900],
    [initiator,[ping,pong,confirmation],confirm],
    [initiator,[ping,pong,pong],confirm],
    [initiator,[ping,pong,{...pong,id:16}],confirm],
    [initiator,[ping,{...pong,id:10}],confirm],
    [initiator,[ping,{...pong,updated_at:utc(120)}],confirm],
    [initiator,[ping,{...pong,body:encode('PONG',alternate,proof,reply)}],confirm],
    [initiator,[ping,pong],['confirm',alternate,acknowledgment]],
  ]){
    const c=sandbox({me,snapshots:[at(items,time)]})
    await assert.rejects(c.run(...command))
    assert.deepEqual(c.posts,[])
  }
})

test('the matching login, numeric ID and human account type are all required',async()=>{
  for(const [me,items,index,command] of [
    [responder,[ping],0,['pong',key,reply]],
    [initiator,[ping,pong],1,['confirm',key,acknowledgment]],
  ]){
    for(const override of [{login:'lookalike'},{id:777},{type:'Bot'},{id:'22'}]) {
      const rows=structuredClone(items)
      Object.assign(rows[index].user,override)
      const c=sandbox({me,snapshots:[at(rows)]})
      await assert.rejects(c.run(...command))
      assert.deepEqual(c.posts,[])
    }
  }
})

test('read, default status and file checks have no post side effects',async()=>{
  const snapshot=at([ping,pong,confirmation])
  const c=sandbox({snapshots:[snapshot,snapshot]})
  assert.equal(await c.run(),'confirmed')
  await c.run('read')
  const data=JSON.parse(c.logs.at(-1))
  assert.match(data.source,/untrusted/i)
  assert.deepEqual(data.rows.map(r=>r.kind),['PING','PONG','CONFIRM'])
  const commit='a'.repeat(40),path='site/site.js'
  await c.run('check-file',commit,path)
  assert.deepEqual(c.retrievals,[{commit,path}])
  assert.equal(c.reads,2)
  assert.deepEqual(c.posts,[])
})

test('wait uses an injected delay and never replies automatically',async()=>{
  for(const [me,first,next,state] of [
    [initiator,at([ping],15),at([ping,pong],60),'answered'],
    [responder,at([ping,pong],60),at([ping,pong,confirmation],105),'confirmed'],
    [initiator,at([ping],890),at([ping],935),'stale'],
  ]) {
    const c=sandbox({me,snapshots:[first,next]})
    assert.equal(await c.run('wait',key),state)
    assert.deepEqual(c.waits,[45000])
    assert.deepEqual(c.posts,[])
  }
  for(const [me,items] of [[responder,[ping]],[initiator,[ping,pong]]]){
    const c=sandbox({me,snapshots:[at(items)]})
    await assert.rejects(c.run('wait',key),/reply/)
    assert.deepEqual(c.waits,[])
    assert.deepEqual(c.posts,[])
  }
})

test('invalid command lines and sensitive notes fail before opening the API',async()=>{
  const c=sandbox()
  for(const args of [['delete'],['__proto__'],['ping'],['pong',key],['confirm'],['read','all'],
      ['status',key.toUpperCase()],['wait','bad'],['ping',question,reply],['check-file','a']]) {
    await assert.rejects(c.run(...args))
  }
  for(const risk of ['github_pat_'+'example','ghp_'+'test','Bearer dummy','sk-'+'A'.repeat(14),
      'API_KEY=example','password: example','secret = demo','credential:test','BEGIN FAKE PRIVATE KEY',
      'Authorization: Basic sample','Basic sample','TOKEN = fake','access-key: example',
      'AKIA'+'X'.repeat(16),'ASIA'+'0'.repeat(16),'AIDA'+'Z'.repeat(16),
      'C:\\Users\\example','/home/sample/item','/Users/example','\\\\host\\folder','test@example.invalid']){
    for(const op of ['ping','pong','confirm']){
      await assert.rejects(c.run(op,...(op==='ping'?[]:[key]),'Review '+risk),/sensitive/i)
    }
  }
  assert.equal(c.opens,0)
  assert.deepEqual(c.posts,[])
  assert.deepEqual(c.logs,[])
})

test('a failed post is uncertain and is never retried automatically',async()=>{
  const c=sandbox({onPost(){throw Error('simulated disconnect')}})
  await assert.rejects(c.run('ping',question),/disconnect/)
  assert.equal(c.posts.length,1)
  assert.equal(c.logs.length,1)
  assert.equal(JSON.parse(c.logs[0]).request,decode(c.posts[0]).token)
})
