// SPDX-License-Identifier: MIT
// Offline IPC fixture. No external service, host window or model is used.
module.exports=async function galleryTests(page,verify,light){
 await page.reload()
 await page.waitForFunction(()=>!scanning&&selected)
 if(await page.evaluate(()=>document.documentElement.classList.contains('light'))!==light)await page.locator('#theme').click()
 await page.emulateMedia({reducedMotion:light?'reduce':'no-preference'})
 await page.evaluate(()=>{
  window.photoCalls=[];window.frames=0;window.chosenAt=[]
  const ctx=CanvasRenderingContext2D.prototype,stroke=ctx.stroke
  ctx.stroke=function(...args){
   if(this.canvas.closest('.photoGrid')){
    if(!window.frames)window.transparent=getComputedStyle(this.canvas).backgroundColor==='rgba(0, 0, 0, 0)'
    window.frames++
   }
   return stroke.apply(this,args)
  }
  const source=document.createElement('canvas')
  source.width=24;source.height=20
  const preview=source.toDataURL('image/jpeg')
  const photos=Array.from({length:7},(_,slot)=>({slot,title:'Photo <b>'+slot+'</b>',file:slot+'.jpg',
   hash:'a'.repeat(64),author:'Fixture',license:'Test',source:'https://fixture.invalid/'+slot,preview,width:1280,height:960}))
  const anchor={run:'fixture-run',count:7},request={query:'bunnies',count:7,workers:7}
  const send=(emit,slot,stage,ticket,photo)=>emit({run:anchor.run,agent:slot,slot,stage,ticket,photo,message:'Fixture '+stage})
  let finish
  window.galleryFixture=async(cmd,args,emit)=>{
   photoCalls.push([cmd,structuredClone(args)])
   if(cmd==='gallery_source')return
   if(cmd==='gallery_run'){
    if(JSON.stringify(args.request)!==JSON.stringify(request))throw Error('Wrong gallery scope')
    return new Promise(resolve=>{
     finish=resolve
     for(const slot of [4,6,0,1,5,2,3])send(emit,slot,'search')
     emit({run:'prior',agent:0,slot:0,stage:'target',ticket:'wrong'})
     for(const slot of [1,3,0,4,5,6,2]){
      send(emit,slot,'target','pick-'+slot)
      send(emit,slot,'target','pick-'+slot)
     }
    })
   }
   if(cmd!=='gallery_pick'||args.run!==anchor.run||!['pick-'+args.slot,'retry-2'].includes(args.ticket))throw Error('Unexpected gallery operation')
   chosenAt.push(performance.now())
   const i=args.slot
   send(emit,i,'fetch')
   if(args.ticket==='pick-2'){
    send(emit,i,'retry');send(emit,i,'target','retry-2')
    return
   }
   send(emit,i,'ready',null,photos[i])
   if(photoCalls.filter(([cmd])=>cmd==='gallery_pick').length===8)finish({...request,photos:photos.slice().reverse(),folder:'gallery-fixture',anchor,message:'7 confirmed pictures'})
  }
  tab('chat')
  $('welcome').hidden=$('starters').hidden=true
  const node=line('','turn'),panel={node,work:line('','contributions'),status:line('','status')}
  node.append(line('Seven photos','question'),panel.work,panel.status);$('messages').append(node)
  action('Finding pictures',async()=>{await runGallery(request,panel);window.galleryComplete=true})
 })
 await page.waitForFunction(()=>!busy&&window.galleryComplete)
 verify(await page.evaluate(()=>{
  const picks=photoCalls.filter(([cmd])=>cmd==='gallery_pick')
  return picks.length===8&&new Set(picks.map(([,p])=>p.ticket)).size===8&&
   picks.every(([,p])=>p.run==='fixture-run'&&Object.keys(p).sort().join()==='run,slot,ticket')&&
   !document.querySelector('.photoGrid canvas')&&document.querySelectorAll('.photoCard[data-phase=ready]').length===7&&
   document.querySelectorAll('.photoImage img').length===7&&!document.querySelector('.photoCaption b')&&
   document.querySelector('.photoCaption').textContent==='Photo <b>0</b>'
 }),'gallery missed a target, duplicated a ticket or trusted title markup')
 verify(await page.evaluate(light=>light?frames===0:frames>0&&window.transparent&&new Set(chosenAt.map(t=>Math.floor(t/25))).size>2,light),
  'gallery dispatch timing synchronized or animated despite reduced motion')
 const idle=await page.evaluate(()=>frames)
 verify(await page.evaluate(()=>{
  const grid=document.querySelector('.photoGrid')
  const rows=new Set([...grid.children].map(c=>c.offsetTop)).size
  return rows===(grid.clientWidth>=675?2:grid.clientWidth>=520?3:4)
 }),'picture windows stacked or overlapped')
 await page.waitForTimeout(100)
 verify(idle===await page.evaluate(()=>frames),'idle gallery kept repainting')
 const first=page.locator('.photoImage').first()
 await first.focus();await page.keyboard.press('Enter')
 const dialog=page.locator('.photoViewer')
 verify(await dialog.isVisible()&&await dialog.locator('h2').textContent()==='Photo <b>0</b>',
  'gallery order or keyboard preview incorrect')
 await page.keyboard.press('ArrowRight')
 await dialog.getByRole('button',{name:'Zoom preview'}).click()
 verify(await dialog.locator('.photoViewport.large').count()===1&&await dialog.locator('h2').textContent()==='Photo <b>1</b>',
  'zoom or next photo failed')
 await dialog.getByRole('button',{name:/Open source/}).click()
 verify(await page.evaluate(()=>JSON.stringify(photoCalls.at(-1))===JSON.stringify(['gallery_source',{run:'fixture-run',slot:1}])&&
  ['.photoViewer','.photoGrid','#chat'].every(sel=>{const el=document.querySelector(sel);return el.scrollWidth<=el.clientWidth+1})),
  'photo source command or mobile overflow')
 await page.keyboard.press('Escape')
 await dialog.waitFor({state:'detached'})
 verify(!await dialog.count()&&await first.evaluate(el=>document.activeElement===el),'gallery Escape focus lost')
 await page.locator('.photoFooter').getByRole('button',{name:/signed records/}).click()
 verify(await page.evaluate(()=>current==='log'&&document.activeElement.closest('details')?.textContent.includes('fixture-run')&&!unexpected.length),
   'wrong gallery receipt or unexpected IPC')
 await page.emulateMedia({reducedMotion:'reduce'})
}
