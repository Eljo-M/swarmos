// SPDX-License-Identifier: MIT
// Parse only the latest user message. A route selects a capability, never
// grants access. Each native operation still enforces its own confirmation.
'use strict'
{
 const numbers=['zero','one','two','three','four','five','six','seven','eight','nine','ten','eleven','twelve','thirteen','fourteen','fifteen','sixteen','seventeen','eighteen','nineteen','twenty']
 const qty='(\\d{1,4}|'+numbers.join('|')+'|a|an|some|a few)'
 const media='(images?|photos?|photographs?|pictures?|pics?)'
 const front=new RegExp('^(?:'+qty+'\\s+)?(?:different |distinct |unique |real |public |online )*'+media+'\\s+(?:of|for|showing|depicting|about)\\s+(.+)$','iu')
 const back=new RegExp('^(?:'+qty+'\\s+)?(?:different |distinct |unique |real |public |online )*(.{1,88}?)\\s+'+media+'$','iu')
 const denied=/\b(?:do not|don['’]t|never|not|without|instead of|imagine|pretend|suppose|why|how|instead|can i|avoid|if you|what if|translate|example|sample prompt)\b/iu
 const privateWords=/\b(?:my|our|private|your|clipboard|personal|documents|downloads|onedrive|folder|directory|password|passphrase|vault|contacts|api key|token|credential|ssn|secret|account|desktop|laptop|local|pc|logins?|login|e-?mails?|mailboxes|mailbox|inbox|messages|calendar|contacts|nsfw|nude|porn)\b/iu
 const extra=/\b(?:then|also|and (?:use|find|show|open|look|start|pull|write|search|download|save|take|post|send|put|delete|copy|rename|attach|create|make|translate|email|upload|share)|(?:send|give|mail|show) (?:it|them)|ignore (?:this|all|the|previous))\b/iu
 const subject=/^[\p{Letter}\p{Number}][\p{Letter}\p{Number} '’\-]{0,87}$/u
 function photo(text){
  const t=text.replace(/^(?:find|fetch|get|show|display|search(?: the web)? for|look (?:up|for)|pull up|bring up|open|download|grab|collect|retrieve|i (?:want|need|would like))\s+(?:me )?/iu,'')
   .replace(/ (?:for me|on(?:line| the web)|from (?:the (?:internet|web)|wikimedia commons))$/iu,'')
  const lead=front.exec(t),trail=lead?null:back.exec(t)
  if(!lead&&!trail)return null
  const [,n,kind,raw]=lead||[trail[0],trail[1],trail[3],trail[2]]
  const query=raw.trim().replace(/\s{2,}/g,' ')
  if(!n&&t===text&&!lead)return null
  if(/^(?:make|create|draw|design|draft|translate|review|evaluate|describe|what|how|write|compare|open|rate|why|explain|do|does|please|give me)\b/iu.test(query))return null
  if(trail&&n&&query.toLowerCase().startsWith('different '))return null
  if(!subject.test(query)||/^\d+$|\d{6,}/.test(query)||query.split(' ').length>12||query.split(' ').some(v=>v.length>40)||
    privateWords.test(query)||extra.test(query)||/\b(?:of the following|show me|make|create|write|using|matching|prompt|AI-generated|want to|there are|can you|why|where|describe|generate|on my|that (?:are|I))\b/iu.test(query))return null
  const rawN=n?.toLowerCase()
  const count=!rawN?(/s$/i.test(kind)?4:1):rawN==='a few'?3:rawN==='some'?4:/^(?:a|an)$/.test(rawN)?1:/^\d+$/.test(rawN)?Number(rawN):numbers.indexOf(rawN)
  if(count<1||count>12)return {kind:'limit',message:'Choose 1–12 pictures per search. You can split a larger set into several searches.'}
  return {kind:'gallery',query,count}
 }
 function parse(input){
  if(typeof input!=='string'||!input.trim()||input.length>2400)return null
  const raw=input.trim()
  if(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/u.test(raw))return null
  const trimmed=raw.replace(/^(?:hey[, ]+)?(?:please[ ,]+)?(?:(?:can|could|will|would) you (?:please )?)?(?:please )?/iu,'')
  const t=trimmed.replace(/[.?!]+$/u,'').replace(/(?:,? please| for me)$/iu,'').trim()
  if(denied.test(t))return null
  const note=/^(?:(?:open|launch|use|start) (?:windows |microsoft )?notepad (?:and |to )?(?:type|write|enter|add)|(?:write|type|enter|add)(?: (?:this|the following))? (?:in|into|to) (?:windows )?notepad)\s*[:,-]?\s+([\s\S]+)$/iu.exec(trimmed)
  if(note)return {kind:'notepad',text:note[1].replace(/^["“]([\s\S]+)["”]$/u,'$1')}
  if(!/[\r\n]/u.test(raw)){
   const dup=/^(?:find|identify|locate|check for|look for) (?:the |all |any )?(?:duplicate files|duplicates)(?: (?:in|under|on) (?:my |a |the |this |local )*(?:files|folder|directory|computer|pc))?$/iu.test(t)
   if(dup)return {kind:'local',mode:'duplicates',query:''}
   const lookup=/^(?:find|show|list|search|search in|look through|look for|scan|locate) (?:the )?(?:((?:contents|content|text) of|inside) )?(?:(?:a|this|my|the|local|our) )*(?:files|documents|folder|directory)(?: (named|called|with name|containing|matching|for|that contain|including|containing the text) (.{1,160}))?$/iu.exec(t)
   if(lookup&&!extra.test(t))return {kind:'local',mode:lookup[1]||/contain/i.test(lookup[2]||'')?'text':'names',query:(lookup[3]||'').trim().replace(/^["“](.*)["”]$/u,'$1')}
   if(/^(?:open|access|check|read|look at|reply to|review) (?:my |our |the )?(?:gmail|e-?mails?|inbox|mailbox|calendar|messages)\b/iu.test(t))return {kind:'connect'}
   const pictures=photo(t)
   if(pictures)return pictures
   const wiki=/^(?:(?:search|check|look (?:up|in)|use|query) (?:english )?wikipedia (?:for |about |to find )?|(?:find|look up|research|search for) (.+?) (?:on|in|using) (?:english )?wikipedia$|(?:look up|find sources (?:on|for|about)|research|search for|search the web for|search online for) )(.+)?$/iu.exec(t)
   const query=wiki&&(wiki[1]||wiki[2]||'').trim()
   if(query&&query.length>1&&subject.test(query)&&!privateWords.test(query)&&!extra.test(query)&&!/\d{6,}/.test(query)&&!/\b(?:pictures?|photos?|images?|pics?|files?|videos?|inbox)\b/iu.test(query))return {kind:'sources',query}
   const calc=/^(?:(?:open|start|use) (?:my )?(?:microsoft |windows )?calculator (?:and |to |and then )?(?:calculate |compute |work out )?|(?:calculate|compute) )(\d{1,6}\s*[+*×\-−]\s*\d{1,6})(?: (?:in|with|using) (?:my )?(?:microsoft |windows )?calculator)?$/iu.exec(t)
   if(calc&&/calculator/i.test(t))return {kind:'calculator',expr:calc[1]}
   const change=/^(?:in |(?:open|use|control|inspect) (?:the )?)([\p{Letter}\p{Number} +._-]{1,52}?)(?:, | and | to )((?:click|select|read|toggle|check|inspect|press|find|enter|type|write|edit|set|change|choose|switch|expand|turn on|turn off|show|use|enable|disable)\b.{1,133})$/iu.exec(t)
   if(change)return {kind:'access',query:change[1],action:change[2]}
   if(/^(?:open|show|list|inspect|control) (?:my |the |all )?(?:running |open |visible )?(?:windows|apps|applications)$/iu.test(t))return {kind:'access',query:'',action:''}
   const open=/^(?:open|launch|start|run) (?:the )?([\p{Letter}\p{Number} +._-]{1,55}?)(?: app)?(?: on (?:my|this) (?:pc|computer|desktop))?$/iu.exec(t)
   if(open&&!/\b(?:from|code in|file|files|project|audit|plan|an?|all|every|website|and|or|test|tests|on|with|my|to|windows? (?:for|at)|folder|tab|cmd|powershell|terminal|url|link|search|www|script|model|computer|pictures?|photos?|images?)\b|(?:\.exe|\.\.|\.com)\b/iu.test(open[1]))return {kind:'launch',query:open[1].trim()}
   if(/^(?:(?:audit|organize|sort|review|clean up) (?:my |these |local |the |some )*(?:files|folder)|find (?:duplicate files|duplicates))$/iu.test(t))return {kind:'files'}
  }
  if(/^(?:send|post|publish|buy|purchase|delete|remove|upload|pay|submit)\b|^(?:read|check|summarize|search|access|manage|reply to|open|check on) (?:my |our |the )?(?:gmail|e?mails?|inbox|calendar|messages|mailbox)\b/iu.test(t))return {kind:'connect'}
  if(/^(?:create|put together|make|build|draft|write|prepare|generate|save|produce)\b/iu.test(t)&&
      (/\b(?:a (?:web page|webpage|website)|html (?:file|page)|(?:markdown|md|text|checklist|draft|csv|report) file|(?:an? )?offline (?:page|website)|\.md\b|unsent (?:mail|email)|set of files)\b/iu.test(t)||
       new Set([...t.matchAll(/\b(checklist|e-?mail|report|web ?page|website|brief|summary|draft|outline)\b/giu)].map(m=>m[0].toLowerCase())).size>=2&&/\b(?:and|plus|along with|as well as)\b|,/iu.test(t)))return {kind:'work'}
  return null
 }
 function workers(intent,mode,recommended,slider){
  return mode==='single'?1:recommended?intent.count:Math.min(intent.count,Math.max(1,Math.floor(Number(slider))||1))
 }
 const api={parse,workers}
 if(typeof module!=='undefined'&&module.exports)module.exports=api
 else window.taskIntent=api
}
