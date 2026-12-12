// SPDX-License-Identifier: MIT
// The only input to the deterministic router is current user text.
'use strict'
const assert=require('node:assert/strict')
const {parse,workers}=require('../ui/intents.js')
for(const s of ['Reconcile statements','Reconcile statement and ledger','Match a PDF statement to an Excel ledger','Please reconcile a bank statement against the CSV ledger'])
 assert.deepEqual(parse(s),{kind:'reconcile'})
for(const s of ['Explain how to reconcile statements','Reconcile statements and send the email','Do not match my statement against a ledger'])
 assert.notEqual(parse(s)?.kind,'reconcile')
const thermometer='Build a temperature converter web app. Enter a Celsius number, press Convert and show Fahrenheit as a number without units. Test 20 degrees.'
assert.deepEqual(parse(thermometer),{kind:'lab',goal:thermometer})
for(const s of ['Do not '+thermometer,'Build a calculator web app without review','Open Paint without units','Find seven pictures of landscapes without units',
 thermometer+' Then send the results.',thermometer+' Download data from https://test.invalid',thermometer+' Never open a file.'])
 assert.equal(parse(s),null,s)
for(const goal of ['Build me a countdown timer app','Make a small budgeting app that calculates daily spend','Build and test a flash card web app'])
 assert.deepEqual(parse(goal),{kind:'lab',goal})
for(const input of ['Create an iPhone timer app','Build a desktop timer app','Build a finance app with login','Make a new app icon','Create a mobile app'])
 assert.notEqual(parse(input)?.kind,'lab',input)
for(const input of ['Find seven pictures of bunnies and summarize three papers about rabbit welfare',
 'Find two images of rabbits and summarize them','Search Wikipedia for rabbits and prepare a report',
 'Deep research on solar panels and draft a note','Find pictures of rabbits plus describe three papers'])
 assert(!['gallery','research','sources','parallel'].includes(parse(input)?.kind),input)
assert.equal(parse('Find photos of black and white pandas').query,'black and white pandas')
for(const input of ['Open Paint and Calculator, then arrange them side by side','Launch Paint and Calculator side by side','Open Paint and Calculator and tile the windows'])
 assert.deepEqual(parse(input),{kind:'launch',apps:['Paint','Calculator'],query:'Paint and Calculator',arrange:true})
for(const input of ['Open Paint and Calculator and tile them then type hello','Open Paint and a private file side by side','Explain how to open Paint and Calculator side by side'])
 assert(!parse(input)?.arrange,input)
for(const goal of ['Build me an app that compares two numbers','Build and test a responsive web app','Please create a web page for a club','Create a seed sorting website','Make a small interactive app to count votes']){
 assert.deepEqual(parse(goal),{kind:'lab',goal},goal)
}
for(const goal of ['Explain how to build me an app','Do not create an app','Build a Windows app','Build me an app and send it','Build a website for https://test.invalid','Build an app with a database','Tell the team “build me an app”','Make a chart','Create an appointment on Monday']){
 assert.notEqual(parse(goal)?.kind,'lab',goal)
}
for(const text of ['Compare open windows','Inspect Paint and Calculator','Compare Word, Excel and PowerPoint',
 'Please inspect my two open apps','Check these apps: Trace Desk and CAD Editor',
 'Compare controls in Bambu Studio and VS Code side by side','Compare my running applications in parallel']){
 assert.deepEqual(parse(text),{kind:'readers'},text)
}
for(const text of ['Compare cats and dogs','Compare Windows and Linux','Compare open windows and send screenshots',
 'Compare apps: Paint and change colors','Inspect Paint and open Calculator','Inspect Paint and Paint',
 'Inspect two apps and type hello','Do not inspect Paint and Calculator','Compare five windows',
 'Explain how to inspect Paint and Calculator','Check my calendar and send an email','Compare apps: file.exe and Paint']){
 assert.notEqual(parse(text)?.kind,'readers',text)
}
for(const s of ['Arrange windows','Please tile my open windows side by side','Can you arrange the visible windows?'])
 assert.deepEqual(parse(s),{kind:'arrange'},s)
for(const s of ['Arrange the launch', 'Do not arrange windows','Explain how to tile windows','Arrange windows and type hello','Type "Arrange windows" in Notepad'])
 assert.notEqual(parse(s)?.kind,'arrange',s)
