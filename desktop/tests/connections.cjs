// SPDX-License-Identifier: MIT
// Use synthetic IDs and typed IPC fixtures, never a key, account or installed app.
module.exports=async function connectionTests(page,verify,extended){
 const $=id=>page.locator('#'+id)
 const click=id=>$(id).click()
 const tab=name=>page.locator('[data-tab="'+name+'"]').click()
 const idle=()=>page.waitForFunction(()=>!busy&&!readingDisplays)
 const checked=()=>page.waitForFunction(()=>!$('officeRefresh').disabled&&!busy&&!readingDisplays)
 await page.evaluate(()=>{
  tab('chat')
  window.screensForTest=[window.screensForTest.find(d=>d.id==='DISPLAY1')]
  window.onlineCalls=[]
  window.onlineFixture=async(cmd,args)=>{
   window.onlineCalls.push([cmd,args?.provider,!!args?.key,!!args?.save,!!args?.useSaved])
   if(cmd==='online_saved')return ['Gemini']
   if(cmd==='online_forget'||cmd==='online_lock')return
   if(cmd==='online_models')return ['text-model','other-model']
   if(cmd==='online_connect'&&args.model==='unavailable')throw Error('Never display this raw error')
   if(cmd==='online_connect')return {id:'sample-'+args.provider,provider:args.provider,label:args.model,bytes:0,parts:1}
   throw Error('Unexpected operation')
  }
  window.officeCalls=[]
  window.officeFixture=async(cmd,args,progress)=>{
   if(cmd==='office_status')return {excel:'ready',word:window.wordOpen?'running':'ready'}
   window.officeCalls.push([cmd,structuredClone(args)])
   if(cmd==='office_preview'){
    const {display,live,excel,word,brief,chat,run}=args.request
    return {approval:'b'.repeat(64),display,live,folder:'C:\\Example\\Windows',
     files:[excel&&'Table.xlsx',word&&'Brief.docx'].filter(Boolean),
     table:excel?'Amount\t10.00':null,brief:word?(chat?'From selected reply':run?'From work':brief):null,
     expires_utc_ms:Date.now()+(window.expired?-1:60000)}
   }
   if(cmd==='office_run'){
    if(args.approval!=='b'.repeat(64)||Object.keys(args).length!==1)throw Error('Approval mismatch')
    progress({slot:0,app:'Excel',stage:'open',elapsed_ms:5})
    progress({slot:1,app:'Word',stage:'populate',elapsed_ms:9,x:-35,y:321})
    progress({slot:1,app:'Word',stage:'save',elapsed_ms:-1})
    progress({slot:1,app:'Arbitrary',stage:'save',elapsed_ms:99})
    return {anchor:{count:7,run:'native-office'},folder:'windows-native-office',message:'Checked both files.'}
   }
   throw Error('Unexpected Office call')
  }
 })
 await tab('panels')
 await idle()
 verify(await $('notesWorkspace').isVisible()&&!await $('calc').isVisible()&&
   await page.evaluate(()=>$('pcActivity').parentNode===$('panels')),'desktop panel route mixed with installed apps')
 await tab('pc');await checked()
 if(await $('display').isEnabled())await $('display').selectOption('DISPLAY1')
 verify(await $('calc').isVisible()&&!await $('notesWorkspace').isVisible()&&
   await page.evaluate(()=>$('pcActivity').parentNode===$('pc')&&!$('pc').querySelector('#csvProject,#reviewStudioCard,#reviewWorkCard')),'Use this PC contains SwarmOS windows')
 await $('officeWord').check();await $('officeExcel').check()
 await $('officeBrief').fill('Project figures\n<b>plain text</b>')
 verify(await $('previewOffice').isDisabled(),'missing CSV accepted')
 await page.evaluate(()=>window.setWorkFigures('Aggregate 10.00'))
 await click('officeBackground')
 verify(await $('officeBackground').getAttribute('aria-pressed')==='true','background mode inactive')
 await click('previewOffice');await idle()
 verify(await $('officeConfirm').isVisible()&&await page.evaluate(()=>
    window.officeCalls.length===1&&!$('officePlan').innerHTML.includes('<b>plain text')&&
    $('officePlan').textContent.includes('<b>plain text</b>')&&$('officePlan').textContent.includes('10.00')&&
    window.officeCalls[0][1].request.display.id==='DISPLAY1'&&window.officeCalls[0][1].request.live===false&&
    ['office','officeConfirm','pc'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)),'Office preview scope, HTML, display or overflow')
 await page.keyboard.press('Escape')
 verify(!await $('officeConfirm').isVisible()&&await page.evaluate(()=>window.officeCalls.length===1),'Office cancel executed')
 await click('previewOffice');await click('approveOffice');await checked()
 verify(await $('pcReceipt').isVisible()&&await $('pcOpen').isVisible()&&
   await page.evaluate(()=>window.officeCalls.length===3&&window.officeCalls.at(-1)[0]==='office_run'&&
    $('hostLog').children.length===2&&$('runOutputs').querySelectorAll('[data-verified=true]').length===2),
    'Office output, progress or receipt wrong')
 await click('pcReceipt')
 verify(await page.evaluate(()=>!!document.activeElement.closest('details')?.textContent.includes('native-office')&&
   !document.activeElement.closest('details')?.querySelector('.openReplay')),'Office presented as panel replay')
 if(extended){
  await page.evaluate(()=>{
    const reply={id:'checked-reply',prompt:'Synthetic',answer:'From selected reply',agents:[],analysis:{summary:'10.00'}}
    prepareHost(reply);window.openOffice('chat')
  })
  await checked()
  await click('previewOffice')
  verify(await page.evaluate(()=>{
    const r=window.officeCalls.at(-1)[1].request
    return r.chat==='checked-reply'&&r.run===null&&r.brief===''&&r.slot===null
  }),'chat preview substituted untrusted text or wrong reply')
  await page.evaluate(()=>window.screensForTest[0].width-=1)
  await click('approveOffice');await idle()
  verify(await page.evaluate(()=>window.officeCalls.at(-1)[0]==='office_preview'),'Office opened on changed display')
  await $('display').selectOption('DISPLAY1')
  await page.evaluate(()=>window.expired=true)
  await click('previewOffice');await idle()
  verify(!await $('officeConfirm').isVisible(),'expired approval presented')
  await page.evaluate(()=>{window.expired=false;window.wordOpen=true})
  await click('officeRefresh');await checked()
  verify(await $('officeWord').isDisabled()&&!await $('officeWord').isChecked(),'busy Office app stayed selected')
 }
 await page.evaluate(()=>{clearHost();window.setWorkFigures('');tab('chat');notice('')})
 await click('library');await click('showOnline')
 await $('onlineKey').fill('fixture-string')
 await $('rememberKey').check()
 await click('fetchModels')
 verify(await $('onlineKey').inputValue()===''&&await page.locator('#availableModels option').count()===2&&
  await page.evaluate(()=>window.onlineCalls.at(-1)[3]===true&&!JSON.stringify(localStorage).includes('fixture-string')),'credential stayed visible or model list was not explicit')
 await $('onlineId').fill('unavailable')
 await click('connectOnline')
 verify(!(await $('onlineStatus').textContent()).includes('raw error'),'raw backend error displayed')
 await $('onlineId').fill('text-model');await click('connectOnline')
 verify(await page.evaluate(()=>selected.provider==='OpenAI'&&$('hint').textContent.includes('Cloud')&&
  !$('picker').open&&window.onlineCalls.at(-1)[2]===false),'session reuse did not select cloud model')
 await click('library')
 await $('onlineProvider').selectOption('Gemini')
 verify(await $('useSaved').isChecked()&&await $('onlineKey').isDisabled(),'saved key unavailable')
 await $('onlineId').fill('gemini-model')
 await click('connectOnline')
 verify(await page.evaluate(()=>selected.provider==='Gemini'&&window.onlineCalls.at(-1)[4]===true),'saved credential was not scoped')
 await click('library')
 page.once('dialog',dialog=>dialog.accept())
 await click('forgetKey')
 verify(await page.evaluate(()=>!selected&&!catalog.has('sample-Gemini')&&catalog.has('sample-OpenAI')),'forget selected another model or retained forgotten key')
 await click('lockOnline')
 verify(await page.evaluate(()=>![...catalog.values()].some(onlineModel)&&window.onlineCalls.at(-1)[0]==='online_lock'),'lock retained cloud routes')
 await click('showLocal');await page.locator('#choices button').first().click()
 await page.evaluate(()=>{delete window.onlineFixture;delete window.officeFixture})
}
