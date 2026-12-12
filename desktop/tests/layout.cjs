// SPDX-License-Identifier: MIT
// Run with "node desktop/tests/layout.cjs". Requires playwright and Edge
// (or set CHROMIUM to a Chromium executable). No application, file actions,
// network access or model inference. The IPC boundary is a strict stub.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const ui = path.resolve(__dirname, '../ui')
const work = path.resolve(__dirname, '../../work')
fs.mkdirSync(work, {recursive:true})
const scratch = fs.mkdtempSync(path.join(work, 'layout-'))
Object.assign(process.env, {TMP:scratch, TEMP:scratch, TMPDIR:scratch})
const {chromium} = require(require.resolve('playwright', {
  paths:[__dirname,path.dirname(path.dirname(process.execPath))]
}))
const assets = new Map(['index.html','app.js','chat.js','commands.js','app.css','chat.css','replay.js','replay.css','studio.js','studio.css','work.js','work.css','work-activity.js','work-activity.css','training.js','training.css','code-review.js','code-review.css','connections.js','connections.css','endpoints.js','endpoints.css','roles.js','roles.css','replies.js','replies.css','mcp.js','mcp.css','parallel-access.js','parallel-access.css','grid-compare.js','grid-compare.css','arrange.js','arrange.css','access.js','access.css','gallery.js','gallery-replay.js','gallery-replay.css','gallery.css','sources.js','sources.css','local-search.js','local-search.css','web-reader.js','research.js','research-export.js','queue.js','queue.css','parallel-read.js','parallel-read.css','browser-seats.js','browser-seats.css','lab.js','lab.css','lab-replay.js','lab-replay.css','reconcile.js','reconcile.css','activity.js','activity.css','research-export.css','research.css','web-reader.css','intents.js','intent-guard.js','launch.js','launch.css','compute.js','compute.css','skills.js','skills.css'].map(file => [
  'http://swarm.test/'+file, {
    contentType:({'html':'text/html','css':'text/css','js':'application/javascript'})[file.split('.').pop()]+'; charset=utf-8',
    body:fs.readFileSync(path.join(ui,file))
  }
]))
const faults = new Map()
const viewports = [[840,580],[1011,650],[1111,700],[1330,850],[1920,1080]]
async function check(page,width,height,light) {
  const key = width+'x'+height+(light?' light':' dark')
  function verify(ok,msg){
    if (!ok) faults.set(msg,[...(faults.get(msg)||[]),key])
  }
  await page.setViewportSize({width,height})
  await page.goto('http://swarm.test/index.html')
  const $ = id => page.locator('#'+id)
  await page.waitForFunction(()=>!scanning && selected)
  if (await page.evaluate(()=>document.documentElement.classList.contains('light'))!==light){
    await $('theme').click()
    await $('prompt').focus()
  }
  verify(await page.evaluate(()=>document.documentElement.classList.contains('light'))===light,'theme mismatch')
  if(width<800){
    await require('./connections.cjs')(page,verify,width===390)
    await require('./apps.cjs')(page,verify)
    await require('./work.cjs')(page,verify,visibleStudio)
    await require('./studio.cjs')(page,verify,visibleStudio)
    verify((await page.evaluate(()=>window.unexpected)).length===0,'unexpected mobile IPC')
    if(width===390)await require('./mcp.cjs')(page,verify,light)
    if(width===390)await require('./access.cjs')(page,verify,light)
    if(width===390)await require('./gallery.cjs')(page,verify,light)
    return
  }
  async function visibleStudio(id){
    const el=await page.locator('#'+id).boundingBox()
    return el&&el.x>=0&&el.y>=0&&el.x+el.width<=width+1&&el.y+el.height<=height+1
  }
  verify(await page.evaluate(()=>document.activeElement.id==='prompt'),'initial focus missing')
  const visible = id => page.evaluate(id=>{
    const el=document.getElementById(id)
    const {x,y,right,bottom,width,height}=el.getBoundingClientRect()
    return width>0 && height>0 && x>=0 && y>=0 && right<=innerWidth && bottom<=innerHeight &&
      el.contains(document.elementFromPoint(x+width/2,y+height/2))
  },id)
  for(const id of ['prompt','attach','mode','chooseModel','send','recommend','size','sizeValue','hint']){
    verify(await visible(id),'missing or covered '+id)
  }
  verify(await visible('actionsMenu'),'Actions trigger out of view')
  await page.keyboard.press('Control+k')
  verify(await visible('actionSearch') && await page.evaluate(()=>document.activeElement.id==='actionSearch'),'Ctrl+K did not focus search')
  await page.keyboard.press('ArrowDown')
  verify(await $('actionSearch').getAttribute('aria-activedescendant')==='action-1','ArrowDown missed action')
  await page.keyboard.press('ArrowUp')
  verify(await $('actionSearch').getAttribute('aria-activedescendant')==='action-0','ArrowUp missed action')
  await $('actionSearch').fill('nothing matches here')
  await page.keyboard.press('Enter')
  verify(await visible('noActions'),'unmatched action was accepted')
  await page.keyboard.press('Control+o')
  await page.keyboard.press('Control+n')
  await page.keyboard.press('Escape')
  verify(await page.evaluate(()=>!$('commands').open && document.activeElement.id==='prompt' && !window.threadResets),'Escape focus lost or command leaked')
  verify(await page.evaluate(()=>{
    $('prompt').value='keep my text';document.querySelector('[data-prompt]').click()
    const preserved=$('prompt').value.endsWith('keep my text')
    $('prompt').value='';syncChat()
    return preserved
  }),'starter replaced draft')
  await $('prompt').focus()
  await page.keyboard.press('Tab')
  verify(await page.evaluate(()=>document.activeElement.id==='attach' && document.activeElement.matches(':focus-visible') &&
    getComputedStyle(document.activeElement).outlineStyle!=='none'),'keyboard focus ring missing')
  await page.keyboard.press('Enter')
  verify(await page.evaluate(()=>$('csvPreview').open && $('csvPreview').contains(document.activeElement)),'CSV modal focus missing')
  await page.keyboard.press('Escape')
  verify(await page.evaluate(()=>!$('csvPreview').open && document.activeElement.id==='attach'),'CSV Escape focus lost')
  await $('library').click()
  verify(await visible('close'),'model picker close out of view')
  await page.keyboard.press('Escape')
  verify(await page.evaluate(()=>!$('picker').open && document.activeElement.id==='library'),'picker Escape focus lost')
  await $('mode').selectOption('single')
  verify(!await $('sizing').isVisible(),'solo still shows specialist count')
  await $('mode').selectOption('desks')
  verify(await page.evaluate(()=>{
    const initial=selected
    chooseModel({...initial,provider:'Ollama API'})
    const both=['scope','hint','send'].every(id=>/server/i.test(id==='send'?$(id).title:$(id).textContent)&&/WSL.+Windows/.test(id==='send'?$(id).title:$(id).textContent))
    chooseModel(initial)
    return both
  }),'API and WSL destinations missing')
  await $('mode').selectOption('swarm')
  verify((await $('sizeValue').innerText())==='2–4','recommended swarm count mismatch')
  await $('size').focus()
  await page.keyboard.press('End')
  verify(!await $('recommend').isChecked() && await $('sizeValue').textContent()==='4','keyboard specialist count mismatch')
  await page.evaluate(()=>{busy='Thinking';lock()})
  verify(await visible('cancel') && await $('cancel').isEnabled() && await $('hint').innerText()!=='','busy chat lacks Stop or status')
  await page.keyboard.press('Control+k')
  verify(!await $('commands').isVisible(),'palette covers Stop')
  await page.evaluate(()=>{busy='';lock()})
  for(const tab of ['files','seats','log','pc','panels']){
    await page.locator('[data-tab="'+tab+'"]').click()
    verify(await $(tab).isVisible() && await page.evaluate(()=>document.body.dataset.view)===tab,'wrong active tab '+tab)
    const overflow=await page.evaluate(()=>[...document.querySelectorAll('body,header,nav,main,aside,footer')].filter(el=>el.scrollWidth>el.clientWidth+1).map(el=>el.localName))
    verify(!overflow.length,tab+' sideways overflow in '+overflow)
    await page.evaluate(tab=>{
      const spacer=document.createElement('div')
      spacer.style.minHeight='1800px';spacer.id='fixtureSpacer'
      $(tab).append(spacer)
      busy='Thinking';lock()
      document.querySelector('main').scrollTop=1500;$(tab).scrollTop=1500
    },tab)
    verify(await visible('stop'),'Stop inaccessible in '+tab)
    await page.evaluate(()=>{$('fixtureSpacer').remove();busy='';lock()})
    if(tab==='seats'){
      verify(await visible('startDesks') && await visible('startAudit'),'no visible Computers setup actions')
      await $('startDesks').click()
      verify(await $('mode').inputValue()==='desks' && await page.evaluate(()=>document.activeElement.id==='prompt'),'WSL setup did not focus composer')
      await page.locator('[data-tab="seats"]').click()
      await page.evaluate(()=>{makeCard('inventory');makeCard('duplicates')})
      await page.keyboard.press('Control+k')
      await $('actionSearch').fill('focus duplicates')
      await page.keyboard.press('Enter')
      verify(await page.locator('.screen:visible').count()===1 && await page.locator('.screen:visible b').innerText().then(s=>s.includes('Duplicates')),'wrong agent focused')
      await page.keyboard.press('Control+k')
      await $('actionSearch').fill('show all agent')
      await page.keyboard.press('Enter')
      const focus=page.locator('.seatHead button').first()
      await focus.focus()
      await page.keyboard.press('Enter')
      verify(await page.locator('.screen:visible').count()===1 && await focus.innerText()==='Show all','computer focus failed')
      await page.keyboard.press('Enter')
      verify(await page.locator('.screen:visible').count()===2,'computer focus could not be released')
    }
  }
  verify(await $('launchNotes').isDisabled() && await $('launchProject').isDisabled(),'approval enabled before any turn')
  await page.evaluate(()=>{
    tab('chat')
    const turn={
      id:'synthetic',answer:'Example',model:'Offline fixture',prompt:'test',anchor:{count:2,run:'example'},
      agents:Array.from({length:4},(_,i)=>({role:'Specialist '+(i+1),output:'Example text'})),
      analysis:{anchor:{final_hash:'0123456789abcdef'},summary:'Column, Count, Blanks\nValue, 5, 1\n'.repeat(12)}
    }
    $('welcome').hidden=true
    const first={...turn,check:'Counts match <b>source</b>',draft:'Original answer',assignment_note:'Assignments reviewed',
      agents:turn.agents.map((a,i)=>i<2?{role:'Repeated role',output:'Computed '+i,draft:'Original agent text '+i}:a)}
    for(const sample of [first,{...turn,id:'latest',analysis:null}]){
      const node=line('','turn'),status=line('','status')
      const work=line('','contributions')
      node.append(work)
      $('messages').append(node)
      if(sample===first){
        busy='Thinking';activeTurn={node,status,work,requestId:'1'.repeat(32),generation:stopGeneration}
        window.progressFixture({role:'Coordinator',stage:'assigned',text:JSON.stringify(first.agents.map(a=>({role:a.role,task:'Test'})))})
        for(const i of [1,0])window.progressFixture({role:'agent'+(i+1),stage:'done',text:first.agents[i].draft})
        busy='';activeTurn=null
      }
      showTurn(sample,{node,status,work})
    }
    $('messages').querySelector('.replyActions button').focus()
  })
  verify(await page.locator('.answerCheck').count()===1 && await page.locator('.answerCheck').textContent()==='Counts match <b>source</b>','answer check missing, repeated or rendered as markup')
  verify(await page.locator('.originalDraft').count()===3 && await page.locator('.originalDraft[open]').count()===0 &&
    !await page.locator('.turn .body').evaluateAll(nodes=>nodes.some(el=>el.textContent.includes('Original'))),'draft leaked into deliverables or was not collapsed')
  verify(await page.evaluate(()=>{
    const work=document.querySelector('.contributions')
    return work.querySelector('.assignments summary+.assignment')?.textContent==='Assignments reviewed' &&
      [0,1].every(i=>{
        const agent=work.querySelector('[data-agent="agent'+(i+1)+'"]')
        return agent.querySelector('.body').textContent==='Computed '+i && agent.querySelector('pre').textContent==='Original agent text '+i
      })
  }),'repeated roles delivered out of order mapped to wrong drafts')
  await page.keyboard.press('Control+k')
  await $('actionSearch').fill('selected reply csv')
  await page.keyboard.press('Enter')
  verify(await $('panels').isVisible() && !await $('pc').isVisible() && await page.evaluate(()=>hostTurn.id==='synthetic' && !window.hostCalls),'selected reply preview missing or dispatched')
  verify(await visible('replyHeading') && await $('replyHeading').innerText().then(s=>s.includes('test')) && !await $('nativePreview').textContent().then(s=>s.includes('Original')),'selected request missing or preview includes superseded draft')
  await page.waitForFunction(()=>!readingDisplays)
  verify(await $('launchProject').isEnabled(),'project missing after valid preview')
  await page.evaluate(async()=>{
    window.screensForTest.push({id:'DISPLAY2',x:-1440,y:-250,width:1440,height:900,dpi:144,primary:false})
    await refreshDisplays()
  })
  verify(await $('launchProject').isDisabled() && await $('launchNotes').isDisabled() &&
    await page.locator('#calc button').isDisabled(),'multiple displays without an explicit choice')
  verify(await visible('displayMap') && await visible('display'),'display chooser clipped')
  const left=page.locator('#displayMap button').first()
  verify(await left.innerText()==='2','negative display mapped to wrong side')
  await left.focus()
  await page.keyboard.press('Enter')
  verify(await $('display').inputValue()==='DISPLAY2' && await $('launchProject').isEnabled(),'keyboard display choice not applied')
  await $('launchProject').scrollIntoViewIfNeeded()
  await page.evaluate(()=>{busy='Controlling Windows';lock()})
  verify(await visible('stop'),'Stop out of view at report approval')
  verify(await visible('pcResult'),'Windows status out of view at report approval')
  verify(await visible('display'),'display target out of view at report approval')
  verify(await $('display').isDisabled(),'display can change while busy')
  await page.evaluate(()=>{busy='';lock();window.allowedHost='partial'})
  await $('launchProject').click()
  await page.waitForFunction(()=>!busy)
  verify((await page.locator('.savedFile[data-verified=true] b').allTextContents()).join('|')==='Checks.txt|Agent-3.txt',
    'structured slot or unique legacy role misattributed a verified save')
  verify(await page.locator('#hostLog .entry').count()===5 && (await $('hostLog').textContent()).includes('613 ms · #2 Repeated role · save (-55, 110)'),
    'invalid host event accepted or timestamp missing')
  verify(!await $('pcReceipt').isVisible() && !await $('pcOpen').isVisible(),'failure offered a completed run')
  verify(!await $('hostLog').isVisible() && await $('hostDetails').isVisible(),'raw technical details exposed or missing')
  await page.evaluate(()=>{window.allowedHost='success'})
  await $('launchProject').click()
  await page.waitForFunction(()=>!busy)
  verify(await page.locator('.savedFile[data-verified=true]').count()===4,'completed files missing')
  verify(await visible('pcOpen') && await visible('pcReceipt'),'completed evidence links clipped')
  verify(await page.evaluate(()=>window.hostCalls===2 && !window.allowedHost),'approval dispatch count mismatch')
  await page.evaluate(()=>evidence('Another run',{count:1,run:'other'}))
  await $('pcReceipt').click()
  verify(await $('log').isVisible() && await page.evaluate(()=>document.activeElement.closest('details')?.querySelector('pre').textContent.includes('fixture-pc')),'receipt button opened wrong run')
  await require('./replay.cjs')(page,verify,width===840)
  await page.locator('[data-tab="chat"]').click()
  await page.evaluate(()=>{window.failNextTurn=true})
  await $('prompt').fill('Rejected request')
  await $('send').click()
  await page.waitForFunction(()=>!busy&&!window.failNextTurn)
  verify(await page.evaluate(()=>!hostTurn && $('launchProject').disabled && $('launchNotes').disabled && $('selectedReply').hidden && $('prompt').value==='Rejected request'),'failed turn left previous approval active or lost request')
  await $('prompt').fill('')
  await $('newchat').click()
  await page.waitForFunction(()=>!busy && !hostTurn)
  await page.locator('[data-tab="pc"]').click()
  verify(await $('launchNotes').isDisabled() && await $('launchProject').isDisabled(),'stale approvals remain enabled after New chat')
  verify(!/4 editors/.test(await $('launchNotes').textContent()),'stale editor count after New chat')
  verify(!await $('pcOpen').isVisible() && !(await $('hostLog').textContent()) &&
    (await $('pcResult').textContent())!=='Last completed task' && !await $('pcReceipt').isVisible() &&
    await page.locator('.savedFile').count()===0,'stale activity after New chat')
  await require('./connections.cjs')(page,verify,width===840)
  await require('./apps.cjs')(page,verify)
  await require('./work.cjs')(page,verify,visibleStudio)
  await require('./studio.cjs')(page,verify,visibleStudio)
  verify((await page.evaluate(()=>window.unexpected)).length===0,'unexpected IPC')
  if(width===840||width===1330)await require('./mcp.cjs')(page,verify,light)
  if(width===840||width===1330)await require('./access.cjs')(page,verify,light)
  if(width===840||width===1330)await require('./gallery.cjs')(page,verify,light)
}
async function run(){
  const browser=await chromium.launchPersistentContext(path.join(scratch,'profile'),{
    executablePath:process.env.CHROMIUM || (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined),
    headless:true,offline:true,serviceWorkers:'block',reducedMotion:'reduce',
    args:['--disable-background-networking','--disable-component-update','--disable-sync','--no-first-run','--disable-extensions']
  })
  try{
    await browser.route('**/*',r=>assets.has(r.request().url())?r.fulfill(assets.get(r.request().url())):r.abort())
    await browser.addInitScript(()=>{
      window.unexpected=[]
      window.screensForTest=[{id:'DISPLAY1',x:0,y:0,width:1920,height:1040,dpi:96,primary:true}]
      window.threadResets=0
      window.hostCalls=0
      const listeners={}
      window.progressFixture=payload=>listeners['agent-progress']({payload:{request_id:'1'.repeat(32),...payload}})
      window.__TAURI__={event:{listen:async(name,fn)=>{listeners[name]=fn;return ()=>{if(listeners[name]===fn)delete listeners[name]}}},core:{invoke:async(cmd,args)=>{
        if(cmd==='inventory')return [{provider:'Bundled',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',id:'offline',bytes:491400032,parts:1}]
        if(cmd==='compute_info'&&JSON.stringify(args)==='{}')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[],recommend_4b:false}
        if(cmd==='apps'&&window.appFixture)return window.appFixture()
        if(cmd.startsWith('gallery_')&&window.galleryFixture)return window.galleryFixture(cmd,args,payload=>listeners['gallery-step']?.({payload}))
        if((cmd.startsWith('access_')||cmd.startsWith('notepad_'))&&window.accessFixture)return window.accessFixture(cmd,args,payload=>listeners['notepad-step']({payload}))
        if(cmd.startsWith('mcp_')&&window.mcpFixture)return window.mcpFixture(cmd,args)
        if(cmd.startsWith('online_')&&window.onlineFixture)return window.onlineFixture(cmd,args)
        if(cmd.startsWith('office_')&&window.officeFixture)return window.officeFixture(cmd,args,payload=>listeners['office-step']({payload}))
        if(cmd==='office_status')return {excel:'missing',word:'missing'}
        if(cmd==='displays')return structuredClone(window.screensForTest)
        if(cmd==='new_thread'){window.threadResets++;return}
        if(cmd==='windows_replay'&&window.replayFixture)return window.replayFixture(args)
        if(window.workFixture&&(cmd.startsWith('work_')||cmd==='halt'))return window.workFixture(cmd,args,payload=>listeners['work-step']({payload}),payload=>listeners['host-step']({payload}))
        if(window.studioFixture&&['studio_preview','studio_run','studio_review','halt'].includes(cmd))return window.studioFixture(cmd,args,payload=>listeners['studio-step']({payload}),payload=>listeners['host-step']({payload}))
        if(cmd==='converse'&&window.failNextTurn){window.failNextTurn=false;throw Error('Fixture request rejected')}
        if(cmd==='host_action' && window.allowedHost && args.id==='synthetic' && args.project && args.display?.id==='DISPLAY2'){
          const outcome=window.allowedHost
          window.allowedHost=null
          window.hostCalls++
          const saved={slot:1,role:'Repeated role',action:'save',x:-55,y:110,elapsed_ms:613}
          for(const payload of [
            'Specialist 3 · open  (-112, 4)','Specialist 3 · save  (-35, 300)',
            'Repeated role · save  (-55, 110)',
            {...saved,action:'check',elapsed_ms:515},saved,
            {...saved,slot:3},{...saved,slot:0,role:'Specialist 4'},
            {...saved,slot:0,elapsed_ms:-1},{...saved,slot:'0'},{...saved,slot:0,y:null},null
          ]){
            listeners['host-step']({payload})
          }
          if(outcome==='partial')throw Error('Fixture stopped after one verified file')
          return {message:'Last completed task',anchor:{count:9,run:'fixture-pc'},folder:'test-folder'}
        }
        window.unexpected.push(cmd)
        throw Error('Unexpected IPC '+cmd)
      }}}
    })
    const page=browser.pages()[0]
    page.setDefaultTimeout(3500)
    const errors=[]
    page.on('pageerror',e=>errors.push(String(e)))
    for(const [width,height] of [...viewports,[390,844],[768,1024]])for(const light of [false,true])await check(page,width,height,light)
    assert.deepEqual(errors,[])
    for(const [issue,keys] of faults)console.error(issue+' — '+keys.join(', '))
    assert.equal(faults.size,0,'layout and interaction regressions')
    console.log('14 offline viewport/theme cases passed, including 4 mobile Studio, 6 MCP, 6 Windows picker and 6 gallery cases')
  }finally{await browser.close()}
}
run().catch(err=>{console.error(err);process.exitCode=1}).finally(()=>{
  if(path.dirname(scratch)===work && path.basename(scratch).startsWith('layout-'))
    fs.rmSync(scratch,{recursive:true,force:true,maxRetries:3})
})
