// SPDX-License-Identifier: MIT
// Fully isolated chat interactions. Any work/model/Windows IPC fails the test.
'use strict'
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const root='https://swarm.test/',ui=path.resolve(__dirname,'../ui')
const counts='Show five images of arctic hares and make sure the same set contains exactly nine pictures.'
const vague='Write a team summary and handle the other thing we discussed.'
const limited='Find four photos of alpine lakes, but do not open Edge.'
async function check(browser,width,height,light){
 const page=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block',reducedMotion:light?'reduce':'no-preference'})
 const errors=[]
 page.on('pageerror',e=>errors.push(e.message))
 page.setDefaultTimeout(4500)
 await page.route('**/*',r=>{
  const url=r.request().url(),name=url.slice(root.length)
  if(!url.startsWith(root)||!/^[-.a-z]+\.(css|html|js)$/.test(name)){errors.push(url);return r.abort()}
  return r.fulfill({path:path.join(ui,name)})
 })
 await page.addInitScript(light=>{
  localStorage.theme=light?'light':'dark'
  window.calls=[]
  window.__TAURI__={event:{listen:async()=>()=>{}},core:{invoke:async(cmd)=>{
   if(cmd==='inventory')return light?[]:[{id:'fixture',label:'Qwen2.5-0.5B-Instruct-Q4_K_M',provider:'Bundled',bytes:491400032,parts:1}]
   if(cmd==='displays'||cmd==='online_saved')return []
   if(cmd==='office_status')return {word:'missing',excel:'missing'}
   if(cmd==='notepad_status')return {notepad:'missing'}
   calls.push(cmd)
   if(cmd==='new_thread')return
   throw Error('Unexpected '+cmd)
  }}}
 },light)
 const el=s=>page.locator(s),prompt=el('#prompt'),card=el('.promptReview').last(),options=card.locator('.promptOptions button')
 const guardTests=async()=>{
  assert.deepEqual(await page.evaluate(items=>items.map(s=>window.goalGuard.check(s)?.kind||null),[counts,vague,limited,
   'Draft an email with subject "Find three photos of frogs" and leave it unsent.',
   'Find four photos of sea lions and three photos of seals']),['clarify','clarify','restricted',null,null])
 }
 const snap=async name=>{
  if(!process.env.CLARIFY_SHOTS||light!==(width===390))return
  const dir=path.resolve(ui,'../../work/clarify-ux');fs.mkdirSync(dir,{recursive:true})
  await page.screenshot({path:path.join(dir,width+'-'+name+'.png')})
 }
 const stage=async(text,mode,method)=>{
  await prompt.fill(text)
  await el('#mode').selectOption(mode)
  assert.match(await el('#hint').textContent(),/Review your request/)
  assert.equal(await el('#send').getAttribute('aria-label'),'Review your request')
  if(method==='key')await prompt.press('Enter')
  else await el(method).click()
  assert(await card.isVisible())
  assert.equal(await prompt.inputValue(),'')
  assert.equal(await el('#messages .question').last().textContent(),text)
  assert(await card.evaluate(e=>e===document.activeElement&&e.scrollWidth<=e.clientWidth+1))
  assert(!(await el('dialog[open]').count()))
  assert.deepEqual(await page.evaluate(()=>calls),[])
 }
 try{
  await page.goto(root+'index.html')
  await page.waitForFunction(()=>!busy&&!scanning&&!readingDisplays)
  assert.equal(await page.evaluate(()=>!!selected),!light)
  await guardTests()
  await page.evaluate(values=>{
   const parse=taskIntent.parse
   window.unguarded=[]
   taskIntent.parse=text=>{if(values.includes(text.trim()))unguarded.push(text);return parse(text)}
  },[counts,vague,limited])
  await stage(counts,'auto','key')
  assert.equal(await options.count(),2)
  await snap('choose')
  const corrected=await options.first().locator('span').textContent()
  assert(corrected&&corrected!==counts)
  await page.keyboard.press('Tab')
  assert(await options.first().evaluate(e=>e===document.activeElement))
  await page.keyboard.press('Enter')
  assert.equal(await prompt.inputValue(),corrected)
  assert(await prompt.evaluate(e=>e===document.activeElement))
  await prompt.fill('Personal unsent draft')
  page.once('dialog',d=>d.dismiss())
  await options.last().click()
  assert.equal(await prompt.inputValue(),'Personal unsent draft')
  page.once('dialog',d=>d.accept())
  await card.getByText('Edit original').click()
  assert.equal(await prompt.inputValue(),counts)
  await stage(limited,'desks','#send')
  assert.equal(await options.count(),1)
  await snap('limited')
  await options.first().click()
  const restricted=await prompt.inputValue()
  assert.match(restricted,/alpine lakes/i)
  assert.doesNotMatch(restricted,/open|edge/i)
  assert.equal(await page.evaluate(v=>taskIntent.parse(v)?.kind,restricted),'gallery')
  await stage(vague,'swarm','#planWork')
  assert.equal(await page.evaluate(()=>current),'chat')
  await card.getByText('Edit original').click()
  assert.equal(await prompt.inputValue(),vague)
  await stage(counts,'single','#send')
  assert.deepEqual(await page.evaluate(()=>unguarded),[])
  await page.evaluate(()=>{
   window.goalGuard={check:v=>v==='Markup fixture'?{kind:'clarify',title:'<svg onload=throw()>',
    detail:'<a href="/private">inert</a>',choices:[{label:'<i>Label</i>',text:'<img src="private">'+'x'.repeat(500)}]}:null}
  })
  await stage('Markup fixture','auto','key')
  assert.equal(await card.locator('svg,a,img,i,script').count(),0)
  assert.match(await card.textContent(),/<img src="private">/)
  await page.evaluate(()=>window.oldChoice=document.querySelector('.promptReview button'))
  page.once('dialog',d=>d.accept())
  await el('#newchat').click()
  await page.waitForFunction(()=>!busy&&!document.querySelector('.promptReview'))
  await page.evaluate(()=>oldChoice.click())
  assert.equal(await prompt.inputValue(),'')
  assert.deepEqual(await page.evaluate(()=>calls),['new_thread'])
  assert.deepEqual(errors,[])
  console.log('PASS local clarification, explicit review and stale draft guards',width,light?'light':'dark')
 }finally{await page.close()}
}
;(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[320,640],[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(browser,w,h,light)}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
