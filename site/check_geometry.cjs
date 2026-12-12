// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const assert=require('node:assert/strict');
const vm=require('node:vm');
const source=require('node:fs').readFileSync(require('node:path').join(__dirname,'site.js'),'utf8');
const start=source.indexOf("const canvas = find('canvas')");
const end=source.indexOf('function tick(',start);
assert(start>=0 && end>start,'Scene boundaries changed');

// Interpret the renderer's polygon paths, dots and Canvas 2D transform stack.
// Background light intentionally extends beyond the bitmap.
class Path2D {
  constructor(path){
    if(path===undefined){this.vertices=[];return;}
    assert(/^M[-.\d ]+(?:L[-.\d ]+)+Z$/.test(path),'Expected an absolute polygon');
    this.vertices=path.slice(1,-1).split('L').map(pair=>pair.trim().split(/\s+/).map(Number));
  }
  moveTo(x,y){assert(Number.isFinite(x)&&Number.isFinite(y));}
  arc(x,y,r,begin,end){
    assert(r>=0 && Math.abs(end-begin)>=2*Math.PI-1e-9,'Expected a full circle');
    this.vertices.push([x,y,r]);
  }
}
const gradient=()=>({addColorStop(){}});
const stack=[];
let matrix,left,top,right,bottom,dots=0;
function include(path,r=0){
  const [a,b,c,d,e,f]=matrix;
  const sx=Math.hypot(a,c),sy=Math.hypot(b,d);
  for(const [x,y,radius=0] of path.vertices){
    if(radius>0)dots++;
    const rx=(r+radius)*sx,ry=(r+radius)*sy;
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
  stroke(path){assert.equal(this.lineJoin,'round');include(path,this.lineWidth/2);},
  fillRect(){},createLinearGradient:gradient,createRadialGradient:gradient
};
const canvas={getContext:()=>ctx,addEventListener(){}};
const stage={offsetHeight:1064,getBoundingClientRect:()=>({top:64-1064*stage.target})};
const elements={canvas,'.stageWrap':stage,'.hero':{offsetHeight:64}};
const scene=vm.runInNewContext(source.slice(start,end)+`
  ({initialLoop:loop,render(seconds,target,infinity,turn=0){
    clock=seconds; loop=infinity;
    yaw=turn; tilt=Math.sin(turn)*1.2;
    influence=turn ? 1 : 0;
    cursor=[.5+.29*Math.sin(turn),.5+.3*Math.cos(turn)];
    if(target){
      stage.target=target;
      for(let n=0;n<100;n++) advance(.025);
    }
    resize();
    resetScene();
  }})`,{find:s=>elements[s]??={},Path2D,devicePixelRatio:1,matchMedia:()=>({matches:false})});
const phases=[0,.22,.46,.77,1];
let worst={clearance:Infinity},count=0,clipped=0;
for(const [width,height] of [[320,222],[390,338],[600,370],[768,399],[1024,335],[1440,459],[1920,551]]){
  Object.assign(canvas,{clientWidth:width,clientHeight:height});
  for(const time of [0,.8,2,3.5,5,8,13,21])for(const turn of [0,time+.31]){
    const signatures=new Set();
    for(const infinity of [false,true])for(const progress of phases){
      scene.render(time,progress,infinity,turn);
      assert(stack.length===0 && left<right && top<bottom,'Empty or invalid geometry');
      const clearance=Math.min(left,top,canvas.width-right,canvas.height-bottom);
      if(clearance<worst.clearance)worst={width,height,time,turn,infinity,progress,clearance,left,top,right,bottom};
      if(clearance<0)clipped++;
      count++;
      if(!infinity || progress===0)signatures.add([left,top,right,bottom].map(v=>v.toFixed(3)).join());
    }
    assert.equal(signatures.size,phases.length+1,'Expected distinct matched-time scene bounds');
  }
}
console.log(JSON.stringify({initialLoop:scene.initialLoop,count,clipped,dotPaints:dots,worst}));
assert(dots>0,'No circular dots were painted');
assert.equal(scene.initialLoop,false,'Expected initial trefoil');
assert.equal(clipped,0,'Cursor outline escaped canvas');
