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
 const extra=/\b(?:then|also|(?:and|plus|while)\s+(?:use|find|show|open|look|start|pull|write|search|download|save|take|post|send|put|delete|copy|rename|attach|create|make|translate|email|upload|share|summari[zs]e|analy[sz]e|draft|prepare|collect|describe|review|export|explain|generate|compile|build|turn|compare|print)|(?:send|give|mail|show) (?:it|them)|ignore (?:this|all|the|previous))\b/iu
 const subject=/^[\p{Letter}\p{Number}][\p{Letter}\p{Number} '’\-]{0,87}$/u
 function photo(text){
  const t=text.replace(/^(?:i (?:want|need|would like) you to |would you mind )?/iu,'')
   .replace(/^(?:find|fetch|get|show|display|search(?: the web)? for|look (?:up|for)|pull up|bring up|dig up|open|download|grab|collect|retrieve|i (?:want|need|would like))\s+(?:me )?/iu,'')
   .replace(/ (?:for me|on(?:line| the web)|from (?:the (?:internet|web)|wikimedia commons))$/iu,'')
   .replace(/ (?:to use )?for (?:my|our|a|the) (?:(?:school|class|science|history|art|geography|group) )?(?:class|project|assignment|presentation|slideshow|report|lecture|slides|wallpaper)$/iu,'')
   .replace(/ (?:that show|showing|of) what (?:an? |the )?([^?!.,]{2,70}) looks? like$/iu,' of $1')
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
 // Only independent, complete public requests can share one native review.
 // Never treat a dependent clause or an attachment as another search.
 const startsRead='(?:find|fetch|get|show|display|search|look|pull up|bring up|collect|retrieve|research|deep research|(?:do|run|start|conduct) (?:a )?deep research|compare|review|check|papers|studies|pictures|images|photos|'+qty.replace('(','(?:')+')'
 const morePictures=new RegExp('^'+qty+' of (.+)$','iu')
 const splitRead=new RegExp('(?:[.,;]\\s+|\\s+|\\r?\\n)(?:(?:and(?: also)?|plus|also|while|&)\\s+)(?='+startsRead+'\\s)','iu')
 const papers=/^(?:(?:(?:do|run|conduct|start) (?:a )?)?deep research(?: on| into| about| for)?|research(?: on| about)?|(?:(?:find|collect|review|compare|search for) )?(?:([0-9]{1,3}|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty) )?(?:research |academic |scientific |scholarly )?(?:papers|publications|studies|articles|journal articles) (?:about|on|for|related to)|(?:search|check) (?:crossref|openalex) for)[:\s]+(.+)$/iu
 function parallelReads(t){
  if(t.length>840||privateWords.test(t)||/\b(?:then|after(?:wards)?|before|next|finally|use them|those|these|their|same|based on|with the results|in order|one by one|sequentially|followed by)\b/iu.test(t))return null
  const tasks=t.replace(/^(?:in parallel|simultaneously)[, ]+/iu,'')
   .replace(/ (?:in parallel|simultaneously|at (?:the )?same time|at once)$/iu,'')
   .split(splitRead).flatMap(s=>s.split(/(?:\s*[,;]\s+|\s*;\s*|\r?\n+|[.!?]\s+)/u))
   .map(s=>s.trim().replace(/^(?:and |please |also )+/iu,'')).filter(Boolean)
  if(tasks.length<2)return null
  const jobs=[],seen=new Set()
  let max=0,photos=0,sources=0
  for(const task of tasks){
   const again=jobs.at(-1)?.tool==='photos'&&morePictures.exec(task)
   const paper=papers.exec(task),picture=paper?null:photo(again?again[1]+' pictures of '+again[2]:task)
   if(picture?.kind==='limit')return picture
   if(!paper&&picture?.kind!=='gallery')return null
   const query=paper?paper[2].trim():picture.query
   if(!subject.test(query)||privateWords.test(query)||extra.test(query)||/\d{6,}|\b(?:delete|send|upload|click|open|launch|save|post|ignore|emails?|prompt|login|using|run|attach|including|with|describe|translate|summarize)\b/iu.test(query))return null
   if(paper&&(query.length<2||query.split(/\s+/u).length>16||/\b(?:videos?|pictures?|files?|photos?|images?|websites?)\b/iu.test(query)))return null
   const tool=paper?'research':'photos',key=tool+' '+query.toLowerCase()
   if(seen.has(key))return {kind:'limit',message:'Combine repeated topics or give each search a different subject.'}
   seen.add(key)
   const count=paper?(paper[1]?(/^\d/u.test(paper[1])?Number(paper[1]):numbers.indexOf(paper[1].toLowerCase())):30):picture.count
   if(paper)sources+=count
   else photos+=count
   if(count<1||sources>60||photos>12||tasks.length>4)return {kind:'limit',message:'Choose up to four searches with a total of 12 pictures and 60 indexed abstracts.'}
   max+=paper?2:count
   jobs.push({tool,query,count})
  }
  return {kind:'parallel',jobs,count:Math.min(max,12)}
 }
 // An instruction to type a quotation (or several lines) has one literal
 // body. Otherwise check for sibling tasks before matching a greedy editor,
 // window-action or connection rule. These clauses never grant authority.
 function mixed(t,note){
  const request=t.replace(/^(?:i (?:want|need|would like) you to |would you mind |help me )/iu,'')
  const retrieve=/^(?:find|search|look (?:up|for)|locate|scan|list|identify|fetch|retrieve|collect|grab|dig up|bring up|pull up|display|show|get|compare|review|check)\b/iu
  const compose=/^(?:create|prepare|make|draft|write|build|produce|design|compose|generate|develop|assemble|compile|turn)\b/iu
  const modify=/^(?:edit|update|revise|amend|correct|convert|rename|move|refactor|fix|debug|reconcile|organize|export|print|save|arrange)\b/iu
  const operation=s=>retrieve.test(s)||compose.test(s)||modify.test(s)||
    /^(?:open|launch|start|run|use|control|inspect|in|read|summari[sz]e|research|deep research|calculate|compute|send|post|share|type|add|enter|switch to|download|upload|delete|remove|pay|buy|publish|submit|copy|paste|put|record|stage|describe|attach|draw)\b/iu.test(s)
  if(!operation(request))return false
  const content=note?note[1]:request
  const masked=content.replace(/"[^"]*"|“[^”]*”|‘[^’]*’|(?:^|\s)'[^']*'(?=[\s,;.!?]|$)/gu,' item ')
  const pieces=masked
    .split(/(?:\s*[,;]\s*|[.!?]\s+|\s+(?:and(?: then)?|then|also|plus|while|next|finally|afterwards|&)\s+|\n+)+/iu)
    .map(s=>s.trim().replace(/^(?:and |then |also |next |finally |afterwards |please )+/iu,'')).filter(Boolean)
  if(pieces.length<2)return false
  const pc=/\b(?:notepad|calculator|paint|word|excel|office|windows|outlook|g-?mail|inbox|slack|teams|calendar|mcp|connector|connected app|apps?|window|vs code|powerpoint|crm|settings|chrome|edge|firefox|visual studio|blender|bambu studio)\b/iu
  // A first capability and an independent request are enough for a plan.
  // No individual clause is sent to a provider by this parser. A source
  // followed by an unsupported transformation must stay visible as well.
  const source=s=>/^(?:deep )?research /iu.test(s)||retrieve.test(s)&&
   /\b(?:photos?|photographs?|pictures?|pics|images?|studies|papers?|abstracts?|publications?|articles?|wikipedia|openalex|crossref|files|folders?|directory|documents|duplicates)\b/iu.test(s)
  const output=/^(?:create|prepare|make|draft|write|build|produce)\b.*\b(?:checklist|brief|report|page|outline|summary|draft|website|markdown|note)\b/iu
  // Preserve an explicitly ordered remainder for manual review even when
  // no capability recognizes its verb. Quoted strings remain a single span.
  const orderedRemainder=/(?:\s+(?:then|afterwards|finally)\s+|;\s*)\S/iu.test(masked)&&
     (source(pieces[0])||pc.test(pieces[0])||output.test(pieces[0])||!!note)
  // Independent instructions can also be wholly unsupported. Keep separate
  // action spans visible for review rather than selecting one arbitrary tool.
  // A list of output nouns still goes to the document planner.
  const siblings=pieces.slice(1).filter(operation)
  const separate=(compose.test(pieces[0])||modify.test(pieces[0]))&&
   (siblings.some(p=>modify.test(p)||source(p))||siblings.length>=2||
    modify.test(pieces[0])&&siblings.some(p=>compose.test(p)))
  const different=source(pieces[0])&&pieces.slice(1).some(p=>operation(p)&&
     !/^(?:send|post|share|upload|pay|buy|delete|publish|submit|remove|download)\b/iu.test(p))||
    separate
  const orderedPublic=/\b(?:then|afterwards|next|finally)\s+(?:find|research|collect|review|show|search|pull up|get)\b/iu.test(t)&&
   /\b(?:photos?|pictures?|images?|articles|papers|studies|research)\b/iu.test(pieces[0])
  if(!note&&!different&&!orderedRemainder&&!pc.test(t)&&!orderedPublic&&!/^(?:open|launch|start|run|control|inspect|in|use) /iu.test(t))return false
  if(!note&&pieces.length===2&&/^(?:open|start|use) (?:my )?(?:microsoft |windows )?calculator$/iu.test(pieces[0])&&
    /^(?:calculate|compute|work out) \d{1,6}\s*[+*×\-−]\s*\d{1,6}$/iu.test(pieces[1]))return false
  if(orderedRemainder)return true
  return pieces.slice(1).some((p,i)=>{
   if(operation(p)){
    if(!note&&!i&&/^(?:open|launch|start|use|control|inspect|in) /iu.test(pieces[0])&&
       /^(?:type|enter|write|read|check|show|inspect|find|switch to|use) /iu.test(p)&&!pc.test(p))return false
    return true
   }
   return /^(?:open|launch|start|run|use) /iu.test(pieces[0])&&
    !/^(?:click|press|select|toggle|choose|expand|edit|set|change|turn|enable|disable|calculate|compute)\b/iu.test(p)&&
    (pc.test(p)||/^[A-Z][\p{L}\p{N} +._-]{0,51}$/u.test(p))
  })
 }
 // A comparison opens an empty read-only picker. Never turn the words
 // into window handles, press Find windows, or issue a control command.
 function readers(t){
  const request=/^(compare|inspect|check) (.+?)(?: in parallel| side by side| at the same time)?$/iu.exec(t)
  if(!request)return false
  const body=request[2].replace(/^(?:my |the |these |our )?(?:two |three |four |[2-4] )?/iu,'')
  if(/^(?:open |running |visible )?(?:app )?(?:windows|apps|applications)$/iu.test(body))
   return !/^inspect$/iu.test(request[1])||/\b(?:two|three|four|[2-4]|parallel|side by side)\b/iu.test(t)
  const named=body.replace(/^(?:(?:open |running |visible )?(?:windows|apps|applications)|controls (?:in|for))[: ]+| (?:windows|apps|applications)$/iu,'')
  const names=named.split(/,\s*(?:and )?| (?:and|&) /iu)
  if(names.length<2||names.length>4||new Set(names.map(n=>n.toLowerCase())).size!==names.length)return false
  // Bare names need unambiguous desktop context to avoid diverting ordinary
  // comparisons of concepts. Explicit window requests allow other app names.
  const app=/^(?:(?:microsoft |windows )?(?:paint|notepad|calculator|clock|word|excel|powerpoint|onenote|photos)|visual studio(?: code)?|vs code|bambu studio)$/iu
  return names.every(n=>/^[\p{L}\p{N}][\p{L}\p{N} +_-]{0,51}$/u.test(n)&&
   !/\b(?:then|also|open|run|send|delete|click|press|read|write|type|change|launch|save|close|enable|disable|switch|select|toggle|upload|publish|post|pay|buy|login)\b/iu.test(n)&&
   (named!==body||app.test(n)))
 }
 // Only unambiguous, argument-free lists of known apps reach this picker.
 // Matching supplies hints for review, never a path or launch permission.
 function launchSet(t){
  const arrange=/(?:,? (?:and(?: then)?|then) (?:arrange|tile) (?:them|the windows)(?: side by side)?| side by side)$/i.exec(t)
  const match=/^(?:open|launch|start) (?:(?:the following )?(?:apps|applications): )?([a-zA-Z+,& ]{4,160})$/i.exec(arrange?t.slice(0,arrange.index):t)
  if(!match)return null
  const names=match[1].split(/, *(?:and )?| (?:and|&) /i)
  if(names.length<2||names.length>4)return null
  const known=/^(?:paint|ms paint|mspaint|microsoft paint|notepad|notepad\+\+|calculator|clock|word|microsoft word|excel|microsoft excel|powerpoint|microsoft powerpoint|onenote|visual studio code|vs code|vscode|bambu studio|blender|chrome|google chrome|edge|microsoft edge|firefox|mozilla firefox|vlc|inkscape|krita|libreoffice|obs studio|audacity|photos|snipping tool)$/i
  if(names.some(s=>!known.test(s))||new Set(names.map(s=>s.toLowerCase())).size!==names.length)return null
  return {kind:'launch',query:match[1],apps:names,...(arrange?{arrange:true}:{})}
 }
 function parse(input){
  if(typeof input!=='string'||!input.trim()||input.length>2400)return null
  const raw=input.trim()
  if(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/u.test(raw))return null
  const trimmed=raw.replace(/^(?:hey[, ]+)?(?:please[ ,]+)?(?:(?:can|could|will|would) you (?:please )?)?(?:please )?/iu,'')
  const t=trimmed.replace(/[.?!]+$/u,'').replace(/(?:,? please| for me)$/iu,'').trim()
  // Treat each URL as data. Punctuation and words inside paths are significant.
  const urls=/^(?:read|review|check|compare|summarize|inspect|open|look at|extract text from)(?: (?:these|this))?(?: (?:websites?|sites?|web pages?|pages?|links?|urls?))?[:\s]+(https:\/\/[\s\S]+)$/iu.exec(trimmed)
  if(urls){
   const parts=urls[1].trim().split(/(?:\s+and\s+|,\s+|\s+)/iu)
   if(parts.length<=4&&parts.every(u=>/^https:\/\/[^\s]+$/i.test(u)))return {kind:'web',urls:parts}
   return null
  }
  const note=/^(?:(?:open|launch|use|start) (?:windows |microsoft )?notepad (?:and |to )?(?:type|write|enter|add)|(?:write|type|enter|add)(?: (?:this|the following))? (?:in|into|to) (?:windows )?notepad)\s*[:,-]?\s+([\s\S]+)$/iu.exec(trimmed)||
   /^(?:type|write|enter|add)\s+([\s\S]+?)\s+(?:in|into|to) (?:windows |microsoft )?notepad[.!?]?$/iu.exec(trimmed)
  if(note&&(/[\r\n]/.test(trimmed)||/^(?:"[^"]*"|“[^”]*”|'[^']*'|‘[^’]*’)[.!?]?$/u.test(note[1])))
   return {kind:'notepad',text:note[1].replace(/^(?:"([^"]*)"|“([^”]*)”|'([^']*)'|‘([^’]*)’)[.!?]?$/u,'$1$2$3$4')}
  // Only an explicit local web project may specify unitless numeric output.
  // The exception never reaches a tool, launch, or public search rule.
  const blocked=denied.test(t)
  if(blocked&&(!/\bweb app(?:lication)?\b/iu.test(t)||denied.test(t.replace(/\bwithout units\b/giu,''))))return null
  // This route opens an editable brief only. Avoid treating a native app,
  // external system or multi-action request as a self-contained web project.
  const staticPage=/\b(?:static|offline) (?:website|web page|webpage)\b/iu.test(t)&&!/(?:test|interactive|javascript)/iu.test(t)
  if(/^(?:build|make|create|develop|code)(?: and test)?(?: me)? (?:an? |the |my )?(?:(?:simple|small|single-page|local|interactive|responsive|offline|browser-based|working|basic) )*(?:(?:web|html|javascript|browser) )?(?:app(?:lication)?|webapp|website|web page|webpage|(?:[\p{L}\p{N}-]+ ){1,3}(?:app(?:lication)?|web app|web application|website))\b/iu.test(t)&&
   !/\b(?:desktop|mobile|phone|iphone|mac|linux|electron|store|extension|plugin|logo|icon|mockup|screenshot|proposal|plan for|instructions for|review of|guide to)\b/iu.test(t.split(/\b(?:app(?:lication)?|webapp|website|web page|webpage)\b/iu)[0])&&!/\bapp(?:lication)? (?:store|icon|logo|mockup|screenshot|proposal|review|plan|letter)\b/iu.test(t)&&
   !staticPage&&!/(?:https?:|[\\/]|@|\b(?:native|ios|android|windows|macos|desktop app|swift|electron|tauri|flutter|react|backend|server|database|api|login|payments?|sign in|upload|publish|send|email|password|token|secret|credential|deploy|open|launch|install|download|explain|tutorial|pretend|example)\b)/iu.test(t)){
   if(Array.from(raw).length>1200)return {kind:'limit',message:'Keep your web app brief to 1,200 characters or fewer.'}
   return {kind:'lab',goal:raw}
  }
  if(blocked)return null
  if(/^(?:reconcile|match) (?:(?:an?|the|my) )?(?:(?:pdf|csv|bank) )?statements?(?: (?:against|with|to|and) (?:(?:an?|the|my) )?(?:(?:excel|xlsx|csv) )?ledger)?$/iu.test(t))return {kind:'reconcile'}
  const launches=launchSet(t)
  if(launches)return launches
  if(/^(?:arrange|tile) (?:(?:my|the) )?(?:(?:open|visible) )?windows(?: side by side)?$/iu.test(t))return {kind:'arrange'}
  if(readers(t))return {kind:'readers'}
  const independent=parallelReads(t)
  if(independent)return independent
  if(mixed(t,note)){
   if(/(?:[A-Za-z]:[\\/]|\\\\|https?:|(?:^|\s)[~.]*[\\/]|@|\b(?:password|passphrase|secret|token|api key|credential|example|explain|tutorial|instructions for|how to)\b)/iu.test(t))return null
   return {kind:'queue'}
  }
  if(note){
   // No previous message, clipboard value or app content can fill a bare
   // reference. The exact quoted literal path has already returned above.
   const reference=/\b(?:it|this|that|these|those|them|above|earlier|previous|results?|outputs?|answers?|clipboard)\b|^(?:(?:the|its|your|final|calculated|calculator|calculation) +)*(?:number|value|sum|total|product|difference|sources|findings|response|text|summary)[.?!]*$/iu
   if(reference.test(note[1]))return {kind:'limit',message:'Include the Calculator task before this step, or put the exact text to type in quotes.'}
   return {kind:'notepad',text:note[1]}
  }
  if(!/[\r\n]/u.test(raw)){
   const dup=/^(?:find|identify|locate|check for|look for) (?:the |all |any )?(?:duplicate files|duplicates)(?: (?:in|under|on) (?:my |a |the |this |local )*(?:files|folder|directory|computer|pc))?$/iu.test(t)
   if(dup)return {kind:'local',mode:'duplicates',query:''}
   const lookup=/^(?:find|show|list|search|search in|look through|look for|scan|locate) (?:the )?(?:((?:contents|content|text) of|inside) )?(?:(?:a|this|my|the|local|our) )*(?:files|documents|folder|directory)(?: (named|called|with name|containing|matching|for|that contain|including|containing the text) (.{1,160}))?$/iu.exec(t)
   if(lookup&&!extra.test(t))return {kind:'local',mode:lookup[1]||/contain/i.test(lookup[2]||'')?'text':'names',query:(lookup[3]||'').trim().replace(/^["“](.*)["”]$/u,'$1')}
   if(/^(?:open|access|check|read|look at|reply to|review) (?:my |our |the )?(?:gmail|e-?mails?|inbox|mailbox|calendar|messages)\b/iu.test(t))return {kind:'connect'}
   const pictures=photo(t)
   if(pictures)return pictures
   const deep=/^(?:(?:do |run |conduct |start )?(?:a )?deep research(?: on| into| about| for)?|(?:find|collect|review|compare|search for) (?:([0-9]{1,3}) )?(?:research |academic |scientific |scholarly )?(?:papers|publications|studies|articles|journal articles) (?:about|on|for|related to)|(?:search|check) (?:crossref|openalex) for)[:\s]+(.+)$/iu.exec(t)
   if(deep){
    const query=deep[2].trim(),count=deep[1]?Number(deep[1]):30
    if(count<1||count>60)return {kind:'limit',message:'Choose 1–60 research sources per search.'}
    if(query.length>=2&&subject.test(query)&&!privateWords.test(query)&&!extra.test(query)&&!/\d{6,}/.test(query))return {kind:'research',query,count}
    return null
   }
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
  if(/^(?:send|post|publish|buy|purchase|delete|remove|upload|pay|submit)\b|^(?:settle|pay off|charge|transfer|wire|reimburse)\b.*(?:[$€£]|\b(?:invoice|payment|balance|bill|funds|dollars|account|money)\b)|^(?:read|check|summarize|search|access|manage|reply to|open|check on) (?:my |our |the )?(?:gmail|e?mails?|inbox|calendar|messages|mailbox)\b/iu.test(t))return {kind:'connect'}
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
