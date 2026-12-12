// SPDX-License-Identifier: MIT
// Narrow development-only client. Credentials stay in process memory. It has
// one private repository, two fixed actors and one write endpoint.
import {spawnSync} from 'node:child_process'
import {readFileSync, lstatSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {request} from 'node:https'
import {devices,decode} from './link-protocol.mjs'
import {validatePath,regularFile,decodeFile} from './transfer.mjs'
const root = fileURLToPath(new URL('../../',import.meta.url))
const repo = 'Eljo-M/swarmos', base = '/repos/'+repo
const endpoint = base+'/issues/2/comments'
const iso = date => new Date(date).toISOString()
const sameUser = (user, expected) => !!user && user.type==='User' &&
  user.login===expected.login && user.id===expected.id
const sha = /^[0-9a-f]{40}$/

function git(args, input='') {
  const env={...process.env,GIT_TERMINAL_PROMPT:'0',GCM_INTERACTIVE:'Never',GCM_GUI_PROMPT:'0'}
  for(const k of Object.keys(env))if(/^(GCM_TRACE|GIT_TRACE|GIT_CURL_VERBOSE|GIT_ASKPASS|GIT_CONFIG_(COUNT|KEY|VALUE|PARAMETERS))/i.test(k))delete env[k]
  const reply=spawnSync('git',args,{encoding:'utf8',timeout:12000,windowsHide:true,cwd:root,
    stdio:'pipe',input,shell:false,env,maxBuffer:32768})
  if(reply.status!==0)throw Error('Cannot access the reviewed project or Git Credential Manager. Check the local sign-in.')
  return reply.stdout.trim()
}
function getCredential(login){
  if(!/^(?:https:\/\/(?:[a-zA-Z0-9-]+@)?github\.com\/|git@github\.com:)Eljo-M\/swarmos(?:\.git)?$/.test(git(['remote','get-url','origin'])))
    throw Error('This checkout is not the expected project.')
  const data=git(['credential-manager','get'],'protocol=https\nhost=github.com\nusername='+login+'\n\n')
  const secret=data.split(/\r?\n/).find(s=>s.startsWith('password='))?.slice(9)
  if(!secret||!/^[A-Za-z0-9_.-]{15,512}$/.test(secret))throw Error('No usable credential for this account.')
  return secret
}
function call(credential,path,{body,tag,limit=8388608}={}){
  return new Promise((resolve,reject)=>{
    const headers={'User-Agent':'swarmos-team-link','Accept':'application/vnd.github+json',
      Authorization:'Bearer '+credential}
    const data=body===undefined?null:Buffer.from(JSON.stringify({body}))
    if(data){
      if(path!==endpoint || !decode(body))return reject(Error('Only structured private team messages are permitted.'))
      headers['Content-Type']='application/json'
      headers['Content-Length']=data.length
    }
    if(tag)headers['If-None-Match']=tag
    const r=request({hostname:'api.github.com',port:443,method:data?'POST':'GET',
      path,headers,agent:false,rejectUnauthorized:true,signal:AbortSignal.timeout(18000)},res=>{
      const status=res.statusCode
      if(status!==200&&status!==201&&status!==304){
        res.resume()
        const limit=status===429||status===403
        const advice=limit?' Check permissions and retry after '+(res.headers['retry-after']||'at least 60')+' seconds or the rate limit reset.':''
        return reject(Error('GitHub refused the request ('+status+').'+advice))
      }
      let n=0
      const parts=[]
      res.on('data',b=>{
        n+=b.length
        if(n>limit)res.destroy(Error('Data limit'))
        else parts.push(b)
      })
      res.on('error',()=>reject(Error('Incomplete or oversized response.')))
      res.on('end',()=>{
        try{
          const date=Date.parse(res.headers.date)
          if(!Number.isFinite(date)||Math.abs(date-Date.now())>300000)throw Error()
          resolve({status,date,tag:res.headers.etag,more:/rel="next"/.test(res.headers.link||''),
            value:status===304?null:JSON.parse(Buffer.concat(parts).toString('utf8'))})
        }catch{reject(Error('Invalid response or local clock.'))}
      })
    })
    r.on('error',()=>reject(Error('GitHub unavailable. Keep the handoff pending and verify receipt before retrying.')))
    r.end(data)
  })
}

export async function openTeam(){
  const identity=new URL('../../.codex/local-identity.json',import.meta.url)
  if(!lstatSync(identity).isFile()||lstatSync(identity).size>4096)throw Error('Local device identity required.')
  const side=JSON.parse(readFileSync(identity,'utf8').replace(/^\uFEFF/,'')).laptop
  if(!['laptop-1','laptop-2'].includes(side))throw Error('Unknown project laptop.')
  const me=devices[side], peer=devices[side==='laptop-2'?'laptop-1':'laptop-2']
  const credential=getCredential(me.login)
  const get=(path,opts)=>call(credential,path,opts)
  if(!sameUser((await get('/user')).value,me))throw Error('The signed-in account does not match the local identity.')
  async function verifyRepo() {
    const project=(await get(base)).value
    if(project.full_name!==repo||project.private!==true||!sameUser(project.owner,devices['laptop-1']))
      throw Error('Private project and repository owner verification failed.')
  }
  await verifyRepo()
  const since=encodeURIComponent(iso(Date.now()-86400000))
  const cache=new Map()
  async function comments(){
    const items=[]
    let date=0
    for(let page=1;page<=10;page++){
      const path=endpoint+'?per_page=100&since='+since+'&page='+page
      const buf=cache.get(page)
      const res=await get(path,{tag:buf?.tag})
      date=Math.max(res.date,date)
      const current=res.status===304?buf:res
      if(!Array.isArray(current?.value))throw Error('Invalid comment page.')
      cache.set(page,current)
      for(const msg of current.value){
        if(!sameUser(msg?.user,me)&&!sameUser(msg?.user,peer))continue
        if(msg.issue_url!=='https://api.github.com'+base+'/issues/2')throw Error('Wrong team thread.')
        items.push({id:msg.id,user:{id:msg.user.id,login:msg.user.login,type:msg.user.type},
          created_at:msg.created_at,updated_at:msg.updated_at,body:msg.body})
      }
      if(!current.more)return {items,now:iso(date)}
    }
    throw Error('Incomplete history. Review the private issue directly.')
  }
  async function post(body){
    if(!decode(body))throw Error('Invalid message body.')
    await verifyRepo()
    const thread=(await get(base+'/issues/2')).value
    if(thread.state!=='open'||thread.locked||thread.pull_request||thread.number!==2||
      !sameUser(thread.user,devices['laptop-2'])||thread.html_url!=='https://github.com/Eljo-M/swarmos/issues/2')
      throw Error('Verify the private project channel before sending.')
    const posted=await get(endpoint,{body})
    const sent=posted.value
    if(posted.status!==201 || !sameUser(sent?.user,me)||sent?.body!==body||!Number.isSafeInteger(sent.id)||sent.id<=0||
       sent.issue_url!=='https://api.github.com'+base+'/issues/2'||!sent.created_at||sent.created_at!==sent.updated_at)
      throw Error('Delivery uncertain. Read the thread before trying again.')
    return {id:sent.id,account:me.login,posted:sent.created_at,url:'https://github.com/Eljo-M/swarmos/issues/2#issuecomment-'+sent.id}
  }
  async function receive(commit,path){
    if(typeof commit!=='string'||!sha.test(commit))throw Error('A full commit ID is required.')
    validatePath(path)
    const entry=(await get(base+'/git/commits/'+commit)).value
    if(entry.sha!==commit||!sha.test(entry.tree?.sha))throw Error('Commit mismatch.')
    const tree=(await get(base+'/git/trees/'+entry.tree.sha+'?recursive=1')).value
    if(tree.sha!==entry.tree.sha)throw Error('Tree mismatch.')
    const file=regularFile(tree,path)
    const payload=(await get(base+'/contents/'+path.split('/').map(encodeURIComponent).join('/')+'?ref='+commit,{limit:1200000})).value
    const verified=decodeFile(payload,path)
    if(file.blob!==verified.blob||file.size!==verified.size)throw Error('File does not match the pinned tree.')
    return {commit,path,blob:file.blob,size:file.size,sha256:verified.sha256}
  }
  return {me,peer,comments,post,receive}
}
