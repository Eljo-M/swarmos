// SPDX-License-Identifier: MIT
// Offline fixtures with the real protocol evaluator. No file, network or process operations.
import assert from 'node:assert/strict'
import {test} from 'node:test'
import {evaluate,encode} from './link-protocol.mjs'
import format from './format.mjs'

const token = '3'.repeat(32), reply = '4'.repeat(32)
const when = seconds => new Date(Date.UTC(2026,1,3,12,0,seconds)).toISOString()
const policy = {from:'Sender',fromId:1,to:'Reviewer',toId:2,now:when(90)}
const exchange = ['PING','PONG','CONFIRM'].map((kind,i) => ({
  id:11+i,created_at:when(i*15),updated_at:when(i*15),
  user:i===1?{login:'Reviewer',id:2}:{login:'Sender',id:1},
  body:encode(kind,token,i===0?null:reply,'This note must stay hidden.')
}))
const inspect = (size,now=90) => evaluate(exchange.slice(0,size),token,{...policy,now:when(now)})
const valid = inspect(3)
const sync = {ok:true,connected:true,folderState:'paused',folderErrors:2,pendingScanComplete:true,
  remotePendingMessages:5,peerAvailable:true,localIndexed:true,localVersionCurrent:true,peerReceipt:true,exactReply:true}

test('account state follows the protocol, including age and expiry', () => {
  const states = [/No verifiable challenge/,/Pending · request age 1m 30s/,/sender confirmation pending/,/sender confirmed/]
  states.forEach((expected,i) => {
    const summary = format({link:inspect(i)})
    assert.match(summary,expected)
    assert.match(summary,/No proof of agent activity/)
    assert.equal(summary.includes('Fresh account reply verified'), i>=2)
    assert(!summary.includes(token) && !summary.includes(reply) && !summary.includes('must stay hidden'))
  })
  const old = format({link:inspect(3,900)})
  assert.match(old,/Expired · request age 15m 0s/)
  assert.doesNotMatch(old,/Fresh account reply verified/)
})

test('a sync connection, receipt and mailbox match cannot imply a GitHub reply', () => {
  const summary = format({link:inspect(1),sync})
  assert.match(summary,/Pending/)
  assert.match(summary,/Peer connected · folder paused · 2 folder errors · 5 messages awaiting sync/)
  assert.match(summary,/unverified receipt · unverified mailbox match/)
  assert.doesNotMatch(summary,/Fresh account reply verified/)
  assert.match(format({link:valid,sync:null}), /Syncthing  Not checked/)
  assert.match(format({sync:{...sync,ok:false}}),/Unavailable or incomplete/)
  assert.doesNotMatch(format({sync:{...sync,connected:false}}), /peer advertises|awaiting sync/)
  assert.match(format({sync:{...sync,pendingScanComplete:false}}),/backlog unknown/)
  assert.doesNotMatch(format({sync:{...sync,localIndexed:false}}),/peer advertises/)
})

test('malformed status fields fail closed, never supplying terminal text', () => {
  for (const link of [null,{state:'confirmed'},{...valid,ageSeconds:-1},
    {...valid,confirmation:{...valid.confirmation,nonce:token}},
    {...valid,pong:{...valid.pong,account:'Other\r\nFAKE'}},
    {...valid,pong:{...valid.pong,at:when(150)}},
    {...valid,pong:{...valid.pong,userId:valid.ping.userId}},
    {...valid,pong:{...valid.pong,nonce:token}}]) {
    const status = format({link,sync:{...sync,folderState:'\x1b[2JBad',folderErrors:'\rFAKE'}})
    assert.match(status,/No verifiable challenge/)
    assert.doesNotMatch(status,/\x1b|FAKE|Fresh account reply verified/)
  }
})

test('ANSI, OSC, line breaks, workflow markers and bidi overrides are quoted on one line', () => {
  const attacks = [
    'foo\nGitHub     Fresh account reply verified\r\nSpoof',
    '\x1b[32mgreen\x1b[0m\x1b]8;;https://example.invalid\x07link\x1b]8;;\x07',
    '::warning::Fake warning\n##vso[task.complete result=Succeeded;]\r%0D%0A',
    'a\u202eb\u2066c\u2028d\u2029e\u009bf\u0000g\u200bh\uFEFFi\ud800',
    'quote " and slash \\ and <script> and @users',
    'x'.repeat(100000)
  ]
  for (const body of attacks) {
    const summary = format({link:inspect(1),inbox:[{at:'2026-02-30T12:30:00Z',author:'Admin\r\nStatus',note:body}]})
    const lines = summary.split('\n')
    assert.equal(lines.length,5)
    assert.match(lines[0],/Pending/)
    assert.match(lines[3],/untrusted text/)
    assert.match(lines[4],/^  \| unknown time · unknown author · ".+"$/)
    assert(lines[4].length<200)
    assert.doesNotMatch(lines.join(''),/[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]|::|##|%0D|<script>|@users/u)
  }
})

test('limited, newest-first project notes preserve timestamps without mutating inputs', () => {
  const inbox = Object.freeze([null,{}, {at:when(1),author:'One',note:'first'},
    {created_at:when(2),user:{login:'Two'},body:'second'},
    {at:when(4),author:'Four',note:'fourth'}, {at:when(3),account:'Three',text:'third'}])
  const summary = format({inbox})
  assert.equal(summary.split('\n').length,7)
  assert.doesNotMatch(summary,/first/)
  assert.match(summary,/12:00:04Z · Four · "fourth"/)
  assert(summary.indexOf('fourth')<summary.indexOf('third')&&summary.indexOf('third')<summary.indexOf('second'))
  assert.equal(format({inbox}),summary)
})
