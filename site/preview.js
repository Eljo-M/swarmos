// SPDX-License-Identifier: MIT
// Six original captures from a single offline browser check. There is
// deliberately no interpolated pointer, autoplay or live page here.
'use strict';
(() => {
  const open = document.querySelector('#compareTest');
  const viewer = document.querySelector('#testViewer');
  const close = document.querySelector('#testClose');
  const controls = [...viewer.querySelectorAll('.testControls button')];
  const figures = [...viewer.querySelectorAll('.testFrames figure')];
  const content = viewer.querySelector('.testContent');
  const status = viewer.querySelector('#testStatus');
  const steps = ['loaded','interaction','checked'];
  const texts = [
    'Both browsers started with a 256 × 256 mm plate and a count of 16 trays.',
    'The rings mark the recorded clicks on two different controls.',
    'A wider plate held 20 trays. A shallower plate held 12.'
  ];
  const captures = [
    {point:[719,219], clock:[274,415,622],
      captions:['Initial count of 16 trays','Width selected at 719, 219','300 mm wide · 20 trays']},
    {point:[274,380], clock:[206,415,578],
      captions:['Starting dimensions','Depth selected at 274, 380','220 mm deep · 12 trays']}
  ];
  const path = (i,step) => 'assets/planner/'+i+'-'+steps[step]+'.png';
  const teaser = () => {
    open.querySelectorAll('img').forEach((img,i) => {
      img.onload=()=>{img.dataset.ready=''};
      img.onerror=()=>{img.style.visibility='hidden'};
      img.src=path(i,2);
    });
  };
  if ('IntersectionObserver' in window) {
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry=>entry.isIntersecting)) return;
      observer.disconnect();
      teaser();
    });
    observer.observe(open);
  } else teaser();

  // A quick switch must not pair a new target or count with an old image.
  let version = 0;
  async function show(step) {
    const request = ++version;
    controls.forEach((b,i)=>b.setAttribute('aria-pressed',String(i===step)));
    content.scrollTop=0;
    content.setAttribute('aria-busy','true');
    status.textContent='Loading recorded captures…';
    const images = figures.map((fig,i) => {
      const img=fig.querySelector('img');
      img.style.visibility='hidden';
      fig.querySelector('i').hidden=true;
      fig.querySelector('p').textContent='';
      img.alt='';
      img.src=path(i,step);
      return img;
    });
    try {
      await Promise.all(images.map(img=>img.decode()));
      if (!viewer.open||request!==version) return;
      if (images.some(img=>img.naturalWidth!==Number(img.getAttribute('width'))||
          img.naturalHeight!==Number(img.getAttribute('height')))) throw Error();
      images.forEach((img,i) => {
        const {point,clock,captions}=captures[i], mark=figures[i].querySelector('i');
        img.alt=(i?'Narrow':'Desktop')+' tray planner. '+captions[step]+'.';
        img.style.visibility='';
        if (step===1) {
          mark.style.left=100*point[0]/img.naturalWidth+'%';
          mark.style.top=100*point[1]/img.naturalHeight+'%';
          mark.hidden=false;
        }
        figures[i].querySelector('p').textContent=captions[step]+'  ·  '+clock[step]+' ms';
      });
      status.textContent=texts[step];
    } catch {
      if (request===version) status.textContent='The recorded images could not be loaded. Choose another step or reopen the test.';
    } finally {
      if (request===version) content.removeAttribute('aria-busy');
    }
  }
  controls.forEach((b,i)=>{
    b.onclick=()=>show(i);
    b.onkeydown=e=>{
      if(e.ctrlKey||e.metaKey||e.altKey)return;
      const next={ArrowLeft:(i+2)%3,ArrowRight:(i+1)%3,Home:0,End:2}[e.key];
      if (!Number.isInteger(next)) return;
      e.preventDefault();
      controls[next].focus();
      show(next);
    };
  });
  open.onclick=()=>{
    if (viewer.open) return;
    viewer.showModal();
    controls[2].focus({preventScroll:true});
    show(2);
  };
  close.onclick=()=>viewer.close();
  viewer.onclose=()=>{
    version++;
    content.removeAttribute('aria-busy');
    for (const f of figures) f.querySelector('img').removeAttribute('src');
    open.focus({preventScroll:true});
  };
})();
