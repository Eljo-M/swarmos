// SPDX-License-Identifier: MIT
// The GitHub service authenticates repository accounts. These messages do not
// attest to a particular physical device, a read receipt or any executed work.
import { randomBytes } from 'node:crypto'

export const VERSION = 'SWARMOS/1'
export const devices = Object.freeze({
  'laptop-1':Object.freeze({login:'Eljo-M',id:173844699}),
  'laptop-2':Object.freeze({login:'Frensissss',id:161972985})
})
export const fresh = () => randomBytes(16).toString('hex')
export const validToken = token => typeof token==='string' && /^[0-9a-f]{32}$/.test(token)
const noteOk = s => typeof s==='string' && s.trim()===s && [...s].length>=8 && [...s].length<=1536 &&
  !/[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(s)
const validID = id => Number.isSafeInteger(id) && id>0
const utc = s => {
  if(typeof s!=='string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d\d\d)?Z$/.test(s)) return NaN
  const n=Date.parse(s)
  return Number.isFinite(n) && new Date(n).toISOString()===s.replace(/(?<=:\d\d)Z$/,'.000Z') ? n : NaN
}

export function encode(kind,token,nonce,note) {
  if(!['PING','PONG','CONFIRM'].includes(kind) || !validToken(token) ||
    (kind==='PING'?nonce!=null:!validToken(nonce)||nonce===token) || !noteOk(note)) throw Error('Invalid link envelope.')
  return [VERSION,kind,token,...kind==='PING'?[]:[nonce]].join(' ')+'\n'+note
}
export function decode(body) {
  if(typeof body!=='string'||body.length>3500)return null
  const [header,note,...extra]=body.split('\n')
  if(extra.length || !noteOk(note))return null
  const [v,kind,token,nonce]=header.split(' ')
  if(v!==VERSION)return null
  try { if(encode(kind,token,nonce,note)!==body)return null }
  catch {return null}
  return {kind,token,nonce,note}
}

export function readComment(c,now) {
  if(!c || !validID(c.id) || !validID(c.user?.id) ||
    typeof c.user.login!=='string' || c.user.type!==undefined && c.user.type!=='User' ||
    c.created_at!==c.updated_at || !Number.isFinite(utc(c.created_at)) || utc(c.created_at)>now)return null
  const e=decode(c.body)
  if(!e)return null
  return {...e,id:c.id,at:c.created_at,account:c.user.login,userId:c.user.id}
}

// A positive result requires a new message from the expected peer, specific
// to this request. Merely seeing our own post in the inbox proves nothing.
export function evaluate(comments,token,opts={}) {
  const {from,to,fromId,toId,ttl=900}=opts||{}
  const now=utc(opts?.now)
  const bad={state:'missing'}
  if(!Array.isArray(comments)||!validToken(token)||!Number.isFinite(now)||
    !validID(fromId)||!validID(toId)||fromId===toId||!from||!to||from===to||
    !Number.isSafeInteger(ttl)||ttl<=0||ttl>86400)return bad
  const seen=new Set(),dup=new Set()
  for(const c of comments){if(seen.has(c?.id))dup.add(c?.id);seen.add(c?.id)}
  const all=comments.map(c=>readComment(c,now)).filter(Boolean).sort((a,b)=>a.id-b.id)
  const sentBy=(x,login,id)=>x.account===login && x.userId===id
  const rows=all.filter(x=>x.token===token)
  const pings=rows.filter(x=>x.kind==='PING'&&sentBy(x,from,fromId))
  if(pings.length!==1||rows.some(x=>dup.has(x.id)))return bad
  const ping=pings[0]
  if(all.some(x=>x.id<ping.id && x.nonce===token))return bad
  const age=Math.max(0,Math.floor((now-utc(ping.at))/1000))
  const result={state:'awaiting',token,ageSeconds:age,ping}
  if((now-utc(ping.at))>=ttl*1000)return {...result,state:'stale'}
  const after=(a,b)=>a.id>b.id && utc(a.at)>=utc(b.at)
  const candidates=rows.filter(x=>x.kind==='PONG' && sentBy(x,to,toId) && after(x,ping))
  if(candidates.length!==1)return result
  const pong=candidates[0]
  if(all.some(x=>x.id<pong.id && (x.token===pong.nonce||x.nonce===pong.nonce)))return result
  const answered={...result,state:'answered',pong}
  const final=rows.filter(x=>x.kind==='CONFIRM' && sentBy(x,from,fromId) &&
    after(x,pong) && x.nonce===pong.nonce)
  return final.length===1?{...answered,state:'confirmed',confirmation:final[0]}:answered
}
