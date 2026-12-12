// SPDX-License-Identifier: MIT
// Offline synthetic Git objects. No checkout, API access or credentials.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { decodeFile, regularFile, validatePath } from './transfer.mjs'

const path = 'protocols/team/README.md'
const max = 512 * 1024
const file = (s = 'hello\n', name = path) => {
  const b = Buffer.from(s)
  return {
    name:name.split('/').at(-1), path:name, type:'file', encoding:'base64',
    sha:createHash('sha1').update(Buffer.concat([Buffer.from('blob ' + b.length + '\0'),b])).digest('hex'),
    size:b.length, content:b.toString('base64'),
  }
}
const original = file()
const parent = p=>({path:p,type:'tree',mode:'040000',sha:'a'.repeat(40)})
const leaf = {path,type:'blob',mode:'100644',sha:original.sha,size:original.size}
const tree = {truncated:false,sha:'b'.repeat(40),tree:[parent('protocols'),parent('protocols/team'),leaf]}
const check = p=>regularFile(p,path)
const read = args=>decodeFile(args,path)
let cases = 0
function rejects(fn) {
  assert.throws(fn)
  cases++
}
function equal(a,b) {
  assert.deepEqual(a,b)
  cases++
}

for (const p of [path,'site/site.js','site/history.js','desktop/build.rs','desktop/src/work_products.rs',
  'native/windows/Panel.cs','controlplane/cmd/bench/main_test.go','contracts/claim_dag.schema.json',
  'protocols/team/transfer.test.mjs','eval/seat_isolation/test.py','engine/CMakeLists.txt','web/replay.css']) {
  equal(validatePath(p),p)
  equal(decodeFile(file('hello\n',p),p).data.toString(),'hello\n')
}
for (const p of [null,undefined,{},[],123,'','README.md','site','Site/site.js','/site/site.js',
    'C:/site/site.js','//server/site/site.js','site\\site.js','site/../site/site.js','site/src/./a.js',
    'site//a.js','site/a.js/','site/..%2fsite.js','site/x.js:secret','site/x.js::$DATA',
    'site/fi le.js','site/./x.js','site/.hidden.js','site/aux.js','site/LPT0.txt.js','site/cOM9.js',
    'site/con.js','site/NUL.js','site/PRN.test.js','site/COM¹.js','site/abc~1.js','site/src./x.js',
    'site/a..b.js','site/a.js\n','site/\0x.js','site/Ｘ.js','site/s\u202Ejs.js','site/dir /x.js',
    'site/.git/x.js','site/node_modules/lib/index.js','site/secret.py','site/private_key.py',
    'site/credentials.js','site/apiKey.js','site/oAuth.js','site/doc.env.js','site/Id_RSA.js',
    'site/logs/session.js','site/personal/contact.js','desktop/.env','desktop/src/output.exe',
    'site/hand.png','site/report.json','site/log.js','site/README.md.bak','work/scratch.py',
    'outputs/tmp.js','docs/coordination/mailbox.mjs','protocols/team/transfer.mjs?ref=main',
    'protocols/team/transfer.mjs#top','site/'+ 'a'.repeat(121)+'.js','site/'+'dir/'.repeat(21)+'x.js']) {
  rejects(()=>validatePath(p))
  rejects(()=>decodeFile(original,p))
}
const hello = read(original)
equal(hello.blob,'ce013625030ba8dba906f756967f9e9ca394464a')
equal(hello.sha256,'5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03')
equal(hello.size,6)
equal(Buffer.isBuffer(hello.data),true)
for (const value of ['é🐈\r\n', 'a'.repeat(max)]) {
  const entry = file(value)
  for (const sep of ['','\n','\r\n']) {
    const wrapped = entry.content.match(/.{1,60}/g).join(sep)+sep
    equal(read({...entry,content:wrapped}).data.toString(),value)
  }
}
for (const bad of [null,[],{},false,file(''),file('a'.repeat(max+1)),file(Buffer.from([0xff])),
    file('text\0text'),file('-----BEGIN '+'OPENSSH PRIVATE KEY-----'),file('github_pat_'+'a'.repeat(32))]) rejects(()=>read(bad))
for (const override of [
    {path:'protocols/team/ReadMe.md'},{name:'wrong.md'},{name:null},{type:'symlink'},{type:'dir'},
    {type:'submodule'},{mode:'120000'},{mode:'160000'},{target:null},{submodule_git_url:''},
    {entries:[]},{encoding:'none'},{encoding:'Base64'},{size:'6'},{size:5},{size:7},{size:NaN},
    {sha:original.sha.toUpperCase()},{sha:'a'.repeat(40)},{sha:hello.sha256},{sha:undefined},
    {content:undefined},{content:''},{content:null},{content:'aGVsbG8='},{content:'aGVsbG8K\n\n'},
    {content:'aGVsbG8K '},{content:'aGVs\r bG8K'},{content:'aGVsbG8!'},{content:'aGVsbG8K='}
]) rejects(()=>read({...original,...override}))
for (const content of ['Zh==','Zg','Zg=','Zg==\t','Zg--','Zg_=', 'Zg===']) rejects(()=>read({...file('f'),content}))

const expected = {blob:original.sha,size:6}
equal(check(tree),expected)
equal(check({...tree,tree:[{...leaf,mode:'100755'},...tree.tree.slice(0,2)]}),expected)
for (const bad of [null,[],{}, {...tree,truncated:true},{...tree,truncated:undefined},{...tree,tree:[]},
    {...tree,tree:[leaf]},{...tree,tree:tree.tree.slice(1)},{...tree,tree:tree.tree.slice(0,2)}]) rejects(()=>check(bad))
for (const extra of [leaf,parent('protocols'),parent('PROTOCOLS'),parent('protocols/TEAM'),
    parent('protocols./team'),parent('protocols/team '),parent('protocols/team/README.md/child'),
    parent('protocols/x/../team'),parent('protocols\\team'),parent('protocols/team:alt'),
    parent('protocols/team/ＲEADME.md'),parent('protocols/team/readme.MD'),null]) {
  rejects(()=>check({...tree,tree:[...tree.tree,extra]}))
}
for (const override of [{mode:'120000'},{mode:'160000'},{type:'commit'},{type:'tree'},{size:0},
    {size:1.1},{size:max+1},{sha:'bad'},{target:'other'},{submodule_git_url:'repo'}]) {
  rejects(()=>check({...tree,tree:[...tree.tree.slice(0,2),{...leaf,...override}]}))
}
for (const override of [{type:'blob',mode:'120000'},{mode:'160000'},{type:'commit'},{mode:'100644'},{sha:null}]) {
  rejects(()=>check({...tree,tree:[tree.tree[0],{...tree.tree[1],...override},leaf]}))
}
console.log(cases+' offline transfer checks passed')
