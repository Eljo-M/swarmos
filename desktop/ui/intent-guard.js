// SPDX-License-Identifier: MIT
// Ask before routing uncertain requests. This layer has no model, app, file,
// network or history access. A suggestion only replaces the editable draft.
'use strict'
{
 const intent=typeof module!=='undefined'&&module.exports?require('./intents.js'):window.taskIntent
 const words='zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty'.split(' ')
 const quantity='(?:\\d{1,4}|'+words.join('|')+')'
 const media='(?:pictures?|photos?|photographs?|images?|pics?)'
 const papers='(?:papers?|articles?|studies|publications?)'
 const amount=new RegExp('\\b('+quantity+')\\s+(?:(?:different|distinct|unique|public|real|scholarly|academic|research) )*('+media+'|'+papers+')\\b','iu')
 const rest=new RegExp('^(?:(?:make sure|ensure|check|verify)(?: that)? )?(?:(?:the |this |that )?(?:same )?(?:set|collection|list|batch|results?|group|total|there|it) )?(?:(?:must |should |will |to )?(?:consists? of|includes?|contains?|has|have|is|are|be|equals?|adds? up to) )?(?:(?:exactly|only|precisely|just) )?('+quantity+')(?: ('+media+'|'+papers+'|of them|items?|results?))?(?: in (?:total|all|the same (?:set|collection)))?[.!?]?$','iu')
 const blocked=/^(?:please )?(?:(?:do not|don['’]t|never) (?:open|use|run|launch|start|touch|switch to|activate)|(?:without|avoid) (?:opening|using|running|launching|starting|touching|switching to|activating)) (?:the )?[\p{L}0-9][\p{L}0-9 +_.-]{0,48}[.!?]?$/iu
 const vague=/^(?:(?:please|also|then|just) )*(?:do|handle|finish|take care of|complete|sort out|deal with|work on|arrange) (?:(?:the |that |those |all )?(?:other|remaining|usual|rest|next|previous|last)(?: (?:tasks?|things?|parts?|stuff|items?|steps?|of (?:it|them)))?(?: (?:from |as |we |that |you |I ).{1,90})?|(?:what|everything|the things?) (?:else )?(?:we|you|I) .{1,90})[.!?]?$/iu
 const split=/(?:[,;.!]\s*|\s+)(?:(?:and|but|then|also|while|however|except)\b[,\s]+)?(?=(?:please )?(?:make sure|ensure|verify|check|there (?:are|should)|(?:the |this |that )?(?:same )?(?:set|collection|list|batch|results?|total)\b|(?:exactly|only|precisely|just) |do not|don['’]t|never|without|avoid|do |handle|finish|take care of|complete|sort out|deal with|work on|arrange)\b)/giu
 const count=s=>/^\d+$/u.test(s)?Number(s):words.indexOf(s.toLowerCase())
 const type=s=>new RegExp('^'+media+'$','iu').test(s)?'gallery':new RegExp('^'+papers+'$','iu').test(s)?'research':''
 function check(input){
  if(typeof input!=='string'||!input.trim()||input.length>2400||/[\x00-\x1f\x7f-\x9f\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/u.test(input))return null
  const prompt=input.trim()
  // Quoted instructions, literal typing targets and examples are data.
  if(/["\x60“”‘]|(?:^|\s)'|^(?:please )?(?:type|enter|insert|paste|translate|explain|imagine|pretend|suppose|what if|how|why)\b|\b(?:in|into|to) (?:a |the )?(?:notepad|text (?:editor|box))\b/iu.test(prompt))return null
  if(!/^(?:(?:can|could|would|will) you |please )*(?:find|look|fetch|show|collect|pull|bring|give|get|display|search|review|check|research|read|write|draft|prepare|build|open|launch|calculate|create|compose|make|summari[sz]e|compare|list|plan|design|update|sort|organize|analyse|analyze)\b/iu.test(prompt))return null
  for(const cut of prompt.matchAll(split)){
   const first=prompt.slice(0,cut.index).trim()
   const tail=prompt.slice(cut.index+cut[0].length)
   if(!first||!tail||tail.length>180)continue
   if(vague.test(tail)){
    const choices=[{label:'Review first task only',text:first}]
    return {kind:'clarify',title:'What should the other task be?',detail:'I can’t identify “'+tail.replace(/[.!?]$/u,'')+'” from this request. Name the task and its target, or review the first part on its own.',choices}
   }
   const second=rest.exec(tail)
   const limited=blocked.test(tail)
   if(!second&&!limited)continue
   const prior=intent.parse(first)
   if(limited&&prior?.kind==='gallery'){
    if(/\b(?:and|then|or|except|if|unless|only|save|send|upload|share|login|offline|cloud|api|web|internet|online|remote|network|wi-?fi|data|private|connection|wikimedia|commons|files?|permissions?|history|model|search|browser|ai)\b/iu.test(tail)){
     return {kind:'clarify',title:'Check the search limits',detail:'Public image search sends the topic to Wikimedia Commons. Edit this request to clarify what you allow.',choices:[]}
    }
    return {kind:'restricted',text:first,detail:'Only the public image search is available here. The named app won’t be opened. Review the shorter request before sending.'}
   }
   const declared=amount.exec(first)
   if(!declared||!second)continue
   const group=type(declared[2]),other=type(second[2]||'')
   if(other&&other!==group)continue
   const a=count(declared[1]),b=count(second[1])
   if(a===b||!Number.isInteger(a)||!Number.isInteger(b))continue
   const choices=[]
   for(const n of [a,b]){
    const text=first.slice(0,declared.index)+n+first.slice(declared.index+declared[1].length)
    const r=intent.parse(text)
    if(r?.kind===group&&r.count===n&&(!prior?.query||prior.query===r.query))choices.push({label:'Use '+n,text})
   }
   return {kind:'clarify',title:'How many '+(group==='gallery'?'pictures':'sources')+'?',detail:'You asked for both '+a+' and '+b+' in one set. Pick a count to review, or edit the request to describe separate sets.',choices}
  }
  return null
 }
 if(typeof module!=='undefined'&&module.exports)module.exports={check}
 else window.goalGuard={check}
}
