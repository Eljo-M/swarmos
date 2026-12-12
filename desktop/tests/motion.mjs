// SPDX-License-Identifier: MIT
// Offline regression checks. Run with node desktop/tests/motion.mjs from the repository root.
// The web test runs the actual paint/listener logic against synthetic coordinates and a canvas spy.
// Native checks inspect source and sample a mathematical model. Real frame timing requires a live test.
import fs from 'node:fs'
import vm from 'node:vm'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
const load=p=>fs.readFileSync(new URL('../'+p,import.meta.url),'utf8').replace(/\r/g,'')
const cs=load('windows/Actions.cs'), js=load('ui/app.js')
const digest=s=>createHash('sha256').update(s).digest('hex').slice(0,16)
const compact=s=>s.replace(/\s/g,'')
const results={
  code:{windows:digest(cs),web:digest(js)},
  pass:[],
  failure:[]
}
function check(name,fn){
  try{
    fn()
    results.pass.push(name)
  }catch(e){
    results.failure.push(name+' — '+e.message)
  }
}
function part(s,a,b){
  const start=s.indexOf(a),end=s.indexOf(b,start+a.length)
  assert(start>=0&&end>start,'Source layout changed, update extraction for '+a)
  return s.slice(start,end)
}
const advance=part(cs,'public bool Advance(long now)','public void Finish')
const tick=part(cs,'public void Tick(long now)','public void Checked')
const paint=part(js,'let raf','const guest=')
check('No Win32 cursor shown before first measured target',()=>{
  const start=compact(advance)
  assert(start.includes('if(phase!=0)cursor.Tick(now);'),'Beacon.Tick can show a pointer before its first target')
  assert.match(start,/if\(now<due\)returnfalse;.*cursor\.Aim\(/)
  assert(start.includes('cursor.Aim(p,now,0);'),'first contact must have zero travel time')
})
check('Occlusion stops the lane clock while a separate timeout continues',()=>{
  const loop=compact(part(cs,'if(!lanes.All(l=>l.Visible()))','if(done)break;'))
  assert.match(loop,/covered\.Restart\(\);clock\.Stop\(\);.*lane\.Hide\(\);/)
  assert.match(loop,/covered\.ElapsedMilliseconds>\d+.*continue;/)
  assert.match(loop,/covered\.Reset\(\);clock\.Start\(\);.*lane\.Advance\(now\)/)
  assert(!loop.includes('clock.Restart()'),'resume must preserve previous elapsed time')
})
check('Control identity and readback precede native note confirmation',()=>{
  const transitions=compact(advance)
  assert.match(transitions,/text\.AppendText\(.*text\.Refresh\(\);Ensure\(text\.Text==body\.Substring\(0,n\)\);.*WindowFromPoint\(p\)==text\.Handle.*Event\(i,"insert"/)
  assert.match(transitions,/WindowFromPoint\(savePoint\)==save\.Handle.*save\.PerformClick\(\);Ensure\(saved\);.*cursor\.Checked/)
  assert(compact(cs).includes('Ensure(File.ReadAllBytes(path).SequenceEqual(bytes)&&File.ReadAllText(path)==body);saved=true;'))
  assert(compact(cs).includes('Ensure(File.ReadAllBytes(path).SequenceEqual(data));saved=true;'))
})
check('Native leg is monotone with no lateral oscillation',()=>{
  const t=compact(tick)
  assert(t.includes('doublef=duration==0?1:PointerMotion.Ease((now-began)/(double)duration);'))
  assert(compact(cs).includes('t=Math.Max(0,Math.Min(1,t));returnt<.5?2*t*t:1-2*(1-t)*(1-t);'))
  assert(!/bend|arc|Next\(/.test(tick))
  for(const axis of ['X','Y']){
    assert(t.includes('Math.Round((destination.'+axis+'-source.'+axis+')*f)'),'unexpected axis interpolation')
  }
  const f=u=>u<.5?2*u*u:1-2*(1-u)**2
  assert.equal(f(0),0);assert.equal(f(1),1)
  const speeds=[]
  for(let k=1;k<=240;k++){
    const p=f(k/240),v=p-f((k-1)/240)
    assert(v>=0&&p<=1)
    speeds.push(v)
  }
  assert(speeds[0]<4e-5&&speeds.at(-1)<4e-5)
  for(let i=1;i<120;i++)assert(speeds[i]>=speeds[i-1]&&speeds[240-i]<=speeds[239-i])
  const segments=Array.from({length:6},(_,i)=>Number((446*(f((i+1)/6)-f(i/6))).toFixed(1)))
  assert.deepEqual(segments,[24.8,74.3,123.9,123.9,74.3,24.8])
})
check('Native timing follows operation, reference distance and display width',()=>{
  const source=compact(cs)
  assert(source.includes('Quick=200,Write=340,Review=460,Inspect=600;'))
  assert(source.includes('if(!animate||distance<=0||referenceMs<=0||displayWidth<=0)return0;'))
  assert(source.includes('doublereference=distance*1024.0/displayWidth;'))
  assert(source.includes('Math.Round(Math.Min(750,referenceMs*Math.Sqrt(reference/446.0)))'))
  assert(source.includes('PointerMotion.Duration(d,DisplayTarget.Active.Width,referenceMs,SystemInformation.IsMenuAnimationEnabled)'))
  const duration=(d,w,ref)=>Math.round(Math.min(750,ref*Math.sqrt(d*1024/w/446)))
  results.nativeExampleMs=[200,340,460,600].map(ref=>duration(446,1024,ref))
  assert.deepEqual(results.nativeExampleMs,[200,340,460,600])
  assert.equal(duration(892,2048,200),200)
  assert.equal(duration(1024,1024,600),750)
  assert.equal(duration(0,1024,600),0)
  assert(!/due=now\+(?:cursor\.Aim\([^;]+\)|duration)\+/.test(source),'extra wait after reaching a measured target')
})
function display(reduced=false){
  const cards=new Map(),events=[],roles={agent1:'A',agent2:'B',agent3:'C',agent4:'D'}
  let t=0,receive,frameCb,frameId=0
  const create=role=>{
    let x,y
    const g=new Proxy({
      translate(a,b){x=a;y=b},
      roundRect(dx,dy,w,h){events.push({type:'badge',role,t,x,y,X:x+dx,Y:y+dy,w,h})},
      arc(X,Y){events.push({type:'ring',role,t,x,y,X,Y})}
    },{get:(o,key)=>o[key]??(()=>{})})
    const c={role,foot:{},canvas:{getContext:()=>g},last:-1}
    cards.set(role,c);return c
  }
  const sandbox={
    cards,roles,seatInk:roles,epoch:0,busy:'Running editors',makeCard:create,
    performance:{now:()=>t},matchMedia:()=>({matches:reduced}),
    window:{__TAURI__:{event:{listen:(_,fn)=>{receive=fn}}}},
    Image:class{set src(_){this.onload()}},
    requestAnimationFrame:fn=>{frameCb=fn;return ++frameId}
  }
  vm.runInNewContext(paint,sandbox,{timeout:200,contextCodeGeneration:{strings:false,wasm:false}})
  return {cards,events,
    send(time,x,y,op='type',role='agent1',seq=(cards.get(role)?.last??-1)+1){
        t=time;receive({payload:{role,seq,frame:{op,x,y}}})
    },
    step(time){t=time;const fn=frameCb;frameCb=null;if(fn)fn(t)},
    scheduled:()=>!!frameCb
  }
}
check('WSL identical 100 ms endpoint at 60 Hz and 120 Hz',()=>{
  const run=hz=>{
    const d=display();d.send(0,0,60);d.step(0);d.send(0,500,60)
    for(let i=1;i<=hz/10;i++){d.send(i*1000/hz-0.2,500,60);d.step(i*1000/hz)}
    return d.cards.get('agent1').x
  }
  const a=run(60),b=run(120)
  assert(Math.abs(a-b)<0.5&&a>300,'position depends on decode frequency')
})
check('Live web agents respond to separate inputs with individual timing',()=>{
  const d=display()
  const roles=['agent1','agent2','agent3','agent4']
  for(const role of roles)d.send(0,60,40,'type',role)
  d.step(0)
  for(const role of roles)d.send(1,560,40,'type',role)
  d.step(1000/60)
  const positions=roles.map(role=>Math.round(d.cards.get(role).x))
  assert.equal(new Set(positions).size,4)
  assert(positions.every(x=>x>60&&x<560))
})
check('Stale position rejected, independent agents converge, idle callbacks stop',()=>{
  const d=display();d.send(0,10,40);d.send(0,60,100,'type','agent2');d.step(0)
  d.send(1,160,40);d.send(2,625,85,'type','agent1',0)
  for(let i=1;i<=60;i++)d.step(i*1000/60)
  assert.equal(d.cards.get('agent1').x,160)
  assert.equal(d.cards.get('agent2').x,60)
  assert(!d.scheduled())
})
check('Reduced motion has no animated travel or pulse',()=>{
  const d=display(true);d.send(0,10,60);d.step(0);d.send(1,380,40,'click');d.step(17)
  assert.equal(d.cards.get('agent1').x,380);assert(!d.events.some(e=>e.type==='ring'))
})
check('Rapid click → save never draws the first ring on the next target',()=>{
  const d=display();d.send(0,21,68,'click');d.step(0);d.step(16)
  d.send(30,592,24,'write')
  for(let i=2;i<=40;i++)d.step(i*1000/60)
  const ring=d.events.find(e=>e.type==='ring'&&e.X===592)
  assert(ring,'save pulse absent')
  assert(Math.hypot(ring.x-ring.X,ring.y-ring.Y)<4,'save ring starts before cursor arrives')
})
check('Save and edge badges stay on screen and leave the pointer tip clear',()=>{
  for(const [x,y] of [[592,24],[0,0],[647,0],[647,359],[0,359],[510,45],[511,45]]){
    const d=display();d.send(0,x,y,'write');d.step(0)
    const r=d.events.find(e=>e.type==='badge');assert(r)
    assert(r.X>=0&&r.Y>=0&&r.X+r.w<=648&&r.Y+r.h<=360,'badge clipped at '+[x,y])
    assert(!(r.X<=r.x&&r.X+r.w>=r.x&&r.Y<=r.y&&r.Y+r.h>=r.y),'badge covers tip at '+[x,y])
  }
})
console.log(JSON.stringify(results,null,2))
if(results.failure.length)process.exitCode=1
