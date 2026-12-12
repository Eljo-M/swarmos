// The first line of the generated file defines the approved part dimensions.
function arrange(plate,part=tray){
 const {width:w,depth:d,border:b,spacing:s}=plate
 if(![w,d,b,s].every(Number.isSafeInteger)||w<20||w>2000||d<20||d>2000||b<0||b>1000||s<0||s>200)throw RangeError('Check the plate settings.')
 const fit=(length,unit)=>Math.max(0,Math.floor((length-2*b+s)/(unit+s)))
 const grid=(x,y,rotated)=>{
  const columns=fit(w,x),rows=fit(d,y)
  return {columns,rows,count:columns*rows,rotated,x,y}
 }
 const first=grid(part.width,part.depth,false),other=grid(part.depth,part.width,true)
 return first.count>=other.count?first:other
}
if(typeof module!=='undefined'&&module.exports)module.exports={arrange,tray}
if(typeof document!=='undefined'){
 const get=id=>document.getElementById(id)
 const c=get('layout').getContext('2d')
 get('project').textContent=tray.title
 document.title=tray.title+' · Batch planner'
 get('dimensions').textContent=tray.width+' × '+tray.depth+' × '+tray.height+' mm per tray'
 function draw(){
  c.clearRect(0,0,1024,768)
  const inputs=['width','depth','border','spacing'].map(get)
  for(const field of inputs)field.setAttribute('aria-invalid',String(!field.validity.valid))
  const invalid=inputs.find(field=>!field.validity.valid)
  if(invalid){
   get('count').textContent='—'
   const label=invalid.labels[0].textContent.trim().replace(/ in mm$/,'')
   get('summary').textContent=label+' must be a whole number from '+invalid.min+' to '+invalid.max+' mm.'
   return
  }
  const plate=Object.fromEntries(['width','depth','border','spacing'].map(id=>[id,get(id).valueAsNumber]))
  const grid=arrange(plate)
  get('count').textContent=grid.count
  get('summary').textContent=grid.count?grid.columns+' across × '+grid.rows+' deep. '+(grid.rotated?'Turn each tray 90°.':'Keep the original orientation.'):'The tray does not fit with this border.'
  const scale=Math.min(980/plate.width,724/plate.depth)
  const left=(1024-scale*plate.width)/2,top=(768-scale*plate.depth)/2
  c.strokeStyle='#9ebfb1';c.lineWidth=3
  c.strokeRect(left,top,scale*plate.width,scale*plate.depth)
  c.strokeStyle='#e7fd9c';c.fillStyle='#30584e'
  c.lineWidth=Math.min(3,Math.max(1,scale))
  const taken=(n,size)=>n*size+(n-1)*plate.spacing
  const x0=(1024-scale*taken(grid.columns,grid.x))/2
  const y0=(768-scale*taken(grid.rows,grid.y))/2
  for(let j=0;j<grid.rows;j++)for(let i=0;i<grid.columns;i++){
   c.beginPath()
   c.roundRect(x0+i*scale*(grid.x+plate.spacing),y0+j*scale*(grid.y+plate.spacing),grid.x*scale,grid.y*scale,tray.radius*scale)
   c.fill();c.stroke()
  }
 }
 get('controls').addEventListener('submit',event=>event.preventDefault())
 get('controls').addEventListener('input',draw)
 draw()
}
