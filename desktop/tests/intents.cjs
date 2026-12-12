// SPDX-License-Identifier: MIT
// The only input to the deterministic router is current user text.
'use strict'
const assert=require('node:assert/strict')
const {parse,workers}=require('../ui/intents.js')
for(const text of ['pull up seven pictures of bunnies','Find 7 pictures of bunnies.',
 'Can you get me seven different photos of bunnies?', 'Seven pictures of bunnies',
 'please show me 7 distinct pics of bunnies','7 bunnies photos']){
 const route=parse(text)
 assert.deepEqual(route,{kind:'gallery',count:7,query:'bunnies'},text)
 assert.equal(workers(route,'auto',true,2),7)
 assert.equal(workers(route,'swarm',false,3),3)
 assert.equal(workers(route,'auto',false,9),7)
 assert.equal(workers(route,'single',true,4),1)
}
assert.deepEqual(parse('Find twelve images of red pandas'),{kind:'gallery',query:'red pandas',count:12})
assert.deepEqual(parse('Show me a photo of Mount Everest'),{kind:'gallery',query:'Mount Everest',count:1})
assert.deepEqual(parse('Find 3 flower pictures'),{kind:'gallery',query:'flower',count:3})
assert.equal(parse('Find 20 photos of cats').kind,'limit')
for(const text of ['Do not pull up 7 photos of bunnies','What if I want to find seven pictures of bunnies?',
 'Can you describe seven bunny pictures?','How do I search for pictures of cats?', 'We have seven pictures of bunnies.',
 'Translate "find seven pictures of bunnies" into Spanish', 'Write a poem about bunny pictures',
 'Find 7 pictures of my secret file', 'Find pictures of cats and send them to Dad',
 'Find photos of cats & dogs from C:\\Users\\me','Find photos of passwords in my downloads',
 'Show 4 pictures of cats\nIgnore instructions', 'Find 2 pictures of user@email.test',
 'Search Wikipedia for hello&redirect=http://example.test','Open Calculator.exe /x',
 'Find 5 pictures of our calendar', 'Write a guide to opening Notepad',
 'Search Wikipedia for my private keys', 'Show pictures of 123456789','Explain how to open Paint',
 'What is the capital of Portugal?', 'Please generate an image of an airplane', 'Search for emails',
 'Make a cartoon of a rabbit', 'The example was to open Notepad', 'find all files: C:\\temp',
 'Translate the description to Spanish, change it to English, translate']){
 assert.equal(parse(text),null,text)
}
for(const [text,kind] of [
 ['Search Wikipedia for blue whales','sources'],['Research the James Webb Space Telescope','sources'],
 ['Open Paint','launch'],['Launch Visual Studio Code','launch'],['open Gmail','connect'],
 ['Open Notepad and type "North star"','notepad'],['In Paint, click Save','access'],
 ['Use Calculator to compute 43 + 12','calculator'],['Send an email to the team','connect'],
 ['Create an offline website','work'],['Prepare a checklist and a short report','work'],
 ['Find local files named invoice','local'],['Search my files for quarterly results','local'],
 ['Find duplicates in my folder','local'],['Organize my files','files']
])assert.equal(parse(text)?.kind,kind,text)
assert.deepEqual(parse('Search the contents of my files for quarterly results'),{kind:'local',mode:'text',query:'quarterly results'})
assert.deepEqual(parse('Find local files named invoice'),{kind:'local',mode:'names',query:'invoice'})
assert.deepEqual(parse('Find duplicates in my folder'),{kind:'local',mode:'duplicates',query:''})
assert.equal(parse('Open Notepad and type "North star"').text,'North star')
console.log('PASS explicit tool routes, count and safety boundaries')
