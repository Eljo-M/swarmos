// SPDX-License-Identifier: MIT
// Exercise the installation check without reading a real app catalog.
module.exports=async function appTests(page,verify){
 const $=id=>page.locator('#'+id)
 const rows=page.locator('#appList li')
 await page.evaluate(()=>{
  window.appReads=0
  window.appFixture=async()=>{
   if(++window.appReads===2)throw Error('unavailable')
   return [
    {id:'calculator',name:'Calculator',capability:'control',detected:true,detail:'Arithmetic only.'},
    {id:'ollama',name:'Ollama',capability:'endpoint',detected:true,detail:'Service status unknown.'},
    {id:'editor',name:'<b>Editor</b>',capability:'handoff',detected:false,detail:'<i>Manual only</i>'},
    {id:'other',name:'Unknown',capability:'control',detected:true,detail:'No connector.'}
   ]
  }
 })
 await page.locator('[data-tab="seats"]').click()
 verify(await page.evaluate(()=>window.appReads===0&&!$('appsPanel').open),'implicit inventory check')
 const toggle=page.locator('#appsPanel summary')
 await toggle.press('Enter')
 await rows.first().waitFor()
 verify(await rows.count()===4&&await $('appSummary').textContent()==='3 of 4 detected','inaccurate app detection count')
 const content=await $('appList').innerText()
 verify(content.includes('<b>Editor</b>')&&!await page.locator('#appList i').count(),'app data treated as HTML')
 verify(content.includes('Arithmetic with approval')&&content.includes('Optional API')&&
   content.includes('Manual handoff')&&content.includes('No integration')&&!/connected|running/i.test(content),'misleading app availability')
 verify(await page.evaluate(()=>['seats','appsPanel','appList'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)),'app availability overflow')
 await $('detectedOnly').check()
 verify(await rows.count()===3&&await page.evaluate(()=>window.appReads===1),'filter rechecked apps or retained missing rows')
 await $('refreshApps').click()
 verify(!await rows.count()&&!await $('appFilter').isVisible()&&await $('refreshApps').innerText()==='Retry','failed read retained stale applications')
 await $('refreshApps').click()
 verify(await rows.count()===3&&await page.evaluate(()=>window.appReads===3),'retry ignored current filter')
 await toggle.press('Enter')
 await page.evaluate(()=>{delete window.appFixture;tab('chat')})
}
