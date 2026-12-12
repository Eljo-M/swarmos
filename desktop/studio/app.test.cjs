const assert=require('node:assert/strict')
const {test}=require('node:test')
const {arrange,tray}=require('./app.js')
test('one tray fits its own footprint',()=>{
 const p={width:tray.width,depth:tray.depth,border:0,spacing:0}
 assert.equal(arrange(p).count,1)
 assert.equal(arrange({...p,border:1}).count,0)
})
test('the rotated orientation can fit more trays',()=>{
 const fit=arrange({width:120,depth:180,border:0,spacing:0},{width:90,depth:60})
 assert.equal(fit.rotated,true)
 assert.equal(fit.count,4)
})
test('gaps are between adjacent footprints only',()=>{
 assert.equal(arrange({width:205,depth:205,border:1,spacing:3},{width:100,depth:100}).count,4)
})
test('unsafe sizes and negatives fail',()=>{
 for(const width of [Infinity,0,3000,100.5])assert.throws(()=>arrange({width,depth:256,border:0,spacing:3}),RangeError)
})
