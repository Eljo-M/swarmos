// SPDX-License-Identifier: MIT
// Invoke with node desktop/tests/layout.cjs. Fixtures test the
// read-only IPC boundary and rendering only. Rust validates real signatures.
module.exports=async function checkReplay(page,verify,extended){
  verify(await page.locator('.openReplay').count()===1,'missing or duplicate Windows replay launcher')
  verify(await page.locator('link[href="replay.css"]').count()===1,'replay stylesheet unavailable')
  await page.evaluate(()=>{
    const methods=CanvasRenderingContext2D.prototype
    for(const name of ['strokeRect','moveTo','closePath','fillText']){
      const original=methods[name]
      methods[name]=function(...args){
        if(this.canvas.closest('.replayDialog')){
          if(name==='strokeRect')window.observedMap={tips:[],labels:[],area:args}
          if(name==='moveTo')window.tip=args
          if(name==='closePath')window.observedMap.tips.push(window.tip)
          if(name==='fillText')window.observedMap.labels.push(args[0])
        }
        return original.apply(this,args)
      }
    }
    window.replayFixture=async args=>{
      if(args.run!=='fixture-pc')throw Error('Wrong receipt')
      window.replayReads=(window.replayReads||0)+1
      const display={id:'DISPLAY2',x:-1600,y:-150,width:1600,height:900,primary:false,dpi:192}
      const events=[
        [0,'open',5,-1600,-150],[1,'open',5,-1,749],[1,'check',40,-45,63],
        [0,'row',75,-1240,47],[0,'row',100,-1240,57],[0,'sort',130,-1240,90],
        [0,'save',300,-1100,708],[1,'save',300,-112,713]
      ].map(([slot,action,elapsed_ms,x,y])=>({slot,action,elapsed_ms,x,y,role:'Reviewer',readback_hash:'a'.repeat(64)}))
      if(window.replayMode==='invalid')events[0].x=-1601
      if(window.replayMode==='instant'){
        for(const [i,e] of events.entries()){
          e.elapsed_ms=0;e.slot=i%4;e.action=i<4?'open':'save'
          e.x=-1500+(i%2)*960;e.y=-100+(e.slot>1?550:0)
        }
      }
      if(window.replayMode==='rejected')throw Error('Invalid chain')
      if(window.replayMode==='delayed')await new Promise(r=>{window.releaseRead=r})
      if(window.replayMode==='work'){
        for(let i=2;i<6;i++)events[i].action='insert'
        return {version:1,mode:'work',display,events}
      }
      return {version:1,mode:'project',display,events}
    }
  })
  const launch=page.locator('#chatProof details[open] .openReplay')
  const modal=page.locator('.replayDialog')
  const control=name=>modal.getByRole('button',{name,exact:true})
  const event=()=>modal.locator('.replayFocus').innerText()
  const dismiss=async()=>{
    await page.keyboard.press('Escape')
    await modal.waitFor({state:'detached'})
    verify(await launch.evaluate(el=>el===document.activeElement),'replay close lost receipt focus')
  }
  await launch.focus()
  await page.keyboard.press('Enter')
  await modal.locator('canvas').waitFor()
  verify(await modal.evaluate(el=>{
    const bottom=el.querySelector('.replayControls').getBoundingClientRect().bottom
    return el.scrollWidth<=el.clientWidth+1&&bottom<=el.getBoundingClientRect().bottom
  }),'replay control clipping')
  verify(await modal.locator('.replayTrack').count()===2&&await modal.locator('.replayTrack i').count()===8,'merged roles or invented operation')
  verify(await modal.locator('.replayTrack .readback').count()===2&&await modal.locator('.clickPoint').count()===0,'readback counted as click')
  verify((await event()).includes('Before first'),'fabricated initial position')
  verify(await page.evaluate(()=>window.observedMap.tips.length===0),'cursor drawn before first event')
  await control('Next').click()
  verify((await event()).includes('#1 Reviewer')&&(await event()).includes('(-1600, -150)'),'negative work area point shifted')
  await control('Next').click()
  verify((await event()).includes('#2 Reviewer')&&(await event()).includes('(-1, 749)'),'tied event skipped')
  verify(await page.evaluate(()=>{
    const {tips,area:[x,y,w,h]}=window.observedMap
    return tips.length===2&&tips[0][0]===x&&tips[0][1]===y&&
      Math.abs(tips[1][0]-x-w*1599/1600)<.01&&Math.abs(tips[1][1]-y-h*899/900)<.01
  }),'operation targets do not match recorded work area')
  await modal.locator('input[type=range]').focus()
  await page.keyboard.press('End')
  verify((await event()).includes('8 / 8'),'seek End missed tied final event')
  await control('Previous').click()
  verify((await event()).includes('7 / 8'),'reverse step skipped tie')
  await modal.locator('summary').click()
  await modal.locator('.replayRows button').nth(2).click()
  verify((await event()).includes('3 / 8')&&await modal.locator('.replayRows [aria-current=step]').count()===1,'log selection lost')
  await modal.locator('select').selectOption('3')
  await control('Play').click()
  await control('Restart').waitFor()
  verify((await event()).includes('8 / 8'),'playback failed to reach last observation')
  await dismiss()
  if(extended){
    for(const mode of ['invalid','rejected','instant','work','delayed']){
      await page.evaluate(mode=>window.replayMode=mode,mode)
      await launch.click()
      if(mode==='instant'){
        await modal.locator('canvas').waitFor()
        await control('Next').click()
        verify((await event()).includes('2 / 8'),'zero-duration observations lost')
        await control('Next').click();await control('Next').click()
        verify(await page.evaluate(async()=>{
          const saved=JSON.stringify(window.observedMap)
          await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))
          const {tips,labels}=window.observedMap
          return JSON.stringify(window.observedMap)===saved && new Set(tips.map(String)).size===4 && new Set(labels).size===4
        }),'paused targets drifted or four simultaneous labels missing')
      }else if(mode==='work'){
        await modal.locator('canvas').waitFor()
        verify(await modal.locator('.replayInfo b').innerText()==='SwarmOS work panels','panel replay mislabelled')
      }else if(mode==='delayed'){
        await page.waitForFunction(()=>!!window.releaseRead)
      }else{
        await modal.getByText(/Unable to verify/).waitFor()
        verify(!await modal.locator('canvas').count(),'failed verification retained replay')
      }
      await dismiss()
    }
    await page.evaluate(()=>window.releaseRead())
    verify(await page.evaluate(()=>window.replayReads===6&&!document.querySelector('.replayDialog')),'stale replay reused earlier verification')
  }
}
