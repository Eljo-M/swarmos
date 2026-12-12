// SPDX-License-Identifier: MIT
// The reply is data. Render a small, fixed vocabulary without parsing HTML,
// resolving URLs, loading language plugins or consulting the network.
'use strict'
;(()=>{
 const tools=new WeakMap()
 function element(tag,cls,text){
  const e=document.createElement(tag)
  if(cls)e.className=cls
  if(text!==undefined)e.textContent=text
  return e
 }
 function format(source){
  if(source.length>48000)return null
  const lines=source.split(/(?<=\n)|(?<=\r)(?!\n)/)
  if(lines.length>900)return null
  let budget=3600,styled=false
  const root=document.createDocumentFragment()
  function syntax(parent,text){
   if(!text)return
   const mark=element('span','replySyntax',text)
   mark.hidden=true
   parent.append(mark)
  }
  function inline(parent,text){
   // Only isolated, paired markers. Leave ambiguous runs, links and tags
   // intact, including the destination text for Markdown-style links.
   if(/[<>]|\]\(|https?:\/\//i.test(text)){parent.append(text);return}
   const tokens=/`[^`\r\n]+`|(?<![\\*])\*\*[^*\s](?:[^*]*[^*\s])?\*\*(?!\*)|(?<![\\*\w])\*[^*\s](?:[^*]*[^*\s])?\*(?![\w*])|(?<![\\_\w])_[^_\s](?:[^_]*[^_\s])?_(?![\w_])/g
   let from=0
   for(const m of text.matchAll(tokens)){
    if((budget-=4)<0)return
    const token=m[0],count=token.startsWith('**')?2:1
    const tag=token.startsWith('`')?'code':count===2?'strong':'em'
    parent.append(text.slice(from,m.index))
    syntax(parent,token.slice(0,count))
    parent.append(element(tag,'',token.slice(count,-count)))
    syntax(parent,token.slice(-count))
    from=m.index+token.length;styled=true
   }
   parent.append(text.slice(from))
  }
  let list=null,previous='',gap=false
  for(let i=0;i<lines.length;i++){
   if((budget-=3)<0)return null
   const line=lines[i],s=line.replace(/[\r\n]+$/,''),eol=line.slice(s.length)
   if(!s.trim()){
    syntax(list?.lastElementChild||root,line);gap=true
    continue
   }
   const fence=/^ {0,3}(```|~~~)[\w.+#-]*[ \t]*$/.exec(s)
   if(fence){
    let end=i+1
    while(end<lines.length&&lines[end].trim()!==fence[1])end++
    if(end===lines.length){
     // A truncated fence is still model output. Show it literally.
     root.append(element('pre','replyFence',lines.slice(i).join('')))
     styled=true;break
    }
    const block=element('pre','replyFence')
    syntax(block,line)
    block.append(element('code','',lines.slice(i+1,end).join('')))
    syntax(block,lines[end])
    root.append(block)
    list=null;previous='fence';gap=false;i=end;styled=true;continue
   }
   const item=/^( {0,3})([-+*]|\d{1,4}[.)])([ \t]+)(\S.*)$/.exec(s)
   if(item){
    const number=/^\d/.test(item[2]),tag=number?'ol':'ul'
    if(!list||list.localName!==tag){
     list=element(tag)
     root.append(list)
    }
    const row=element('li')
    if(number)row.value=parseInt(item[2],10)
    syntax(row,item[1]+item[2]+item[3])
    inline(row,item[4]);syntax(row,eol)
    list.append(row)
    previous='list';gap=false;styled=true;continue
   }
   list=null
   const head=/^(#{1,6}[ \t]+)(\S.*)$/.exec(s)
   const emphasis=/^\*\*([^*\s][^*]{0,125})\*\*$/.exec(s)
   let part
   if(head||emphasis){
    const sub=head?head[1].startsWith('###'):previous==='heading'&&!gap
    part=element(sub?'h4':'h3')
    if(head){syntax(part,head[1]);inline(part,head[2])}
    else{syntax(part,'**');part.append(emphasis[1]);syntax(part,'**')}
    previous='heading';styled=true
   }else{
    part=element('div',gap?'replyPara':'replyLine')
    inline(part,s)
    previous='line'
   }
   syntax(part,eol);root.append(part);gap=false
  }
  // Keep exact source fidelity even for CRLF, truncated or oversized input.
  return budget>=0&&styled&&root.textContent===source?root:null
 }
 window.renderReply=(body,original,kind='answer')=>{
  const raw=typeof original==='string'?original:''
  tools.get(body)?.remove();tools.delete(body)
  body.classList.remove('replyReadable','replyOriginal')
  body.textContent=raw
  if(!raw||!body.parentNode)return
  const label=kind==='agent'?'agent contribution':kind==='review'?'review':'answer'
  const bar=element('div','replyTools')
  bar.setAttribute('role','group')
  bar.setAttribute('aria-label','Text options for this '+label)
  const copy=element('button','','Copy')
  copy.type='button'
  copy.title='Copy original '+label
  copy.setAttribute('aria-label',copy.title)
  const note=element('span','replyNotice')
  note.setAttribute('role','status')
  bar.append(copy)
  const parsed=format(raw)
  let toggle,originalMode=false
  function showOriginal(on){
   if(!parsed)return
   if(on)body.textContent=raw
   else body.replaceChildren(originalMode?format(raw):parsed)
   originalMode=on
   body.classList.toggle('replyReadable',!on)
   body.classList.toggle('replyOriginal',on)
   toggle.setAttribute('aria-pressed',String(on))
   if(body.id==='critiqueText')body.scrollTop=0
  }
  if(parsed){
   toggle=element('button','','Original text')
   toggle.type='button'
   toggle.title='Show the exact text returned by the model'
   toggle.onclick=()=>{
    if(!bar.isConnected||tools.get(body)!==bar||body.hidden||body.textContent!==raw)return
    note.textContent=''
    showOriginal(!originalMode)
    toggle.scrollIntoView({block:'nearest'})
   }
   bar.append(toggle)
   showOriginal(false)
  }
  bar.append(note)
  tools.set(body,bar);body.after(bar)
  copy.onclick=async()=>{
   if(!bar.isConnected||tools.get(body)!==bar||body.hidden||body.textContent!==raw)return
   note.textContent=''
   try{
    await navigator.clipboard.writeText(raw)
    if(tools.get(body)===bar)note.textContent='Copied'
   }catch{
    if(!bar.isConnected||tools.get(body)!==bar||body.hidden||body.textContent!==raw||document.activeElement!==copy)return
    showOriginal(true)
    const range=document.createRange(),selection=getSelection()
    range.selectNodeContents(body)
    selection.removeAllRanges();selection.addRange(range)
    note.textContent='Selected · Press Ctrl+C'
   }
  }
 }
})()
