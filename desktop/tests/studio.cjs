// SPDX-License-Identifier: MIT
// Isolated Studio contract tests. Run through node desktop/tests/layout.cjs.
module.exports=async function studioTests(page,verify,visible){
  const el=id=>page.locator('#'+id)
  const mobile=page.viewportSize().width<800
  await page.evaluate(()=>{
    window.studioCalls=[]
    window.screensForTest=[window.screensForTest[0]]
    window.studioFixture=async(cmd,args,step,host)=>{
      window.studioCalls.push([cmd,args])
      const folder='C:\\Example\\Workspaces\\studio-1234567890'
      const files=['Organizer.3mf','Handoff.eml','code/app.js','code/index.html','code/style.css','code/app.test.cjs']
      if(cmd==='studio_preview'){
        const {width:w,depth:d,height:h,title,recipient}=args.request
        const vertices=[],triangles=[]
        function box(x,y,z,a,b,c){
          const n=vertices.length
          for(const k of [z,c])vertices.push([x,y,k],[a,y,k],[a,b,k],[x,b,k])
          for(const [p,q,r,s] of [[0,1,2,3],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]){
            triangles.push([p+n,q+n,r+n],[p+n,r+n,s+n])
          }
        }
        box(0,0,0,w,d,2)
        box(0,0,2,w,2,h);box(0,d-2,2,w,d,h)
        box(0,2,2,2,d-2,h);box(w-2,2,2,w,d-2,h)
        return {folder,files,plan_hash:String(window.studioCalls.length).padStart(64,'0'),
          vertices,triangles,volume_mm3:w*d*h-(w-4)*(d-4)*(h-2),
          draft:{subject:title,body:'Draft for manual review. <script>invalid</script>',recipient},
          code:{path:files[2],text:'const area = (w, d) => w * d',tests:'assert.equal(area(3, 4), 12)'}}
      }
      if(cmd==='halt'){window.studioAbort();return}
      if(cmd==='studio_run'){
        step({slot:1,stage:'working',message:'Preparing file'})
        if(window.testStop)return new Promise((resolve,reject)=>{window.studioAbort=()=>reject(Error('Stopped fixture'))})
        for(const slot of [2,1,0])step({slot,stage:'verified',message:'Readback checked'})
        return {folder,files,message:'Files verified',anchor:{count:4,run:'fixture-studio'}}
      }
      if(cmd==='studio_review'){
        for(const [slot,role,action] of [[0,'Designer','rotate'],[1,'Editor','draft'],[2,'Engineer','highlight']]){
          host({slot,role,action,x:92,y:102,elapsed_ms:30+slot})
        }
        return {message:'Reviewed',folder:'review-fixture',anchor:{count:4,run:'fixture-review'}}
      }
    }
    tab('chat');$('prompt').value='Preserve this draft';chooseModel(null)
  })
  await page.locator('[data-tab="work"]').click()
  await page.locator('#workExamples summary').click()
  await el('openStudio').click()
  await page.waitForFunction(()=>!busy&&!$('studioRun').disabled)
  verify(await page.evaluate(()=>window.studioCalls.length===1&&window.studioCalls[0][0]==='studio_preview'&&
    $('prompt').value==='Preserve this draft'&&!$('studioRecipient').value&&!$('studioDraft').querySelector('script')),
  'unexpected Studio launch, draft loss or recipient')
  verify(await page.evaluate(()=>['studio','studioFields','studioPanes'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1)),
    'Studio horizontal overflow')
  if(!mobile){
    for(const id of ['studioPreview','studioRun','studioGeometry','studioSource','studioPlan'])verify(await visible(id),'Studio control clipped '+id)
  }
  const hash=()=>page.evaluate(async()=>{
    await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
    const c=$('studioGeometry'),data=c.getContext('2d').getImageData(0,0,c.width,c.height).data
    let h=0
    // Compare the opaque mesh silhouette. Canvas shadows can vary by one
    // alpha level when the browser changes its backing surface.
    for(let i=0;i<data.length;i+=40)h=(31*h+(data[i+3]===255?1:0))|0
    return h
  })
  await el('studioGeometry').focus()
  const initial=await hash()
  await page.keyboard.press('ArrowRight')
  verify(initial!==await hash(),'keyboard failed to rotate actual mesh')
  await page.keyboard.press('Home')
  verify(initial===await hash(),'Home failed to reset mesh')
  if(page.viewportSize().width===840||page.viewportSize().width===390){
    await el('studioGeometry').scrollIntoViewIfNeeded()
    const {x,y,width,height}=await el('studioGeometry').boundingBox()
    await page.mouse.move(x+width/2,y+height/2)
    await page.mouse.down()
    await page.mouse.move(x+width/2+45,y+height/2-19,{steps:3})
    await page.mouse.up()
    verify(await hash()!==initial,'pointer orbit failed')
    await el('studioReset').click()
    verify(await hash()===initial,'Reset failed to restore mesh')
  }
  await el('studioTests').click()
  verify((await el('studioSource').textContent()).startsWith('assert'),'test preview missing')
  await page.locator('.codePane .paneToggle').click()
  verify(await page.locator('.projectPane:visible').count()===1,'source focus failed')
  await page.locator('.codePane .paneToggle').click()
  await el('studioWidth').fill('160')
  verify(await el('studioRun').isDisabled()&&!await el('studioPlan').isVisible(),'dimension retained stale approval')
  await el('studioTitle').fill('Bench <B>test</B>')
  await el('studioPreview').click()
  verify(await el('studioSubject').textContent()==='Bench <B>test</B>','title interpreted as HTML')
  verify(await hash()!==initial,'changed geometry retained original projection')
  await page.evaluate(()=>window.testStop=true)
  await el('studioRun').click()
  verify(await visible('stop'),'project stop unavailable')
  await page.keyboard.press('Escape')
  await page.waitForFunction(()=>!busy)
  verify(await el('studioRun').isDisabled()&&!await el('reviewStudio').isVisible(),'stopped plan was reusable')
  await page.evaluate(()=>window.testStop=false)
  await el('studioPreview').click()
  await el('studioRun').click()
  await el('reviewStudio').waitFor()
  verify(await page.evaluate(()=>{
    const calls=window.studioCalls
    return calls.length===6&&calls[2][1].approval.endsWith('2')&&calls[5][1].approval.endsWith('5')&&
      calls.every(([cmd])=>cmd!=='studio_review')&&document.querySelectorAll('.workStage[data-stage=verified]').length===3
  }),'wrong project hash, duplicate run, missing stage or implicit review')
  await el('reviewStudio').click()
  verify(await page.evaluate(()=>window.studioCalls.length===6),'review opened without second explicit approval')
  await page.waitForFunction(()=>!readingDisplays)
  if(await el('display').isEnabled())await el('display').selectOption('DISPLAY1')
  await el('approveReview').click()
  await el('pcReceipt').waitFor()
  verify(await page.evaluate(()=>{
    const [cmd,args]=window.studioCalls[6]
    return cmd==='studio_review'&&args.run==='fixture-studio'&&args.display.id==='DISPLAY1'&&
      $('reviewSlot1').textContent==='Draft staged'&&!$('reviewStudioCard').textContent.includes('Saved')
  }),'studio review not bound to completed project and exact display')
  await el('pcReceipt').click()
  verify(await page.evaluate(()=>{
    const current=document.activeElement.closest('details')
    return current?.textContent.includes('fixture-review')&&!current.querySelector('.openReplay')
  }),'unsupported review replay offered')
}
