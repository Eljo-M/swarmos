// SPDX-License-Identifier: MIT
// Isolated WebView-like shell. No app commands, models, clipboard or network.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require(require.resolve('playwright',{paths:[__dirname,path.dirname(path.dirname(process.execPath))]}))
const ui=path.resolve(__dirname,'../ui')
const message=[
 '**Section 1: Setup Checklist**',
 '1. **Confirm the room** by noon.',
 '2. Bring _labels_ and `seed packets`.',
 '',
 '**Section 2: Invitation**',
 '**Saturday seed swap**',
 'Everyone is welcome.',
 '**When:** 10 AM *sharp*.',
 '',
 '### What to bring',
 '- A small box',
 '- Reusable labels',
 '',
 '```js',
 '  const name = "**unchanged**";',
 '\tif (a < b) use(a);',
 '```',
 'Notes in العربية, 日本語 and 🌾.'
].join('\r\n')
async function check(browser,width,height,light){
 const p=await browser.newPage({viewport:{width,height},offline:true,serviceWorkers:'block'})
 const errors=[]
 p.setDefaultTimeout(3000)
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{errors.push(r.request().url());return r.abort()})
 try{
  await p.setContent('<!doctype html><html lang="en"><body><div id="messages"><div class="turn"><details open><summary>Writer</summary><div class="body" id="contribution"></div></details><div class="body" id="answer"></div></div></div><dialog id="critique"><div id="critiqueText" tabindex="0"></div></dialog></body></html>')
  for(const file of ['app.css','chat.css','roles.css','replies.css'])await p.addStyleTag({path:path.join(ui,file)})
  await p.addStyleTag({content:'body {display:block;overflow:auto}#messages {width:min(100%,740px);padding:0 14px}'})
  await p.addScriptTag({path:path.join(ui,'replies.js')})
  await p.evaluate(({light,message})=>{
   document.documentElement.classList.toggle('light',light)
   window.claimed=[]
   Object.defineProperty(navigator,'clipboard',{value:{writeText:async value=>{
    if(window.blocked)return Promise.reject(Error('blocked'))
    if(window.delay)return new Promise((_,reject)=>{window.fail=reject})
    claimed.push(value)
   }}})
   window.show=(id,value,kind)=>renderReply(document.getElementById(id),value,kind)
   show('answer',message,'answer');show('contribution','**Entry**\n- First\n- Second','agent')
  },{light,message})
  const el=id=>p.locator('#'+id),answer=el('answer'),bar=p.locator('#answer+.replyTools')
  const original=bar.getByRole('button',{name:'Original text'}),copy=bar.getByRole('button',{name:'Copy original answer'})
  assert.equal(await answer.textContent(),message)
  assert.equal(await answer.getByRole('heading').count(),4)
  assert.equal(await answer.getByRole('list').count(),2)
  assert.equal(await answer.getByRole('listitem').count(),4)
  assert.deepEqual(await answer.locator('strong').allTextContents(),['Confirm the room','When:'])
  assert.deepEqual(await answer.locator('em').allTextContents(),['labels','sharp'])
  assert.equal(await answer.locator('pre code').textContent(),'  const name = "**unchanged**";\r\n\tif (a < b) use(a);\r\n')
  assert.doesNotMatch(await answer.innerText(),/\*\*Section|### |\x60\x60\x60/)
  assert.equal(await p.evaluate(()=>claimed.length),0)
  await copy.focus();await p.keyboard.press('Enter')
  assert.deepEqual(await p.evaluate(()=>claimed),[message])
  await original.focus();await p.keyboard.press('Space')
  assert.equal(await original.getAttribute('aria-pressed'),'true')
  assert.equal(await answer.textContent(),message)
  assert.equal(await answer.locator('*').count(),0)
  assert.equal(await original.evaluate(e=>e===document.activeElement),true)
  await original.press('Enter')
  assert.equal(await answer.locator('ol').count(),1)
  assert.equal(await answer.textContent(),message)
  assert.equal(await el('contribution').textContent(),'**Entry**\n- First\n- Second')
  await p.getByRole('button',{name:'Copy original agent contribution'}).click()
  assert.deepEqual(await p.evaluate(()=>claimed),[message,'**Entry**\n- First\n- Second'])
  await p.evaluate(()=>window.blocked=true)
  await copy.click()
  assert.equal(await original.getAttribute('aria-pressed'),'true')
  assert.match(await bar.innerText(),/Ctrl\+C/)
  assert.equal(await p.evaluate(()=>getSelection().getRangeAt(0).toString()),message)
  await p.evaluate(()=>{window.blocked=false;window.delay=true})
  await copy.click()
  await p.evaluate(()=>{show('answer','Updated answer');fail(Error('Too late'))})
  assert.equal(await answer.textContent(),'Updated answer')
  assert.equal(await bar.count(),1)
  assert.equal(await original.count(),0)
  assert.doesNotMatch(await bar.innerText(),/Ctrl\+C|Copied/)
  const attack=[
   '# Section','**<img src="https://swarm.test/image" onerror="window.pwned=1">**',
   '![download](https://swarm.test/collect)','[log in](javascript:window.pwned=1)',
   '1. <script>window.pwned=1</script>', '2. <svg onload="window.pwned=1"/>',
   '<style>body{display:none}</style>', '<iframe src="https://swarm.test/">',
   'https://swarm.test/abc_d_e', '1. '+('x'.repeat(1000)), '```html','<img src=x>','```'
  ].join('\n')
  await p.evaluate(value=>{show('answer',value);show('critiqueText',value,'review');document.querySelector('dialog').showModal()},attack)
  for(const root of [answer,el('critiqueText')]){
   assert.equal(await root.textContent(),attack)
   assert.equal(await root.locator('a,img,svg,script,style,link,video,audio,iframe,embed,object,button,input,form,[href],[src],[style],[onclick]').count(),0)
   assert.match(await root.innerText(),/https:\/\/swarm.test\/collect/)
   assert.ok(await root.evaluate(n=>n.scrollWidth<=n.clientWidth+1))
  }
  assert.equal(await p.evaluate(()=>window.pwned),undefined)
  assert.equal(await p.getByRole('button',{name:'Copy original review'}).count(),1)
  await p.evaluate(()=>{show('critiqueText','','review');document.querySelector('dialog').close()})
  assert.equal(await p.locator('#critique .replyTools').count(),0)
  assert.equal(await el('critiqueText').textContent(),'')
  const edge=['','\n','a\rb\n\r\n','1. A\n\n3. B','**Unclosed','_outside_word_','~~not markup~~',
   '2 * 3 * 4','```txt\n**never bold**','~~~\n# code\n~~~','---\n## Test\n','**A**\n'+'y'.repeat(50000),
   '### Heading\n'+'1. row\n'.repeat(2000),'**Heading**\n'+'*a* '.repeat(3800),'__a'.repeat(6000),'\u200eA\u2066B\u2069']
  await p.evaluate(samples=>{
   const body=document.getElementById('answer')
   for(const s of samples){
    show('answer',s)
    if(body.textContent!==s)throw Error('Reply text lost fidelity')
    if(body.childElementCount>900)throw Error('Reply size limit exceeded')
    if(document.documentElement.scrollWidth>innerWidth+1)throw Error('Reply overflowed viewport')
   }
  },edge)
  assert.deepEqual(errors,[])
  console.log('PASS readable replies, exact copy, text safety, stale clipboard, bounded fallback',width,height,light?'light':'dark')
 }finally{await p.close()}
}
;(async()=>{
 const b=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||
  (process.platform==='win32'?path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'):undefined)})
 try{for(const [w,h] of [[390,760],[840,580],[1330,850]])for(const light of [false,true])await check(b,w,h,light)}
 finally{await b.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
