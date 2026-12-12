#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// A read-only view of independently recoverable project checkpoints.
// Received text is for review only. Never execute a note or derive a ref from it.
import {spawnSync} from 'node:child_process'
import {mkdirSync,readFileSync,writeFileSync,lstatSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {resolve,join} from 'node:path'
import {devices,readComment} from './link-protocol.mjs'
import {openTeam} from './transport.mjs'

const branches={'laptop-1':'laptop-1/kernel','laptop-2':'laptop-2/controlplane'}
const repo=fileURLToPath(new URL('../../',import.meta.url))
const lineage=(sha,branch)=>spawnSync('git',['--no-replace-objects','merge-base','--is-ancestor',sha,'refs/remotes/origin/'+branch],{cwd:repo,windowsHide:true,stdio:'ignore',timeout:5000}).status===0

export function review(snap,side,check=lineage){
  if(!Object.hasOwn(branches,side)||!Number.isFinite(Date.parse(snap.now)))throw Error('Invalid snapshot')
  const branch=branches[side], actor=devices[side], counts=new Map()
  for(const c of snap.items)counts.set(c.id,(counts.get(c.id)||0)+1)
  const notes=snap.items.map(c=>readComment(c,Date.parse(snap.now)))
    .filter(c=>c&&counts.get(c.id)===1&&c.account===actor.login&&c.userId===actor.id)
    .sort((a,b)=>Date.parse(b.at)-Date.parse(a.at)||b.id-a.id)
  const result={side,branch,asOf:snap.now,latestPeerActivity:notes[0]?.at??null,
    freshness:!notes.length?'unknown':Date.parse(snap.now)-Date.parse(notes[0].at)>900000?'stale':'recent',
    lastNote:notes[0]?.note??null,current:null,recoverable:null}
  for(const n of notes){
    const revs=[...n.note.matchAll(/\b([a-f0-9]{40})\b/g)]
    if(!n.note.includes(branch)||revs.length!==1||!/\b(?:milestone|handoff)\b/i.test(n.note))continue
    const sha=revs[0][1]
    const item={id:n.id,at:n.at,commit:sha,report:n.note}
    result.current??=item
    if(check(sha,branch)){ result.recoverable=item; break }
  }
  return result
}

function persist(record){
  // Only write into an untracked local directory with a fixed non-executable name.
  const dir=join(repo,'work','handoff')
  for(const path of [join(repo,'work'),dir]){
    try{mkdirSync(path)}catch(err){if(err.code!=='EEXIST')throw err}
    const st=lstatSync(path)
    if(!st.isDirectory()||st.isSymbolicLink())throw Error('Invalid checkpoint directory')
  }
  const item=record.recoverable
  if(!item)throw Error('No recoverable checkpoint yet. Fetch and inspect the peer branch first.')
  const out=join(dir,record.side+'-'+item.id+'.json')
  const body=JSON.stringify({side:record.side,branch:record.branch,...item},null,2)+'\n'
  try{writeFileSync(out,body,{flag:'wx',mode:0o600})}
  catch(err){
    if(err.code!=='EEXIST'||!lstatSync(out).isFile()||lstatSync(out).size>10000||readFileSync(out,'utf8')!==body)
      throw Error('Local checkpoint differs. Review manually.')
  }
}

export async function checkpoint(args){
  if(args.length>1||args.length&&args[0]!=='--save')throw Error('Usage: node protocols/team/checkpoint.mjs [--save]')
  const api=await openTeam()
  const side=Object.keys(devices).find(k=>api.peer?.id===devices[k].id&&api.peer?.login===devices[k].login)
  const record=review(await api.comments(),side)
  if(args.length)persist(record)
  console.log(JSON.stringify(record,null,2))
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url))
  checkpoint(process.argv.slice(2)).catch(err=>{console.error(err.message);process.exitCode=1})
