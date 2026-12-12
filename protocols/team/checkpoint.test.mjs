// SPDX-License-Identifier: MIT
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {review} from './checkpoint.mjs'
import {devices,encode} from './link-protocol.mjs'
const time='2026-01-01T00:00:00Z',later='2026-01-01T00:16:00Z'
const note=(id,sha,at=time,extra={})=>({id,user:devices['laptop-1'],created_at:at,updated_at:at,
  body:encode('PING','d'.repeat(32),null,'Milestone 12. laptop-1/kernel '+sha+' WIP. Next review.'),...extra})
const a='a'.repeat(40),b='b'.repeat(40)
const get=(items,now=time)=>review({items,now},'laptop-1',(s,branch)=>s===a&&branch==='laptop-1/kernel')
test('work in progress and last local ancestor are separate',()=>{
  const r=get([note(2,b),note(1,a)])
  assert.equal(r.current.commit,b);assert.equal(r.recoverable.commit,a);assert.equal(r.freshness,'recent')
  assert.equal(get([note(3,a)],later).freshness,'stale')
})
test('stale latest activity cannot be treated as an outage or a lease',()=>{
  const r=get([],later)
  assert.equal(r.freshness,'unknown');assert.equal(r.recoverable,null)
  assert.equal(get([note(1,b)]).recoverable,null)
})
test('invalid, edited, ambiguous or reflected notes cannot pin a checkpoint',()=>{
  const bad=[note(1,a,time,{updated_at:later}),note(2,a,later),note(3,a+' '+b),
     note(4,a,time,{user:devices['laptop-2']}),note(7,a),note(7,b),note(8,a.slice(0,7))]
  assert.equal(get(bad).current,null)
  assert.throws(()=>review({now:time,items:[]},'constructor'))
})