assert.equal(parse('Inspect open windows').kind,'access')
assert.deepEqual(parse('Deep research on solar photovoltaic energy'),{kind:'research',query:'solar photovoltaic energy',count:30})
assert.deepEqual(parse('Find 30 papers about wind energy'),{kind:'research',query:'wind energy',count:30})
assert.deepEqual(parse('Compare 8 scientific articles on star formation'),{kind:'research',query:'star formation',count:8})
assert.equal(parse('Find 61 journal articles about wind energy').kind,'limit')
assert.equal(parse('Do deep research into my passwords'),null)
assert.equal(parse('Conduct deep research on cats and then post it'),null)
for(const address of ['https://example.org','https://docs.python.org/how-to','https://docs.python.org/never.html.','https://docs.python.org/path!','https://docs.python.org/read?']){
 assert.deepEqual(parse('Please read '+address),{kind:'web',urls:[address]})
}
assert.deepEqual(parse('Read this page: https://example.org/a and https://example.org/b'),{kind:'web',urls:['https://example.org/a','https://example.org/b']})
for(const input of ['Do not read https://example.org/','Read https://example.org/ then send an email','Read https://example.org/a for me','Compare https://a.co https://b.co https://c.co https://d.co https://e.co']){
 assert.equal(parse(input),null,input)
}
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
assert.deepEqual(parse('Could you dig up a few photos that show what a red panda looks like?'),{kind:'gallery',count:3,query:'red panda'})
assert.deepEqual(parse('I need you to get three pictures showing Norwegian fjords for my geography class.'),{kind:'gallery',count:3,query:'Norwegian fjords'})
assert.deepEqual(parse('Find five photos of garden paths for our presentation'),{kind:'gallery',count:5,query:'garden paths'})
assert.equal(parse('Find four photos of my relatives for a school project'),null)
assert.equal(parse('Settle a $200 invoice for our team.').kind,'connect')
assert.equal(parse('Settle a debate about cats'),null)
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
for(const [input,apps] of [
 ['Open Paint and Notepad',['Paint','Notepad']],['Open paint and chrome',['paint','chrome']],
 ['Open Chrome, Firefox and Edge',['Chrome','Firefox','Edge']],
 ['Please open the following apps: Word, Paint and Excel',['Word','Paint','Excel']],
 ['Launch Notepad++, Word, VS Code & PowerPoint',['Notepad++','Word','VS Code','PowerPoint']]
]){
 const parsed=parse(input)
 assert.equal(parsed.kind,'launch')
 assert.deepEqual(parsed.apps,apps)
}
for(const input of ['Open Paint and Paint','Open Paint and PowerShell','Open Paint and Notepad --help',
 'Open Paint and Excel and then save a copy','Launch Paint, Excel, Notepad, Calculator, Word',
 'Open Paint and Notepad\u200b','Open Paint and https://example.com','Open Paint and C:\\Note.txt']){
 assert(!parse(input)?.apps,input)
}
for(const input of ['Open Notepad and type hello, then open Calculator and calculate 19+4',
 'Type hello in Notepad, then open Calculator','Run Calculator and open Notepad',
 'Open Notepad and type hello then delete the file','Launch Paint and use Calculator',
 'Open Paint and click File then open Calculator','Check my inbox and summarize it in Word',
 'Open Word, calculate 23+7 in Calculator and post a summary to Slack','Find 3 pictures of geese and open Paint',
 'Open Notepad and type "hello", then open Paint','Use Calculator and calculate 43 + 12, then open Paint']){
 assert.deepEqual(parse(input),{kind:'queue'},input)
}
for(const input of ['Open Notepad and type “hello and open Paint”',"Open Notepad and type 'hello and open Paint'",
 'Open Notepad and type "hello and open Paint".'])assert.deepEqual(parse(input),{kind:'notepad',text:'hello and open Paint'})
