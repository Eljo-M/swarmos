// SPDX-License-Identifier: MIT
'use strict'
const assert=require('node:assert/strict')
const {check}=require('../ui/intent-guard')
const {parse}=require('../ui/intents')
for(const input of [
 'Find two pictures of puffins and make sure the same set contains exactly seven photos.',
 'Show four images of pine forests, but ensure the collection has 8 pictures in total.',
 'Find 3 papers about wind turbines, but the same set should contain 5 papers.',
 'Show 1 image of otters. Verify that the set contains exactly 3 images.',
 'Find 3 photos of whales but make sure there are exactly 6 of them.',
]){
 const out=check(input)
 assert.equal(out?.kind,'clarify',input)
 assert.equal(out.choices.length,2,input)
 const [one,two]=out.choices.map(v=>parse(v.text))
 assert.equal(one.query,two.query,input)
 assert.notEqual(one.count,two.count,input)
 assert.equal(check(out.choices[0].text),null,input)
}
for(const input of [
 'Write a team summary and handle the other thing we discussed.',
 'Draft a strategy, then take care of the rest.',
 'Build a website and deal with what we agreed earlier.',
 'Collect seven pictures of bunnies, then do the usual stuff.',
]){
 const out=check(input)
 assert.equal(out?.kind,'clarify',input)
 assert.equal(out.choices.length,1)
 assert(!out.choices[0].text.includes(' and '))
}
for(const input of ['Find 3 pictures of goats, but don’t open Paint.', 'Show two photos of the Alps without launching Edge', 'Find 4 photos of trees. Never start a text editor.']){
 const out=check(input)
 assert.equal(out?.kind,'restricted',input)
 assert.equal(parse(out.text).kind,'gallery')
 assert(!/edge|paint|editor/iu.test(out.text))
}
for(const input of ['Find 4 photos of the Alps without using the internet','Find three pictures of barns but do not use a cloud API']){
 const out=check(input)
 assert.equal(out?.kind,'clarify',input)
 assert.deepEqual(out.choices,[])
}
for(const input of [
 'Find 3 photos of goats and get 6 pictures of seals.',
 'Find 7 photos of foxes and 3 of rabbits.',
 'Find two photos of lynx and check that the set contains exactly two pictures.',
 'Find 3 images of roses and make sure the same set has 6 papers.',
 'Enter Find 3 pictures of whales but there are exactly 4 photos.',
 'Type in Notepad: Find two pictures of owls and do the rest.',
 'Describe what you would do if asked to find 3 photos but make sure there are 4 photos.',
 'Write an email with the subject "Find two photos of ducks" and leave it unsent.',
 'Draft a memo with subject ‘Find three photos and do the rest.’',
 'Find three pictures of ducks and open Calculator.',
 undefined,null,[],false,'','a'.repeat(3000)
])assert.equal(check(input),null,String(input).slice(0,120))
console.log('Prompt clarification scope and safe editable choices passed.')
