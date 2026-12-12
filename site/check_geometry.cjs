// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const assert=require('node:assert/strict');
const vm=require('node:vm');
const source=require('node:fs').readFileSync(require('node:path').join(__dirname,'site.js'),'utf8');
const start=source.search(/const canvas = find\('(?:canvas|\.weave|canvas\.weave)'\)/);
const end=source.indexOf('function tick(',start);
assert(start>=0 && end>start,'Scene boundaries changed');

// Interpret every closed mini-cursor and the Canvas 2D transform stack.
// A real arrow must have a stem and both notches, even at mobile scale.
class Path2D {
  constructor(){this.vertices=[];this.start=null;}
  moveTo(x,y){
    assert.equal(this.start,null,'Open contour');
    this.start=this.vertices.length;
    this.lineTo(x,y);
  }
  lineTo(x,y){
    assert(this.start!==null && Number.isFinite(x) && Number.isFinite(y));
    this.vertices.push([x,y]);
  }
  closePath(){
    const start=this.start, points=this.vertices;
    assert(start!==null && points.length-start===7,'Expected seven cursor corners');
    let positive=0;
    for(let i=0;i<7;i++){
      const a=points[start+i],b=points[start+(i+1)%7],c=points[start+(i+2)%7];
      const cross=(b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]);
      assert(Math.abs(cross)>1e-6,'Degenerate cursor corner');
      if(cross>0)positive++;
    }
    assert.equal(positive,5,'Missing a notched cursor shoulder');
    this.start=null;
  }
}
const stack=[];
let matrix,left,top,right,bottom,cursors=0,outlines=0;
function include(path,r=0){
  assert.equal(path.start,null);
  const [a,b,c,d,e,f]=matrix;
  const sx=Math.hypot(a,c),sy=Math.hypot(b,d);
  const rx=r*sx,ry=r*sy;
  if(r>0)outlines+=path.vertices.length/7;
  else cursors+=path.vertices.length/7;
  for(const [x,y] of path.vertices){
    const u=a*x+c*y+e,v=b*x+d*y+f;
    left=Math.min(left,u-rx);right=Math.max(right,u+rx);
    top=Math.min(top,v-ry);bottom=Math.max(bottom,v+ry);
  }
}
const ctx={
  clearRect(){assert.equal(stack.length,0);matrix=[1,0,0,1,0,0];left=top=Infinity;right=bottom=-Infinity;},
  save(){stack.push(matrix);},restore(){matrix=stack.pop();},
  translate(x,y){const [a,b,c,d,e,f]=matrix;matrix=[a,b,c,d,e+a*x+c*y,f+b*x+d*y];},
  scale(x,y){const [a,b,c,d,e,f]=matrix;matrix=[a*x,b*x,c*y,d*y,e,f];},
  rotate(t){
    const [a,b,c,d,e,f]=matrix,s=Math.sin(t),k=Math.cos(t);
    matrix=[a*k+c*s,b*k+d*s,c*k-a*s,d*k-b*s,e,f];
  },
  fill(path){include(path);},
  stroke(path){assert.equal(this.lineJoin,'round');include(path,this.lineWidth/2);}
};
const canvas={getContext:()=>ctx,addEventListener(){}};
const stage={offsetHeight:1000,target:0,getBoundingClientRect:()=>({top:-770*stage.target})};
const elements={canvas,'.weave':canvas,'canvas.weave':canvas,'.stageWrap':stage,'#shape':{setAttribute(){}}};
const scene=vm.runInNewContext(source.slice(start,end)+`
  ({initialLoop:loop,render(seconds,target,infinity,turn=0,full=false){
    clock=seconds; loop=infinity; form=infinity?0:1;
    progress=rate=velocity=0;
    cinema=full;stage.target=target;
    stageGlow=stageAim=full&&turn?1:0;
    stageSide=turn<5?1:-1;
    yaw=turn; tilt=Math.sin(turn)*1.2;
    influence=turn ? 1 : 0;
    cursor=[.5+.29*Math.sin(turn),.5+.3*Math.cos(turn)];
    aim=turn?cursor:null;
    if(target){
      for(let n=0;n<100;n++) advance(.025);
    }
    resize();
    return position();
  }})`,{find:s=>elements[s]??={},Path2D,devicePixelRatio:1,matchMedia:()=>({matches:false})});
const phases=[0,.22,.46,.77,1];
let worst={clearance:Infinity},count=0,clipped=0;
for(const [width,height,full=false] of [[320,222],[390,338],[600,370],[768,399],[1024,335],[1440,459],[1920,551],
  [118,118,true],[148,148,true],[271,271,true],[353,353,true],[452,452,true],[534,534,true]]){
  Object.assign(canvas,{clientWidth:width,clientHeight:height});
  for(const time of [0,.8,2,3.5,5,8,13,21])for(const turn of [0,time+.31]){
    const signatures=new Set();
    // The hand holds the loop while progress is below .5. Sample above
    // that threshold for the five *different* geometries under contact.
    const samples=full&&turn?[0,.51,.65,.81,1]:phases;
    for(const infinity of [false,true])for(const progress of samples){
      const before=cursors;
      const actual=scene.render(time,progress,infinity,turn,full);
      assert(Math.abs(progress-actual)<1e-6,'Stage scroll parameter did not reach its intended pose');
      assert.equal(cursors-before,width<490?1200:3570,'Missing cursor in a formation');
      assert(stack.length===0 && left<right && top<bottom,'Empty or invalid geometry');
      const clearance=Math.min(left,top,canvas.width-right,canvas.height-bottom);
      if(clearance<worst.clearance)worst={width,height,time,turn,infinity,progress,full,clearance,left,top,right,bottom};
      if(clearance<0)clipped++;
      count++;
      if(!infinity || progress===0)signatures.add([left,top,right,bottom].map(v=>v.toFixed(3)).join());
    }
    assert.equal(signatures.size,phases.length+1,'Expected distinct matched-time scene bounds');
  }
}
console.log(JSON.stringify({initialLoop:scene.initialLoop,count,clipped,cursors,outlines,worst}));
assert(cursors>0 && outlines>0,'Missing cursors or focus outlines');
assert.equal(scene.initialLoop,false,'Expected initial trefoil');
assert.equal(clipped,0,'Cursor outline escaped canvas');
