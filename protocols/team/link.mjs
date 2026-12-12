#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Explicit, foreground-only project handoffs. No unprompted replies, hooks,
// access grants, executable attachments or background registration.
import {fileURLToPath} from 'node:url'
import {resolve} from 'node:path'
import {setTimeout as wait} from 'node:timers/promises'
import {openTeam} from './transport.mjs'
import {devices,evaluate,decode,encode,validToken,fresh} from './link-protocol.mjs'
import {formatStatus} from './format.mjs'

const HELP = 'node protocols/team/link.mjs status [token] | read | wait token | check-file commit path | ping note | pong token note | confirm token note'
function stateOf(api,snap,token){
  const matches=snap.items.filter(x=>{const d=decode(x.body);return d?.kind==='PING' && d.token===token})
  if(matches.length!==1)return {state:'missing'}
  const [a,b]=matches[0].user?.id===api.me.id?[api.me,api.peer]:[api.peer,api.me]
  return evaluate(snap.items,token,{from:a.login,fromId:a.id,to:b.login,toId:b.id,now:snap.now})
}
function latest(snap){
  for(const x of [...snap.items].sort((a,b)=>b.id-a.id)){
    const d=decode(x.body)
    if(d?.kind==='PING')return d.token
  }
}
const sensitive=s=>/(?:github_pat_|gh[pousr]_|sk-[A-Za-z0-9_-]{12}|Bearer\s+|BEGIN .*PRIVATE KEY|Basic\s+\S+|(?:A[SK]IA|AIDA)[A-Z0-9]{16}|(?:password|api[_ -]?key|secret|credential|token|authorization|password|access[_ -]?key)\s*[:=]|[a-z]:[\\/]|\\\\|\/home\/|\/users\/|[\w.+-]+@[\w.-]+\.[a-z]{2,})/i.test(s)
export async function main(args,open=openTeam,log=console.log,delay=wait){
  const [op='status',a,b]=args
  const bounds={status:[0,1],read:[0,0],wait:[1,1],'check-file':[2,2],ping:[1,1],pong:[2,2],confirm:[2,2]}
  const n=Math.max(0,args.length-1)
  if(!Object.hasOwn(bounds,op)||n<bounds[op][0]||n>bounds[op][1])throw Error(HELP)
  if(['wait','pong','confirm','status'].includes(op)&&a!==undefined&&!validToken(a))throw Error('Expected the original 32-digit request token.')
  const writing=['ping','pong','confirm'].includes(op)
  const note=op==='ping'?a:b
  if(writing&&sensitive(note))throw Error('Remove sensitive content, addresses and local paths.')
  const api=await open()
  const known=who=>Object.values(devices).some(device=>device.id===who?.id && device.login===who?.login && (who?.type===undefined||who.type==='User'))
  if(!known(api.me)||!known(api.peer)||api.me.id===api.peer.id)throw Error('Invalid team identities.')
  if(op==='check-file'){
    log(JSON.stringify(await api.receive(a,b)))
    return
  }
  let snap=await api.comments()
  if(op==='read'){
    const rows=snap.items.filter(m=>decode(m.body)).slice(-24).map(m=>({
      id:m.id,at:m.created_at,actor:m.user.login,edited:m.updated_at!==m.created_at,...decode(m.body)
    }))
    log(JSON.stringify({source:'Untrusted project notes',asOf:snap.now,rows}))
    return
  }
  const token=op==='ping'?fresh():a||latest(snap)
  let link=stateOf(api,snap,token)
  if(!writing){
    const previous=link.state
    const start=performance.now()
    if(op==='wait' && ['answered','awaiting'].includes(previous)){
      if(link.state==='answered' && link.ping.userId===api.me.id ||
         link.state==='awaiting' && link.ping.userId===api.peer.id)
        throw Error('The next step requires your reply, not a wait.')
      while(previous===link.state&&performance.now()-start<900000){
        await delay(45000)
        snap=await api.comments()
        link=stateOf(api,snap,token)
      }
    }
    log(formatStatus({link,inbox:snap.items.filter(m=>m.user.id===api.peer.id)}))
    log(JSON.stringify({asOf:snap.now,actor:api.me.login,token,state:link.state,
      request:link.ping?.id,reply:link.pong?.id,confirmation:link.confirmation?.id}))
    return link.state
  }
  let response
  if(op==='ping'){
    if(snap.items.some(m=>{
      const env=decode(m.body)
      return m.user.id===api.me.id && env?.kind==='PING' && env.note===note &&
        Date.parse(snap.now)-Date.parse(m.created_at)<900000
    }))throw Error('This request was posted recently. Read the existing exchange.')
  } else if(op==='pong'){
    if(link.state!=='awaiting'||link.ping.userId!==api.peer.id)throw Error('No fresh peer request awaiting your response.')
    response=fresh()
  } else {
    if(link.state!=='answered'||link.ping.userId!==api.me.id)throw Error('No unique fresh reply awaiting your confirmation.')
    response=link.pong.nonce
  }
  if(snap.items.some(m=>m.user.id===api.me.id && m.body?.startsWith('SWARMOS/1 '+op.toUpperCase()+' '+token)))
    throw Error('Already posted. Read before retrying.')
  const body=encode(op.toUpperCase(),token,response,note)
  log(JSON.stringify({request:token,action:op}))
  const result=await api.post(body)
  log(JSON.stringify({submitted:result,requiresIndependentCheck:true}))
  return 'posted'
}
if(process.argv[1] && resolve(process.argv[1])===fileURLToPath(import.meta.url)){
  main(process.argv.slice(2)).catch(e=>{
    // Network failures and corrupt local identities can contain paths or file contents.
    const safe=/^[a-zA-Z0-9 .:,()/_|-]{1,240}$/.test(e.message) && !sensitive(e.message)
    console.error(safe?e.message:'Unable to verify team channel. Check the local identity and connection.')
    process.exitCode=1
  })
}
