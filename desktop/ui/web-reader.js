// SPDX-License-Identifier: MIT
// Only reviewed HTTPS addresses enter the broker. Received text stays inert and
// never becomes a new address, model prompt, control label or attachment.
'use strict'
{
 const sha=s=>typeof s==='string'&&/^[0-9a-f]{64}$/.test(s)
 const runID=s=>typeof s==='string'&&/^[0-9a-f]{32}$/.test(s)
 const stages={fetch:'Fetching',extract:'Extracting text',read:'Read',failed:'Failed',blocked:'Blocked'}
 const plain=s=>s.replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g,'�')
 function opaque(s){
  // Give early feedback for the broker's private/shared-link exclusions.
  return /password|apikey|accesskey|authtoken|credential|privatekey|bearer|token|secret|webhook|unsubscribe|signout|logout|activateaccount|resetpassword|magiclink/i.test(s.replace(/[^a-z0-9]/gi,''))||
   /^(sk[-_]|ghp_|github_pat_|akia|aiza|eyj|xoxb-|xoxp-)/i.test(s)||
   (s.length>=20&&(/^[a-z0-9]+$/i.test(s)||s.replace(/\D/g,'').length>=6&&/[a-z]/i.test(s)))
 }
 function address(raw){
  // Never let URL() silently drop credentials, dot segments, default ports or
  // invisible characters. Rust checks public DNS and the actual destination.
  const match=/^https:\/\/([a-z0-9.-]+)(\/[a-z0-9._~\/-]*)?$/i.exec(raw)
  if(!match||raw.length>384)return null
  const host=match[1].toLowerCase(),path=match[2]||'/',labels=host.split('.')
  if(host.length>253||labels.length<2||!/^[a-z]{2,63}$/.test(labels.at(-1))||
   labels.some(l=>!/^([a-z0-9]|[a-z0-9][a-z0-9-]{0,61}[a-z0-9])$/.test(l)||l.startsWith('xn--'))||
   ['local','localhost','localdomain','internal','test','invalid','onion','lan','home','arpa'].includes(labels.at(-1))||
   labels.some(opaque)||path.split('/').some(p=>p.length>96||p.startsWith('.')||p.endsWith('.')||p.includes('..')||opaque(p))||
   path.includes('//'))return null
  const url='https://'+host+path
  return url.length<=384?url:null
 }
 function valid(r,urls,run){
  const a=r?.anchor
  if(!a||a.v!==1||!runID(a.run)||a.run!==r.run||run&&r.run!==run||
    ![a.public_key,a.nonce,a.final_hash].every(sha)||a.count!==urls.length*2+1||
    !Array.isArray(r.pages)||r.pages.length!==urls.length||r.workers!==Math.min(urls.length,2))return false
  return r.pages.every((p,i)=>p?.url===urls[i]&&p.worker===1+i%r.workers&&
   (p.status==='read'?sha(p.digest)&&Number.isSafeInteger(p.bytes)&&p.bytes>0&&p.bytes<=1048576&&
    typeof p.title==='string'&&Array.from(p.title).length<=200&&typeof p.excerpt==='string'&&
    p.excerpt.trim()!==''&&Array.from(p.excerpt).length<=3000:
    ['failed','blocked'].includes(p.status)&&p.bytes===0&&p.title===''&&p.excerpt===''&&p.digest===''))
 }
 const small=s=>make('p',s,'webNote')
 function results(group,r,edit){
  const receipt=evidence('Website reader · '+r.pages.length+(r.pages.length===1?' address':' addresses'),r.anchor)
  const bar=line('','webBar')
  bar.append(make('h3','Website excerpts'))
  addButton(bar,r.anchor.count+' signed records',()=>openReceipt(receipt))
  addButton(bar,'Edit addresses',edit)
  group.replaceChildren(bar,small('Untrusted page text · Records document retrieval. Check claims independently.'))
  const list=make('ol','','webList')
  for(const p of r.pages){
   const item=make('li'),top=line('','webBar')
   top.append(make('small','Worker '+p.worker),make('small',stages[p.status],p.status==='read'?'webOk':'webIssue'))
   item.append(top,make('code',p.url,'webAddress'))
   if(p.status==='read'){
    if(p.title.trim())item.append(make('h4',plain(p.title)))
    const quote=make('blockquote',plain(p.excerpt))
    quote.dir='auto'
    item.append(quote)
    const info=make('details')
    info.append(make('summary',p.bytes.toLocaleString()+' bytes · SHA-256'),make('code',p.digest))
    item.append(info)
   }else item.append(small(p.status==='blocked'?'The reader blocked this request.':'No excerpt returned. Check the public address before retrying.'))
   list.append(item)
  }
  group.append(list)
 }
 window.prepareWebReader=({urls=[]},panel)=>{
  const {node,status}=panel
  const group=make('section','','webReader')
  group.setAttribute('aria-label','Website reader')
  status.setAttribute('role','status')
  const input=make('textarea')
  input.rows=3;input.autocomplete='off';input.spellcheck=false;input.wrap='soft';input.dir='ltr'
  input.placeholder='https://…'
  input.value=Array.isArray(urls)?urls.map(s=>typeof s==='string'?plain(s.replace(/[\r\n\t]/g,'�')):'').join('\n'):''
  const issue=line('','webIssue')
  issue.setAttribute('role','alert')
  input.oninput=()=>{input.removeAttribute('aria-invalid');issue.textContent=''}
  const show=target=>{
   if(current!=='chat'||!group.isConnected)return
   target?.focus({preventScroll:true})
   group.scrollIntoView({block:group.clientHeight>$('stream').clientHeight?'start':'nearest'})
  }
  let pending=false
  function edit(message=''){
   if(pending)return
   const label=make('label','Public HTTPS addresses · One per line')
   label.append(input)
   const bar=line('','webBar')
   const review=addButton(bar,'Review addresses',reviewLocal,'primary')
   bar.append(make('small','1–4 pages'))
   issue.textContent=message
   status.textContent='Website reader · Review required'
   status.classList.remove('complete')
   group.replaceChildren(make('h3','Read public pages'),small('After Windows approval, SwarmOS fetches the pages online and WSL extracts the text. Leave out private links, queries and access tokens.'),label,
    small('UTF-8 HTML or text only · No redirects, cookies, scripts or model calls.'),issue,bar)
   review.type='button'
   show(input)
  }
  function reviewLocal(){
   if(pending||busy||scanning||!group.isConnected)return
   const raw=input.value.split('\n').map(s=>s.trim()).filter(Boolean)
   const targets=raw.map(address)
   const bad=targets.findIndex(s=>!s)
   if(!targets.length||targets.length>4||bad>=0||new Set(targets).size!==targets.length){
    issue.textContent=!targets.length||targets.length>4?'Enter 1 to 4 addresses.':bad>=0?
     'Check address '+(bad+1)+'. Use a public HTTPS domain and simple path up to 384 characters. Remove ports, private codes, queries, fragments and encoded characters.':
     'Remove repeated addresses.'
    input.setAttribute('aria-invalid','true');input.focus()
    return
   }
   const chosen=guest(),summary=make('h3','Review network access')
   const list=make('ol','','webList webQueue')
   for(const url of targets){
    const item=make('li'),state=make('small','Pending')
    item.append(make('code',url,'webAddress'),state)
    list.append(item)
   }
   const controls=line('','webBar')
   addButton(controls,'Windows approval…',()=>read(targets,chosen,list,controls),'primary')
   addButton(controls,'Edit addresses',()=>edit())
   status.textContent='Website reader · No requests sent'
   group.replaceChildren(summary,small('WSL · '+plain(chosen.distro)+' / '+plain(chosen.user)),list,
    small('Each site receives its address and your connection details. Up to two workers read up to 1 MiB per page. Excerpts are limited to 3,000 characters. No model calls.'),controls)
   summary.tabIndex=-1
   show(summary)
  }
  async function read(targets,chosen,list,controls){
   if(pending||busy||scanning||!group.isConnected||!controls.isConnected)return
   const now=guest()
   if(chosen.user!==now.user||chosen.distro!==now.distro)return edit('WSL settings changed. Review again.')
   pending=true
   let failed='',run='',unlisten
   const stop=stopGeneration
   await action('Reading websites',async()=>{
    const scope='Website reader · Online requests to reviewed addresses. WSL extracts text. No model calls.'
    text('scope',scope)
    status.textContent='Website reader · Waiting for Windows approval…'
    try{
     unlisten=await window.__TAURI__.event.listen('web-read-step',({payload:e})=>{
      if(!pending||stop!==stopGeneration||!runID(e?.run)||run&&e.run!==run||!Object.hasOwn(stages,e.stage)||
       !Number.isInteger(e.slot)||!targets[e.slot])return
      run=e.run
      const row=list.children[e.slot]
      if(row.dataset.done)return
      row.querySelector('small').textContent=stages[e.stage]
      if(['blocked','read','failed'].includes(e.stage))row.dataset.done='true'
      status.textContent='Website reader · '+list.querySelectorAll('[data-done]').length+' of '+targets.length+' finished'
     })
     if(stop!==stopGeneration)throw Error()
     const response=await invoke('web_read',{guest:chosen,urls:targets})
     if(stop!==stopGeneration||!valid(response,targets,run))throw Error()
     results(group,response,()=>edit())
     const successes=response.pages.filter(p=>p.status==='read').length
     status.textContent='Website reader · '+successes+' of '+targets.length+' read'
     status.classList.toggle('complete',successes===targets.length)
    }catch{
     failed=stop!==stopGeneration?'Reading stopped. Requests already sent may have reached the sites. Review again to retry.':
      'No confirmed result. Check Windows approval, the addresses and your WSL settings before trying again.'
    }finally{unlisten?.()}
   })
   pending=false
   if(failed)edit(failed)
   else show(group.querySelector('button'))
  }
  node.append(group)
  edit()
 }
}
