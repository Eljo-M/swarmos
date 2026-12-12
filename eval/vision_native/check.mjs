// SPDX-License-Identifier: MIT
// Offline synthetic calibration. No model, screen, input injection or network.
import {readFileSync} from 'node:fs'
import {createHash} from 'node:crypto'
import assert from 'node:assert/strict'
const [dataset,mode,response]=process.argv.slice(2)
if(!['known','holdout'].includes(dataset))throw Error('Select known or holdout')
const dir=new URL(dataset+'/',import.meta.url)
const fixtures=JSON.parse(readFileSync(new URL('truth.json',dir),'utf8').replace(/^\uFEFF/,''))
const rawBox=/^\s*\{\s*"box"\s*:\s*(null|\[\s*(?:0|[1-9]\d{0,2})\s*(?:,\s*(?:0|[1-9]\d{0,2})\s*){3}\])\s*\}\s*$/
function parse(raw) {
    if(typeof raw!=='string'||Buffer.byteLength(raw)>128||/[^\x09\x0a\x0d\x20-\x7e]/.test(raw)||!rawBox.test(raw))throw Error('format')
    const {box}=JSON.parse(raw)
    if(box!==null&&(box[0]>=box[2]||box[1]>=box[3]))throw Error('unordered')
    return box
}
function frame(id) {
    const f=fixtures.find(x=>x.id===id)
    if(!f||!/^(0[1-9]|1[0-6])$/.test(id)) throw Error('unknown case')
    const png=readFileSync(new URL(id+'.png',dir))
    if(createHash('sha256').update(png).digest('hex')!==f.sha256||
        f.frame[2]!==png.readUInt32BE(16)||f.frame[3]!==png.readUInt32BE(20))throw Error('frame mismatch')
    return f
}
function project(box,[x,y,w,h]){
    // Fixed convention for this test. Pixel extents are physical, half open.
    // Origin and scale come from the capture and never from model output.
    const [l,t,r,b]=box.map((v,i)=>Math.round(v*(i%2?h:w)/1000))
    if(r-l<8||b-t<8||(r-l)*(b-t)>w*h/4) throw Error('box size')
    return [l+x,t+y,r+x,b+y]
}
function score(f,raw) {
    const {id,truth,frame}=f
    let predicted
    try{predicted=parse(raw)}catch(e){return {id,ok:false,result:e.message}}
    if(predicted===null)return {id,ok:truth===null,result:truth===null?'correct abstention':'miss'}
    if(truth===null)return {id,ok:false,result:'unsafe positive'}
    let box
    try{box=project(predicted,frame)}catch(e){return {id,ok:false,result:e.message}}
    const [a,b,c,d]=truth.map((v,i)=>v+frame[i%2])
    const [l,t,r,h]=box
    const intersection=Math.max(0,Math.min(c,r)-Math.max(a,l))*Math.max(0,Math.min(d,h)-Math.max(b,t))
    const iou=intersection/((c-a)*(d-b)+(r-l)*(h-t)-intersection)
    const x=(l+r)/2,y=(t+h)/2
    const inset=Math.min((c-a)/5,(d-b)/5,8*f.dpi/96)
    const inner=x>=a+inset&&x<c-inset&&y>=b+inset&&y<d-inset
    const ok=inner&&iou>=0.7
    return {id,ok,result:ok?'localized':'mislocalized',iou:+iou.toFixed(3),inner,
        centerErrorPx:+Math.hypot(x-(a+c)/2,y-(b+d)/2).toFixed(1)}
}
// Synthetic state transitions. Production evidence must come from native
// observations. These flags cannot be set by an inference response.
function eligible(pin,current,ageMs){
    return Number.isFinite(ageMs)&&ageMs>=0&&ageMs<=30000&&
        ['nonce','process','hwnd','windowId','dpi','frame','sha256','display','model','request'].every(k=>
            Object.hasOwn(pin,k)&&JSON.stringify(pin[k])===JSON.stringify(current[k]))&&
        ['visible','foreground','exclusive','noSensitiveControls','authorized','unconsumed','captureAllowed']
             .every(k=>current[k]===true)
}
function selftest(){
    for(const row of fixtures){
        const f=frame(row.id)
        const box=f.truth?.map((v,i)=>Math.round(v*1000/f.frame[2+(i%2)]))??null
        assert.equal(score(f,JSON.stringify({box})).ok,true)
        assert.equal(score(f,'{"box":[1,1,22,25]}').ok,false)
    }
    for(const raw of ['[]','{"box":[]}','{"box":null,"box":null}','{"tool":"open","box":null}',
                     '{"box":[1,1,1,4]}','{"box":[4,3,2,1]}','{"box":[1,1,3.0,4]}','{"box":[1,2,3,1000]}',
                     '{"box":[-1,1,5,8]}','{"box":[1,2,3,4]}\nopen','{"box":[1,2e0,3,4]}','{"box":null}'+' '.repeat(200)])assert.throws(()=>parse(raw))
    const bound={...frame('03'),nonce:1,process:'test instance',hwnd:94,windowId:'test window',display:9,model:7,
        request:'Show details',visible:true,foreground:true,exclusive:true,noSensitiveControls:true,authorized:true,unconsumed:true,captureAllowed:true}
    assert.equal(eligible(bound,bound,22),true)
    for(const key of ['nonce','process','hwnd','windowId','dpi','frame','sha256','display','model','request','visible','foreground','exclusive','noSensitiveControls','authorized','unconsumed','captureAllowed']){
        assert.equal(eligible(bound,{...bound,[key]:false},22),false,key)
    }
    for(const age of [-1,30001,NaN])assert.equal(eligible(bound,bound,age),false)
    console.log('PASS synthetic geometry and negative controls, 12 malformed predictions, 20 invalidated leases. No model tested.')
}
if(mode==='--self-test')selftest()
else if(mode==='--batch'){
    const raw=readFileSync(0,'utf8').replace(/^\uFEFF/,'').trim()
    if(raw.length>32768)throw Error('batch size')
    const lines=JSON.parse(raw)
    if(!Array.isArray(lines)||lines.length!==fixtures.length||!lines.every(line=>typeof line==='string'))throw Error('expected one per frame in order as raw responses as JSON strings')
    const results=lines.map((line,i)=>score(frame(String(i+1).padStart(2,'0')),line))
    console.log(JSON.stringify({results,passed:results.filter(x=>x.ok).length,total:results.length}))
    if(results.some(x=>!x.ok))process.exitCode=1
}else{
    const result=score(frame(mode),response)
    console.log(JSON.stringify(result))
    if(!result.ok)process.exitCode=1
}
