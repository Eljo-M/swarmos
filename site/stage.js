// SPDX-License-Identifier: MIT
// The interactive mark is brand artwork. No part of it replays agent activity.
'use strict';
(()=>{
 const shell=find('.visual'),toggle=find('#stageStyle');
 const handsCanvas=find('.handLayer'),lightCanvas=find('.lightLayer');
 let hands,light,usable=false;
 function illuminate(event){
  if(event&&!animate)return;
  light?.hit(event);
  stageAim=event?1:0;
  stageSide=event?.side==='right'?-1:1;
  if(event)manual=null;
  shell.classList.toggle('contact',!!event);
 }
 function mode(full){
  document.body.classList.toggle('cinematic',full);
  cinema=full;
  find('meta[name="theme-color"]').content=full?'#050a14':dark.matches?'#081122':'#f8f9f6';
  if(full&&!hands){
   try{
    if(!handsCanvas.getContext('webgl2',{alpha:true,antialias:true,depth:true,powerPreference:'low-power'}))throw Error('3D unavailable');
    usable=true;
    light=window.SwarmLight?.(lightCanvas);
    hands=window.SwarmHands?.(handsCanvas,{surface:shell,keys:true,onHit:illuminate,onTips:t=>light?.setTips(t)});
   }catch{usable=false;light?.destroy();hands?.destroy();light=hands=null}
  }
  if(!full){stageGlow=stageAim=0;illuminate(null)}
  hands?.setProgress(Number(full));
  light?.setProgress(Number(full));
  resize();update();
 }
 function syncControls(enabled){
  const interactive=usable&&hands&&enabled;
  const label=cinema?'Switch to minimal view':interactive?'Show interactive hands':'Show dark stage';
  toggle.title=label;toggle.setAttribute('aria-label',label);
  if(cinema&&interactive){
   shell.tabIndex=0;
   shell.setAttribute('role','group');
   shell.setAttribute('aria-label','Pointing hands. Hover over a hand or use left and right arrows to light the knot. Escape releases it.');
  }else{
   shell.removeAttribute('tabindex');
   shell.removeAttribute('role');
   shell.removeAttribute('aria-label')
  }
 }
 handsCanvas.addEventListener('webglcontextlost',()=>{usable=false;syncControls(false);illuminate(null);light?.setProgress(0)});
 handsCanvas.addEventListener('webglcontextrestored',()=>{usable=true;syncControls(animate);light?.setProgress(Number(cinema))});
 window.onStageMotion=enabled=>{
  syncControls(enabled);
  hands?.setPaused(!enabled);light?.setPaused(!enabled);
  if(!enabled)illuminate(null)
 };
 shell.addEventListener('keydown',e=>{
  if(e.key==='Escape')illuminate(null)
 });
 toggle.addEventListener('click',()=>mode(!cinema));
 mode(true);

 // Group detailed experiments close to the evidence they explain. Opening
 // a deep link exposes its contents immediately, including with Back/Forward.
 const reveal=target=>{
  for(let n=target;n;n=n.parentElement)if(n.tagName==='DETAILS')n.open=true;
 };
 for(const link of document.querySelectorAll('a[href^="#"]')){
  link.addEventListener('click',e=>{
   if(!e.ctrlKey&&!e.shiftKey&&!e.altKey&&!e.metaKey)reveal(document.getElementById(link.hash.slice(1)))
  },true)
 }
 function locate(){
  const target=document.getElementById(location.hash.slice(1));
  if(!target?.closest('details'))return;
  reveal(target);target.scrollIntoView({block:'start',behavior:'instant'});
 }
 window.addEventListener('hashchange',locate);
 locate();
})();
