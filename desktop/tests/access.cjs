// SPDX-License-Identifier: MIT
// No windows, files or external endpoints. Strict synthetic IPC via layout.cjs.
module.exports=async function accessTests(page,verify,light){
 const $=id=>page.locator('#'+id)
 const click=async id=>{await $(id).click();await idle()}
 const idle=()=>page.waitForFunction(()=>!busy&&!readingDisplays)
 const inspect=async()=>{await page.locator('#accessWindows button').first().click();await idle()}
 const control=async()=>page.locator('#accessControls button').first().click()
 const fits=()=>page.evaluate(()=>['access','pc','accessConfirm','accessControls','notepad'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1))
 await page.reload()
 await page.waitForFunction(()=>!scanning&&selected)
 if(await page.evaluate(()=>document.documentElement.classList.contains('light'))!==light)await $('theme').click()
 await page.evaluate(()=>{
  window.nativeCalls=[];window.accessFault='';window.nativeOutcome='unknown'
  const anchor={run:'fixture-win',count:2},title='<i>Window</i> '+ 'x'.repeat(136)
  const windows=[{id:'a1',app:'Fixture desk',title},{id:'b1',app:'Other',title:''}]
  const controls=[{id:'c2',label:'Expand <b>options</b>',role:'Group',state:'Closed',actions:['expand'],x:141,y:48},
   {id:'c3',label:'Subject',role:'Input',state:'Ready',actions:['write'],x:212,y:67},
   {id:'c4',label:'Never offer',role:'System',state:'Unsafe',actions:['unsupported'],x:60,y:10}]
  const approval='f'.repeat(64)
  window.accessFixture=(cmd,args,progress)=>{
   nativeCalls.push([cmd,structuredClone(args)])
   const expires_utc_ms=Date.now()+(accessFault==='expired'?-1:90000)
   if(cmd==='access_list')return {windows:accessFault==='editors'?[
    {id:'a',app:'Notepad',title:'First '+ 'W'.repeat(80)},
    {id:'b',app:'Notepad++',title:'Second 中文'}]:windows,anchor}
   if(cmd==='access_inspect')return {window:windows.find(w=>w.id===args.target),controls,anchor}
   if(cmd==='access_preview'){
    const selected=controls.find(c=>c.id===args.control)
    window.markerRequest=args.marker===true
    return {window:windows[accessFault==='wrongWindow'?1:0],control:accessFault==='wrongControl'?controls[0]:selected,
     marker:accessFault==='wrongMarker'?!markerRequest:markerRequest,
     action:args.action,text:accessFault==='wrongText'?'Changed':args.text,approval,expires_utc_ms}
   }
   if(cmd==='notepad_status')return {notepad:window.noteReady||'ready'}
   if(cmd==='notepad_preview')return {approval,display:args.request.display,text:args.request.text,filename:'Swarm-fixture.txt',
    folder:'C:/Fixture/Draft',snapshot:'Verified.txt',expires_utc_ms}
   if((cmd==='access_run'||cmd==='notepad_run')&&args.approval===approval&&Object.keys(args).length===1){
    if(cmd==='access_run'&&window.markerRequest){
     const digest='a'.repeat(64)
     const proof={v:1,count:5,run:'b'.repeat(32),nonce:digest,final_hash:digest,public_key:digest}
     const marker=accessFault==='covered'?{state:'covered',elapsed_ms:0}:
      {state:'painted',x:accessFault==='wrongPoint'?211:212,y:67,elapsed_ms:387}
     return {anchor:proof,status:'verified',message:'Readback verified.',marker}
    }
    if(cmd==='access_run')return {anchor,status:nativeOutcome,message:'Check the application'}
    const event={app:'Notepad',slot:0,stage:'populate',elapsed_ms:71,x:-52,y:220}
    for(const payload of [event,{...event,slot:1},{...event,elapsed_ms:2},{...event,stage:'unexpected'}])progress(payload)
    return {anchor,folder:'windows-fixture',snapshot:'Verified.txt',saved:false,message:'Draft remains unsaved.'}
   }
   throw Error('Unexpected Windows request')
  }
  window.openAccess({query:'Fixture',action:'expand'})
 })
 await idle()
 verify(await page.evaluate(()=>current==='pc'&&!nativeCalls.length&&$('accessQuery').value==='Fixture'),
  'chat routing implicitly listed windows')
 await click('findWindows')
 verify(await fits()&&await page.evaluate(()=>nativeCalls[0][1].display.id==='DISPLAY1'&&
  $('accessWindows').children.length===1&&!$('accessWindows').querySelector('i')),'wrong display or window list rendered markup')
 await inspect()
 verify(await fits()&&await page.evaluate(()=>nativeCalls[1][1].target==='a1'&&$('accessControls').children.length===1&&
  $('accessControls').textContent.includes('<b>options</b>')&&!$('accessControls').querySelector('b b')),'intent filtering or safe inspection failed')
 await control();await click('accessPreview')
 verify(await $('accessConfirm').isVisible()&&await fits()&&await page.evaluate(()=>
  JSON.stringify(nativeCalls.at(-1)[1])===JSON.stringify({control:'c2',action:'expand',text:''})&&
  !nativeCalls.some(([c])=>c==='access_run')&&$('accessPlan').textContent.includes('Fixture desk')),
  'preview scope, display or action incorrect')
 await page.keyboard.press('Escape')
 verify(!await $('accessConfirm').isVisible()&&await $('approveAccess').isDisabled(),'cancelled native action reused')
 await $('accessIntent').fill('')
 verify(await page.locator('#accessControls button').count()===2&&!await $('accessSelection').isVisible(),
  'unavailable action exposed or stale selection retained')
 await $('accessIntent').fill('Subject');await control()
 await $('accessText').fill('123456')
 verify(await $('accessPreview').isDisabled(),'numeric code accepted')
 await $('accessText').fill('Updated subject')
 for(const error of ['wrongWindow','wrongControl','expired','wrongText','wrongMarker']){
  await page.evaluate(v=>{window.accessFault=v},error)
  await click('accessPreview')
  verify(!await $('accessConfirm').isVisible()&&await $('approveAccess').isDisabled(),'accepted stale Windows scope '+error)
 }
 await page.evaluate(()=>window.accessFault='')
 await click('accessPreview')
 await page.evaluate(()=>window.screensForTest[0].width-=20)
 await click('approveAccess')
 verify(await page.evaluate(()=>!nativeCalls.some(([cmd])=>cmd==='access_run')&&$('accessInspection').hidden),
  'window survived a monitor change')
 await $('display').selectOption('DISPLAY1')
 await click('findWindows');await inspect();await control()
 await $('accessText').fill('Project status');await click('accessPreview');await click('approveAccess')
 verify(await page.evaluate(()=>nativeCalls.filter(([cmd])=>cmd==='access_run').length===1&&
  $('pcResult').textContent.includes('Unconfirmed')&&!$('pcReceipt').hidden&&$('pcOpen').hidden&&$('accessInspection').hidden),
  'uncertain Windows action claimed success or remained actionable')
 for(const [fault,feedback] of [['','Marker painted (212, 67) · 387 ms'],['covered','marker area unavailable'],['wrongPoint','Unconfirmed']]){
  await page.evaluate(f=>{window.accessFault=f},fault)
  await click('findWindows');await inspect();await $('accessIntent').fill('Subject');await control()
  verify(!await $('accessMarker').isChecked(),'marker selection unexpectedly persisted')
  await $('accessText').fill('Synthetic status')
  await $('accessMarker').check()
  await click('accessPreview')
  verify(await fits()&&await page.evaluate(()=>$('accessPlan').textContent.includes('painted coordinates')&&
   nativeCalls.at(-1)[1].marker===true),'marker approval missing')
  await click('approveAccess')
  verify((await $('pcResult').textContent()).includes(feedback),'incorrect marker feedback '+fault)
 }
 await page.evaluate(()=>{window.accessFault=''})
 await page.evaluate(()=>{window.openNotepad({text:'Draft\n<b>untrusted</b>'})})
 await page.waitForFunction(()=>!$('notepadPreview').disabled)
 await click('notepadPreview')
 verify(await fits()&&await page.evaluate(()=>$('accessConfirm').open&&$('accessPlan').textContent.includes('<b>untrusted</b>')&&
  !$('accessPlan').querySelector('pre b')&&!nativeCalls.some(([cmd])=>cmd==='notepad_run')),'Notepad draft markup, overflow or implicit launch')
 await click('approveAccess')
 verify(await page.evaluate(()=>nativeCalls.filter(([cmd])=>cmd==='notepad_run').length===1&&
  $('pcResult').textContent.includes('unsaved')&&$('hostLog').childElementCount===1&&
  $('hostLog').textContent.includes('(-52, 220)')&&!$('pcOpen').hidden&&!$('pcReceipt').hidden),
  'Notepad draft or progress mislabeled')
 await page.evaluate(()=>window.noteReady='running')
 await click('notepadRefresh')
 verify(await $('notepadPreview').isDisabled()&&await page.evaluate(()=>!window.unexpected.length),
  'existing Notepad remained writable or unplanned IPC')
 await page.evaluate(()=>{window.accessFault='editors';window.openAccess()})
 await click('findWindows')
 await $('selectionCompare').locator('summary').click()
 verify(await fits()&&await $('compareSelections').isDisabled(),'editor pair auto-picked or overflowed')
 await $('selectionLeft').selectOption('a')
 await $('selectionRight').selectOption('a')
 verify(await $('compareSelections').isDisabled(),'identical selection window accepted')
 await $('selectionRight').selectOption('b')
 verify(await fits()&&await $('compareSelections').isEnabled()&&await page.evaluate(()=>
  !nativeCalls.some(([cmd])=>cmd==='selection_compare')),'editor review unavailable, overflowed or automatic')
}
