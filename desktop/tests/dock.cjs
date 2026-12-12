// SPDX-License-Identifier: MIT
// Real Chat UI against an offline bridge, with no model, external files or network.
const path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui'),base='http://swarm.test/'
async function check(browser,width,height,light){
 const page=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 page.setDefaultTimeout(4200)
 page.on('pageerror',e=>errors.push(e.message))
 await page.route('**/*',r=>{
  const url=r.request().url(),file=url.slice(base.length)
  if(!url.startsWith(base)||!/^[-.a-z]+\.(css|html|js)$/.test(file)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,file)})
 })
 await page.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[]
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd)=>{
   if(cmd==='inventory')return [{id:'fixture',provider:'Bundled',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',bytes:490000000,parts:1}]
   if(['displays','online_saved'].includes(cmd))return []
   if(cmd==='office_status')return {word:'missing',excel:'missing'}
   if(cmd==='compute_info')return {mode:'auto',threads:4,ram_mib:8192,free_mib:4096,vulkan:false,can_gpu:false,adapters:[]}
   calls.push(cmd)
   if(cmd==='halt')return
   throw Error('Unexpected command')
  }}}
 },light)
 const q=id=>page.locator('#'+id)
 const fully=ids=>page.evaluate(ids=>ids.every(id=>{
  const n=$(id),{x,y,width,height,right,bottom}=n.getBoundingClientRect()
  return width>0&&height>0&&x>=0&&y>=0&&right<=innerWidth&&bottom<=innerHeight&&n.contains(document.elementFromPoint(x+width/2,y+height/2))
 }),ids)
 const shape=()=>q('dock').getAttribute('data-shape')
 const focus=()=>page.evaluate(()=>document.activeElement.id)
 const finish=()=>page.evaluate(()=>{busy='';lock()})
 const begin=()=>page.evaluate(()=>{busy='Reading public sources';lock()})
 const fits=()=>page.evaluate(()=>['dock','chat','stream','tools','composer'].every(id=>$(id).scrollWidth<=$(id).clientWidth+1))
 try{
  await page.goto(base+'index.html')
  await page.waitForFunction(()=>!scanning&&selected)
  assert.equal(await shape(),'full')
  assert(await fully(['prompt','send','chooseModel','mode','size','attach']))
  await page.evaluate(()=>{
   $('starters').hidden=$('welcome').hidden=true
   $('messages').append(line('A public request','turn'))
  })
  await begin()
  assert.equal(await shape(),'running')
  assert(await fully(['cancel','hint']))
  assert(await fits())
  assert((await q('dock').boundingBox()).height<=74)
  assert.equal(await q('hint').textContent(),'Reading public sources')
  for(const id of ['size','send','prompt','chooseModel','composerControls'])assert(!await q(id).isVisible())
  await page.keyboard.press('Escape')
  assert.deepEqual(await page.evaluate(()=>calls),['halt'])
  await finish()
  assert.equal(await shape(),'folded')
  assert(await fully(['composerControls','prompt','hint']))
  assert((await q('dock').boundingBox()).height<=100)
  assert(await fits())
  await q('composerControls').press('Enter')
  assert.equal(await focus(),'recommend')
  assert.equal(await shape(),'full')
  await page.keyboard.press('Tab')
  assert.equal(await focus(),'size')
  await page.keyboard.press('End')
  assert.equal(await q('size').inputValue(),'4')
  await q('prompt').focus()
  assert(await fully(['prompt','send','chooseModel','mode','size','attach','planWork']))
  await page.keyboard.press('Escape')
  assert.equal(await focus(),'composerControls')
  await q('prompt').click()
  assert.equal(await focus(),'prompt')
  await page.keyboard.press('Tab')
  assert.equal(await focus(),'attach')
  await q('mode').selectOption('desks')
  await page.evaluate(()=>chooseModel({...selected,provider:'Ollama API'}))
  await q('prompt').fill('Keep my notes for the next task')
  await page.keyboard.press('Escape')
  assert.equal(await shape(),'full')
  assert.match(await q('hint').textContent(),/server.+WSL.+Windows/i)
  assert(await fits())
  await begin()
  await q('cancel').click()
  await finish()
  assert.equal(await shape(),'full')
  assert.equal(await q('prompt').inputValue(),'Keep my notes for the next task')
  assert.equal(await q('mode').inputValue(),'desks')
  assert.equal(await q('size').inputValue(),'4')
  await q('prompt').fill('')
  await q('mode').selectOption('single')
  await begin();await finish()
  assert.equal(await shape(),'folded')
  await q('composerControls').press('Enter')
  assert.equal(await focus(),'attach')
  assert(!await q('sizing').isVisible())
  await q('chooseModel').click()
  await page.keyboard.press('Escape')
  assert.equal(await focus(),'chooseModel')
  await page.evaluate(()=>{
   $('messages').replaceChildren()
   $('starters').hidden=$('welcome').hidden=false
   team()
  })
  assert.equal(await shape(),'full')
  assert.deepEqual(await page.evaluate(()=>calls),['halt','halt'])
  assert.deepEqual(errors,[])
  console.log('PASS Chat dock',width,height,light?'light':'dark')
 }finally{await page.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[390,760],[840,580],[1024,675],[1330,850],[1440,900]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
