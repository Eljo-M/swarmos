// SPDX-License-Identifier: MIT
// Work has no physical pointer or live model pixels. The marks below change
// only on a native observation or a returned result. Elapsed time is measured
// at WebView receipt, independently of the cryptographic file evidence.
'use strict'
;(()=>{
 const digest=x=>typeof x==='string'&&/^[a-f0-9]{64}$/.test(x)
 const rank={waiting:1,working:2,verified:3,failed:3,blocked:3}
 const labels={waiting:'Queued',working:'Started',verified:'Read back',failed:'Failed',blocked:'Blocked'}
 const relative=ms=>ms<1000?'+'+ms+' ms':'+'+(ms/1000).toFixed(1)+' s'
 const trail=events=>events.map(({stage,ms})=>labels[stage]+' '+relative(ms)).join('  /  ')
 function begin(plan,lanes,tools,dependency,show){
  const stamp=stopGeneration,approved=plan.plan_hash,from=performance.now()
  const info=make('div','','waInspector'),title=make('b'),scope=make('span'),track=make('div','','waTrack')
  const timeline=make('div','','waEvents')
  info.id='workFollowing'
  info.setAttribute('role','region')
  info.setAttribute('aria-label','Follow selected task')
  timeline.setAttribute('role','status')
  track.setAttribute('aria-hidden','true')
  info.append(title,scope,track,timeline)
  $('workFollowing')?.remove()
  $('artifactText').before(info)
  let selected=-1,closed=false
  const rows=lanes.map(({job,button},slot)=>{
   const row={job,button,name:(slot+1)+' · '+job.role,tool:tools[job.tool][0],events:[],result:''}
   const mark=make('span','','waMark')
   mark.setAttribute('aria-hidden','true')
   button.prepend(mark)
   button.setAttribute('aria-controls','artifactPanel')
   button.title='Follow this task · Arrow keys switch tasks'
   button.onkeydown=e=>{
    if(e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||!button.isConnected)return
    const next={ArrowLeft:slot-1,ArrowUp:slot-1,ArrowRight:slot+1,ArrowDown:slot+1,Home:0,End:lanes.length-1}[e.key]
    if(!Number.isInteger(next))return
    e.preventDefault()
    if(lanes[next]){show(next);lanes[next].button.focus()}
   }
   return row
  })
  const caption=row=>{
   const name=['report','mail','page','checklist'].includes(row.job.tool)&&typeof plan.model_label==='string'&&plan.model_label
   return row.tool+' · '+dependency(row.job,plan.jobs)+(name?' · '+modelTitle({label:name}):'')
  }
  function draw(){
   if(!info.isConnected)return
   const row=rows[selected],last=row.events.at(-1)
   info.style.setProperty('--agent',getComputedStyle(row.button).getPropertyValue('--agent'))
   title.textContent=(closed?'Task ':'Following ')+row.name
   scope.textContent=caption(row)
   const stage=last?.stage
   track.hidden=closed
   track.dataset.stage=stage||'pending'
   track.textContent=closed?'':stage==='working'?'Working':labels[stage]||'Pending'
   timeline.textContent=closed?row.result:!last?'Waiting for the first update.':'Observed · '+trail(row.events)
   info.classList.toggle('waDone',closed)
   info.classList.toggle('waExternal',row.job.tool==='mcp')
   info.title=closed?'Open Receipt to inspect this run.':'Times are when this app received each update, relative to approval.'
  }
  function select(slot){
   if(!rows[slot])return
   if(selected!==slot){
    // Reuse the panel, not a previous run's horizontal scroll position.
    // Progress for the same selection never moves the reader's viewport.
    const button=rows[slot].button,strip=button.parentElement
    if(strip&&strip.scrollWidth>strip.clientWidth){
     const target=button.getBoundingClientRect(),view=strip.getBoundingClientRect()
     if(target.left<view.left||target.right>view.right)strip.scrollLeft+=target.left-view.left-3
    }
   }
   selected=slot
   rows.forEach(({button},i)=>{button.tabIndex=slot===i?0:-1})
   window.swarmActivity?.selectWork(slot)
   draw()
  }
  function observe(e){
   if(closed||stamp!==stopGeneration||!Number.isInteger(e?.slot))return false
   const row=rows[e.slot]
   if(!row||!digest(approved)||e.plan_hash!==approved||
    typeof e.stage!=='string'||!Object.hasOwn(rank,e.stage)||
    typeof e.message!=='string'||!row.button.isConnected)return false
   const previous=row.events.at(-1)
   if(previous&&rank[e.stage]<=rank[previous.stage])return false
   row.events.push({stage:e.stage,ms:Math.max(0,Math.round(performance.now()-from))})
   row.button.dataset.observed=e.stage
   if(selected===e.slot)draw()
   return true
  }
  function finish(result,receipt){
   if(closed)return
   closed=true
   for(const [i,row] of rows.entries()){
    const found=result?.results.some(item=>item.slot===i)
    row.result=found?(row.job.tool==='mcp'?'Tool response saved · Check the connected app':'File read back'):
     lanes[i].stage==='blocked'?'Blocked':'No confirmed output'
    row.button.title='View this task · Arrow keys switch tasks'
   }
   draw()
   // Store only the read-only summary in this conversation's receipt.
   // Do not capture model text, arguments, output paths, screenshots or callbacks.
   const a=result?.anchor
   if(!receipt||!a||a.v!==1||!receiptFields(a)||!Number.isSafeInteger(a.count)||a.count<1||
    !/^[a-f0-9]{32}$/.test(a.run)||!digest(approved)||result.plan_hash!==approved)return
   const log=make('details','','waHistory')
   log.append(make('summary','Observed activity · '+rows.length+(rows.length===1?' task':' tasks')),
    make('p','This app recorded updates relative to approval. Times and labels are unsigned. The receipt covers the recorded operations.'))
   if(stamp!==stopGeneration)log.append(make('p','Stop was requested. Later progress updates are excluded.'))
   for(const row of rows){
    const item=make('div','','waRecord')
    item.append(make('b',row.name+' · '+row.tool),make('span',dependency(row.job,plan.jobs)),
     make('span',trail(row.events)||'No progress updates captured.'),make('span',row.result))
    log.append(item)
   }
   receipt.append(log)
  }
  return {select,observe,finish}
 }
 window.workActivity={begin,reset(keepHistory){
  $('workFollowing')?.remove()
  if(!keepHistory)for(const log of $('chatProof').querySelectorAll('.waHistory'))log.remove()
 }}
})()
