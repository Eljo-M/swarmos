// SPDX-License-Identifier: MIT
// One-directional synthetic evaluation only. No network, windows or model.
import './freeze.mjs'
import {spawnSync} from 'node:child_process'
import {readFileSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import assert from 'node:assert/strict'
const set=process.argv[2]
const base=new URL('./',import.meta.url)
const local=file=>fileURLToPath(new URL(file,base))
const json=source=>JSON.parse(readFileSync(source,'utf8').replace(/^\uFEFF/,''))
if(!['known','holdout'].includes(set))throw Error('Use known or holdout')
const source=process.argv[3]==='--stdin'?0:local(set+'/responses.json')
const raw=json(source)
const truth=json(local(set+'/truth.json'))
assert(Array.isArray(raw)&&raw.length===truth.length&&raw.every(r=>typeof r==='string'))
const input=JSON.stringify(raw)
if(Buffer.byteLength(input)>32768)throw Error('Batch too large')
function checked(bin,args,input,ok){
 const result=spawnSync(bin,args,{
   input,encoding:'utf8',windowsHide:true,shell:false,timeout:180000,
   env:{...process.env,CARGO_TARGET_DIR:local('../../work/vision-native22/target')}
 })
 if(!ok.includes(result.status))throw Error(result.stderr||result.error||'Unexpected evaluation failure')
 return JSON.parse(result.stdout)
}
function scores(strings){
 return checked(process.execPath,[local('check.mjs'),set,'--batch'],JSON.stringify(strings),[0,1])
}
const before=scores(raw)
const records=checked('cargo',['run','--quiet','--locked','--offline','--manifest-path',local('ocr/Cargo.toml'),'--',set],input,[0])
assert.equal(records.length,truth.length)
for(const [i,r] of records.entries()){
 assert.equal(r.id,truth[i].id)
 assert.equal(r.sha256,truth[i].sha256)
 assert(r.output===raw[i]||r.output==='{"box":null}')
}
const after=scores(records.map(r=>r.output))
const counts=results=>Object.fromEntries([...new Set(results.map(r=>r.result))].map(k=>[k,results.filter(r=>r.result===k).length]))
console.table(records.map(({id,labels,reason},i)=>({id,labels,reason,raw:before.results[i].result,combined:after.results[i].result})))
console.log(JSON.stringify({set,total:truth.length,raw:{passed:before.passed,counts:counts(before.results)},combined:{passed:after.passed,counts:counts(after.results)}}))
// A completed experiment can contain failed cases. Never imply that its
// completion establishes a release gate. The underlying batch checker
// returns a non-zero exit code if any individual prediction failed.

