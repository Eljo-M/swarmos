// SPDX-License-Identifier: MIT
// Canonical LF for all text. Binary PNG bytes are untouched.
import {createHash} from 'node:crypto'
import {readFileSync,writeFileSync} from 'node:fs'
const files=['New-Calibration.ps1','New-Holdout.ps1','check.mjs','freeze.mjs',
    'ocr/Cargo.toml','ocr/Cargo.lock','ocr/src/main.rs','known/responses.json']
for(const [name,count] of Object.entries({known:8,holdout:16})){
    files.push(name+'/prompt.txt',name+'/truth.json')
    for(let i=1;i<=count;i++)files.push(name+'/'+String(i).padStart(2,'0')+'.png')
}
const hash=bytes=>createHash('sha256').update(bytes).digest('hex')
const path=file=>new URL(file,import.meta.url)
const text=file=>readFileSync(path(file),'utf8').replace(/\r\n/g,'\n')
const list=files.sort().map(file=>hash(file.endsWith('.png')?readFileSync(path(file)):text(file))+'  '+file).join('\n')+'\n'
if(process.argv[2]==='--init')writeFileSync(path('FROZEN.sha256'),list,{flag:'wx'})
if(list!==text('FROZEN.sha256'))throw Error('Frozen inputs or verifier changed.')
console.log('Freeze SHA-256 '+hash(list))
