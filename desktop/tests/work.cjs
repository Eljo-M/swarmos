// SPDX-License-Identifier: MIT
// Front-end integration against strict offline fixtures. Run via layout.cjs.
module.exports=async function workTests(page,verify,visible){
 const $=id=>page.locator('#'+id)
 const byTab=name=>page.locator('[data-tab="'+name+'"]')
 const lanes=page.locator('#workJobs .workJob')
 const role=i=>lanes.nth(i).locator('input')
 const tool=i=>lanes.nth(i).locator('select').first()
 const need=i=>lanes.nth(i).locator('.laneAfter')
 const task=i=>lanes.nth(i).locator('textarea')
 const press=async id=>$(id).click()
 const idle=()=>page.waitForFunction(()=>!busy)
 await page.evaluate(()=>{
  window.workCalls=[]
  window.planFails=true
  window.workFixture=async(cmd,args,step,host)=>{
   window.workCalls.push([cmd,structuredClone(args)])
   if(cmd==='work_plan'&&window.planFails)throw Error('Planner unavailable')
   if(cmd==='work_clear_source')return
   if(cmd==='work_source'&&window.cancelPicker)return null
   if(cmd==='work_plan')return {
    jobs:[{role:'Writer',task:'Write announcement',tool:'report',after:null},
      {role:'Editor',task:'Prepare draft',tool:'mail',after:0},
      {role:'Auditor',task:'List review checks',tool:'checklist',after:null}],
    anchor:{run:'fixture-plan',count:1},note:'Review proposed assignments.'
   }
   if(cmd==='work_source')return {name:'source.md',lines:2,words:3,bytes:18,excerpt:'<b>Local text</b>',digest:'b'.repeat(64),plan_hash:'d'.repeat(64)}
   if(cmd==='work_preview'){
    const {jobs,find,replace}=args
    const change=jobs.some(j=>j.tool==='edit')?{line:2,unified:'-'+find+'\n+'+replace}:null
    return window.workPending={plan_hash:'a'.repeat(64),folder:'C:\\Example\\Workspaces\\work-1',
     files:jobs.map((j,i)=>String(i+1)+'-'+j.tool+'.txt'),jobs,model_label:'Fixture',note:'Create a folder.',change}
   }
   if(cmd==='work_run'){
    const p=window.workPending
    window.workPending=null
    if(!p||args.approval!==p.plan_hash||Object.keys(args).length!==1)throw Error('Invalid approval')
    const results=p.jobs.map(({role,tool},slot)=>({slot,role,tool,file:p.files[slot],text:'<b>Product '+slot+'</b>',hash:'f'.repeat(64)}))
    const anchor={count:6,v:1,run:'1'.repeat(32),nonce:'2'.repeat(64),public_key:'3'.repeat(64),final_hash:'4'.repeat(64)},folder=p.folder,plan_hash=p.plan_hash
    step({plan_hash,slot:0,stage:'verified',message:'First file verified'})
    step({plan_hash,slot:1,stage:'working',message:'Writing the second file'})
    if(window.pauseWorkFixture)return new Promise(resolve=>{
     window.stopFixture=()=>{
      step({plan_hash,slot:1,stage:'failed',message:'Stopped'})
      step({plan_hash,slot:2,stage:'blocked',message:'Dependency unavailable'})
      resolve({complete:false,folder,anchor,plan_hash,results:results.slice(0,1),issues:[{slot:1,message:'Stopped'}],message:'Partial files on disk.'})
     }
    })
    return {complete:true,folder,anchor,plan_hash,results:results.reverse(),issues:[],message:'All files verified.'}
   }
   if(cmd==='halt'){window.stopFixture();return}
   if(cmd==='work_review'){
    host({slot:0,role:'Writer',action:'save',x:10,y:11,elapsed_ms:260})
    return {anchor:{count:9,run:'fixture-work-review'},review_anchor:{count:2,run:'manual-edit'},
      folder:'windows-fixture-work-review',message:'Review copies verified'}
   }
   throw Error('Unexpected work operation')
  }
  window.screensForTest=[window.screensForTest[0]]
  tab('chat')
  $('recommend').checked=false;$('size').value='3';$('mode').value='swarm';sizing()
 })
 verify(!await $('openStudio').isVisible()&&await byTab('studio').count()===0,'project example in primary navigation')
 await $('prompt').fill('Prepare a launch package')
 await press('planWork')
 await idle()
 verify(await $('workGoal').inputValue()==='Prepare a launch package'&&await $('workPlan').innerText()==='Retry planning'&&
   await page.evaluate(()=>window.workCalls.length===1&&document.activeElement.id==='workPlan'),'failed proposal lost goal or cannot retry via keyboard')
 await page.evaluate(()=>window.planFails=false)
 await page.keyboard.press('Enter')
 await idle()
 verify(await lanes.count()===3 && await page.evaluate(()=>window.workCalls.length===2&&
   JSON.stringify(window.workCalls[1])===JSON.stringify(window.workCalls[0])&&
   JSON.stringify(window.workCalls[0])===JSON.stringify(['work_plan',{goal:'Prepare a launch package',model:'offline',count:3}])),
  'wrong planner input, count or unexpected execution')
 verify(!await $('notice').isVisible()&&(await lanes.nth(1).innerText()).includes('receives draft'),'stale failure or unclear model dependency')
 if([840,1330].includes(page.viewportSize().width))verify(await page.evaluate(()=>{
  const area=$('workEditor').getBoundingClientRect(),jobs=$('workJobs').getBoundingClientRect()
  return jobs.top>=area.top&&jobs.bottom<=area.bottom+1
 }),'three-agent plan extends below laptop viewport')
 await page.evaluate(()=>window.planFails=true)
 page.once('dialog',dialog=>dialog.accept())
 await press('workPlan');await idle()
 verify(await lanes.count()===3&&await task(0).inputValue()==='Write announcement'&&await $('workPlan').innerText()==='Retry planning','failed replan replaced tasks')
 verify(await page.evaluate(()=>['work','workEditor','workJobs'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)),'work editor horizontal overflow')
 verify(await visible('workPreview'),'review plan inaccessible')
 verify(await lanes.nth(1).getByRole('button',{name:'Move up task 2'}).isDisabled(),'dependency moved before parent')
 await lanes.nth(2).getByRole('button',{name:'Move up task 3'}).click()
 verify(await role(1).inputValue()==='Auditor'&&await need(2).inputValue()==='0','reorder changed predecessor')
 await need(2).selectOption('1')
 for(let i=3;i<6;i++)await press('addJob')
 verify(await $('addJob').isDisabled()&&await lanes.count()===6,'six-task cap ignored')
 for(let i=6;i>3;i--)await lanes.last().getByRole('button',{name:'Remove task '+i}).click()
 await press('workPreview')
 verify(await $('workConfirm').isVisible() && await page.evaluate(()=>window.workCalls.length===4),'preview skipped approval')
 await page.keyboard.press('Escape')
 verify(!await $('workConfirm').isVisible(),'approval dialog escaped incorrectly')
 await task(0).fill('Write a revised announcement')
 await page.evaluate(()=>window.pauseWorkFixture=true)
 await press('workPreview');await press('workRun')
 await page.waitForFunction(()=>!!window.stopFixture)
 verify(await visible('stop')&&await page.locator('.laneProgress[data-stage=working]').count()===1,'work lacks live Stop or progress')
 await page.keyboard.press('Escape')
 await idle()
 verify(await $('workReceipt').isVisible()&&!await $('reviewWork').isVisible()&&
   await page.locator('.laneProgress[data-stage=blocked]').count()===1&&
   await $('artifactText').textContent()==='<b>Product 0</b>','stopped work lost partial file or allowed review')
 await press('workEdit')
 await page.evaluate(()=>window.pauseWorkFixture=false)
 await press('workPreview');await press('workRun')
 await idle()
 verify(await page.locator('.laneProgress[data-stage=verified]').count()===3,'completion count inaccurate')
 verify((await $('artifactStatus').innerText()).includes('File integrity checked')&&
  (await $('artifactStatus').innerText()).includes('Draft · Check content'),'draft content confused with file integrity')
 await page.locator('.laneProgress').last().click()
 verify(await $('artifactText').textContent()==='<b>Product 2</b>'&&!await page.locator('#artifactText b').count(),'artifact ordering or HTML handling failed')
 await press('openWorkOffice')
 verify(await $('officeSource').inputValue()==='work'&&await $('officeProduct').inputValue()==='2'&&
   await $('pc').isVisible()&&!await $('panels').isVisible(),'selected Work file not preserved for Office')
 await byTab('work').click()
 await press('reviewWork')
 verify((await $('reviewWorkFiles').innerText()).includes('Reviewed-2.txt')&&
  (await $('reviewWorkScope').innerText()).includes('No email is sent'),'review omitted manual change scope')
 await page.waitForFunction(()=>!readingDisplays)
 if(await $('display').isEnabled())await $('display').selectOption('DISPLAY1')
 verify(await page.evaluate(()=>!window.workCalls.some(([cmd])=>cmd==='work_review')),'implicit Windows grant')
 await press('approveWorkReview');await idle()
 verify(await $('editReceipt').isVisible()&&await page.evaluate(()=>{
  const record=Array.from($('chatProof').children).find(d=>d.textContent.includes('manual-edit'))
  return record?.textContent.includes('My edits')&&!record.querySelector('.openReplay')
 }),'manual edits lacked separate receipt or acquired a replay')
 verify(await page.evaluate(()=>window.workCalls.at(-1)[1].run==='1'.repeat(32)&&window.workCalls.at(-1)[1].display.id==='DISPLAY1'),'unbound Windows review')
 await press('backWork');await press('workEdit')
 await tool(1).selectOption('table')
 verify((await lanes.nth(2).innerText()).includes('receives numeric TSV'),'missing linked table disclosure')
 await page.evaluate(()=>chooseModel(null))
 await tool(0).selectOption('inspect');await tool(1).selectOption('edit');await tool(2).selectOption('table')
 verify((await lanes.nth(2).innerText()).includes('ordering only'),'local dependency labelled as data transfer')
 await press('workPreview')
 verify(!await $('workConfirm').isVisible(),'missing source passed review')
 await press('workSource')
 await $('workFind').fill('old');await $('workReplace').fill('replacement')
 await press('workPreview')
 verify(!await $('workConfirm').isVisible(),'unreviewed table accepted')
 await page.evaluate(()=>window.setWorkFigures('Two reviewed rows'))
 await press('workPreview')
 verify(await $('workConfirm').isVisible() && await page.locator('.changePreview').textContent()==='-old\n+replacement'&&
   await page.evaluate(()=>window.workCalls.at(-1)[1].model===''&&!JSON.stringify(window.workCalls.at(-1)).includes('Local text')),'manual local preview leaked source or omitted diff')
 await press('reviseWork')
 await page.evaluate(()=>window.cancelPicker=true)
 await press('workSource');await idle()
 verify(await $('workFind').inputValue()==='old'&&await $('workClearSource').isVisible(),'cancelled picker lost previous source')
 await press('workClearSource');await idle()
 verify(await page.evaluate(()=>window.workCalls.at(-1)[0]==='work_clear_source'&&
   ['workFind','workReplace'].every(id=>!$(id).value)&&!$('sourceExcerpt').textContent&&$('sourceDetails').hidden),'source removal left stale state')
 await press('workPreview')
 verify(!await $('workConfirm').isVisible(),'cleared source accepted')
 await page.evaluate(()=>{delete window.workFixture})
}