assert.deepEqual(parse('Open Notepad and type:\nhello\nthen open Paint'),{kind:'notepad',text:'hello\nthen open Paint'})
assert.deepEqual(parse('Open Notepad and type “Do not open Paint and close Word”'),{kind:'notepad',text:'Do not open Paint and close Word'})
assert.deepEqual(parse('Type hello in Notepad'),{kind:'notepad',text:'hello'})
// Multiple operations need an editable plan even without a named Windows app.
for(const input of ['Search my files for invoices and create a checklist',
 'Design a device, draft a schedule, and amend the manual',
 'Bring up three photos of desert flowers, then launch Clock',
 'Dig up six images of sea turtles, then open Paint',
 'Create a scale mockup, prepare a cost estimate, and revise the agenda',
 'Find five papers about grasses then compile a cited presentation',
 'Collect studies on biodiversity, then prepare a short report',
 'Find five photos of kingfishers and compare the results',
 'Locate my files named notes and find 2 pictures of pelicans',
 'Find duplicate files in my folder, then make a checklist',
 'Find 8 papers on oyster reefs, then create a cited slide deck',
 'Deep research on solar panels and draft a note',
 'Prepare a brief and search the folder for receipts',
 'Open Paint and draw a tree', 'Open Paint, then export a screenshot',
 'Open Paint then sketch a cloud', 'Find 2 photos of spruce then crop them',
 'Use Calculator to compute 5 × 9, then put that number in Notepad',
 'Please calculate 1 + 2 in Calculator then type the result in Notepad',
 'Open Calculator and calculate 9 - 4, then open Notepad and type it',
 'Calculate 998+1 in Calculator and paste its value into Notepad']){
 assert.deepEqual(parse(input),{kind:'queue'},input)
}
for(const value of ['the result','it','the previous answer','the output','the summary','these findings']){
 assert.equal(parse('Type '+value+' in Notepad').kind,'limit')
 assert.deepEqual(parse('Type “'+value+'” in Notepad'),{kind:'notepad',text:value})
}
for(const input of ['Do not search my files and create a checklist',
 'How do I find studies and draft a report?', 'Translate "Find images and create a brief"',
 'Find photos of lakes and rivers','Find papers on cats and dogs','Create a report and a checklist',
 'Find files under C:\\Personal and draft a report',
 'Find personal files and then email user@example.invalid','Find photos of mountains and send them to Dad']){
 assert.notEqual(parse(input)?.kind,'queue',input)
}
assert.deepEqual(parse('Write “hello and open Paint” in Notepad.'),{kind:'notepad',text:'hello and open Paint'})
assert.deepEqual(parse('Use Calculator and calculate 43 + 12'),{kind:'calculator',expr:'43 + 12'})
for(const input of ['Explain how to open Paint and Notepad','Open C:\\Private then open Paint',
 'Translate "Open Paint and Notepad"','Open Notepad and type hello, then open C:\\Users\\me',
 'Open Paint and then open https://example.test','What if I open Notepad then open Paint?'])assert.equal(parse(input),null,input)
assert.deepEqual(parse('Find three pictures of otters and research otter habitats'),{kind:'parallel',count:5,
 jobs:[{tool:'photos',query:'otters',count:3},{tool:'research',query:'otter habitats',count:30}]})
assert.deepEqual(parse('In parallel, find 2 pictures of geese and four of swans.'),
 {kind:'parallel',count:6,jobs:[{tool:'photos',query:'geese',count:2},{tool:'photos',query:'swans',count:4}]})
assert.deepEqual(parse('Can you pull up seven pictures of bunnies, get three pictures of foxes, and find 5 papers about biodiversity?'),
 {kind:'parallel',count:12,jobs:[{tool:'photos',query:'bunnies',count:7},{tool:'photos',query:'foxes',count:3},
    {tool:'research',query:'biodiversity',count:5}]})
assert.equal(parse('Find 2 pictures of otters and then research otter habitats')?.kind,'queue')
assert.deepEqual(parse('Find pictures of cats and dogs'),{kind:'gallery',query:'cats and dogs',count:4})
for(const query of ['Find four pictures of dogs plus 9 pictures of chinchillas',
 'Find 31 papers on algae; find 32 papers on blight',
 'Find 2 pictures of bunnies and find two pictures of Bunnies'])assert.equal(parse(query)?.kind,'limit',query)
for(const query of ['Find pictures of dogs and research my passwords','Find two pictures of bees and research https://invalid.test',
 'Translate "Find pictures of otters and research otters".','Find photos of otters, and search for my account',
 'Research bees and study the same subject','Send 3 photos of dogs and research bears',
 'Find pictures of bears and post them elsewhere','Find five photos of bats and find private files',
 'Find five photos of bats then find 3 photos of birds','Do not get 4 photos of bees and research bees'])
 assert.notEqual(parse(query)?.kind,'parallel',query)
console.log('PASS explicit tool routes, concurrent public plans, count and safety boundaries')
