// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
(() => {
  const {pin,rows} = checkpointProof;
  const el = id => document.getElementById(id);
  const modal = el('evidence');
  const steps = Array.from(document.querySelectorAll('.sequence button'));
  const sequence = document.querySelector('.sequence');
  const trace = el('traceDigest');
  const match = el('matchText');
  const ns = 'http://www.w3.org/2000/svg';
  const link = document.createElementNS(ns,'svg');
  link.setAttribute('aria-hidden','true');
  link.classList.add('returnLink');
  const arc = document.createElementNS(ns,'path');
  arc.setAttribute('pathLength','1');
  link.append(arc);
  sequence.append(link);
  function drawLink() {
    if (match.hidden) return;
    const w=sequence.clientWidth,h=sequence.clientHeight;
    const x=steps[0].offsetWidth/2,y=steps[0].offsetHeight/2;
    const d=steps[1].offsetTop>0
      ? 'M '+w+' '+(h-y)+' q 13 0 13 -13 V '+(y+13)+' q 0 -13 -13 -13'
      : 'M '+(w-x)+' '+h+' q 0 24 -24 24 H '+(x+24)+' q -24 0 -24 -24';
    arc.setAttribute('d',d);
  }
  new ResizeObserver(drawLink).observe(sequence);
  trace.onclick=()=>{
    const on=match.hidden;
    match.hidden=!on;
    trace.setAttribute('aria-expanded',String(on));
    trace.textContent=on?'Hide the connection':'Trace the restored root';
    sequence.classList.toggle('tracing',on);
    drawLink();
  };
  const status = el('chainStatus');
  const encode = new TextEncoder();
  const decode = new TextDecoder('utf-8',{fatal:true});
  const bytes = hex => {
    if (typeof hex!=='string'||!/^([0-9a-f]{2})+$/.test(hex)) throw Error();
    return Uint8Array.from(hex.match(/../g),x=>parseInt(x,16));
  };
  const hex = data => Array.from(data,b=>b.toString(16).padStart(2,'0')).join('');
  const join = (...parts) => new Uint8Array(parts.flatMap(v=>Array.from(v)));
  const hash = async data => new Uint8Array(await crypto.subtle.digest('SHA-256',data));
  const descriptions = [
    'The snapshot store captured review.txt. A fresh run starts with a zero predecessor. The first leaf commits to the captured root.',
    'The file changed and the kernel checked that only review.txt differed. The second record links the original root to the changed one.',
    'The kernel restored the first snapshot, captured it again and found no differences. Its state matches the first record. Its history includes all three.'
  ];
  let active = 0, opener;
  function show(i) {
    active=i;
    const record = rows[i];
    const body = JSON.parse(decode.decode(bytes(record.body)));
    el('checkpointIndex').textContent='Checkpoint '+(i+1)+' / '+rows.length;
    el('checkpointTitle').textContent=steps[i].querySelector('b').textContent;
    el('checkpointExplanation').textContent=descriptions[i];
    el('backStep').disabled=i===0;
    el('nextStep').disabled=i===rows.length-1;
    const fields=el('fields');
    fields.replaceChildren();
    for (const [key,value] of [
      ['Operations',body.tool_invocations.join(' → ')],['Outcome',body.status],
      ['Before',body.pre_state_hash],['After',body.post_state_hash],
      ['Previous record',body.previous],['History root',body.merkle_root],
      ['Plan',body.plan_hash],['Policy',body.policy_proof],['Rollback pointer',body.rollback_pointer],
      ['Challenge',body.nonce],['Run',body.run],['Public key',pin.public_key],
      ['Signature',record.signature],['Pinned final digest',pin.final_hash]
    ]) {
      const term=document.createElement('dt'),detail=document.createElement('dd');
      term.textContent=key;
      detail.textContent=value;
      fields.append(term,detail);
    }
    if (!modal.open) modal.showModal();
    modal.scrollTop=0;
    el('checkpointTitle').focus({preventScroll:true});
  }
  steps.forEach((step,i)=>{
    step.disabled=true;
    step.addEventListener('click',()=>{opener=step;show(i);});
    step.addEventListener('keydown',e=>{
      const targets={ArrowRight:i+1,ArrowLeft:i-1,Home:0,End:steps.length-1};
      if (!Object.hasOwn(targets,e.key)) return;
      e.preventDefault();
      steps[targets[e.key]]?.focus();
    });
  });
  el('dismiss').onclick=()=>modal.close();
  // The browser normally restores focus immediately. The close event is queued,
  // so a reader may already have moved to another checkpoint or reopened it.
  modal.addEventListener('close',()=>{
    if(!modal.open&&document.activeElement===document.body)opener?.focus({preventScroll:true});
  });
  modal.addEventListener('keydown',e=>{
    if (e.key==='ArrowLeft'&&active>0) show(active-1);
    if (e.key==='ArrowRight'&&active<steps.length-1) show(active+1);
  });
  el('backStep').onclick=()=>show(active-1);
  el('nextStep').onclick=()=>show(active+1);
  el('saveProof').onclick=()=>{
    const file=new Blob([rows.map(row=>JSON.stringify(row)).join('\n')+'\n'],
                        {type:'application/x-ndjson'});
    const a=document.createElement('a');
    a.href=URL.createObjectURL(file);
    a.download='workspace-receipts.jsonl';
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  };

  // This checks one pinned demonstration. It accepts no user-supplied history.
  async function verifyExample(){
    if (!crypto.subtle) throw Error();
    const key=await crypto.subtle.importKey('raw',bytes(pin.public_key),'Ed25519',false,['verify']);
    const prefix=encode.encode('SwarmOS/receipt/v1\0');
    const leaves=[],states=[];
    let previous='0'.repeat(64),plan;
    if (pin.v!==1||pin.count!==steps.length||rows.length!==steps.length) throw Error();
    for (const [i,r] of rows.entries()){
      const raw=bytes(r.body);
      if (r.public_key!==pin.public_key||r.alg!=='Ed25519-SW'||
          !await crypto.subtle.verify('Ed25519',key,bytes(r.signature),join(prefix,raw))) throw Error();
      const body=JSON.parse(decode.decode(raw));
      if (!i) plan=body.plan_hash;
      if (body.v!==1||body.seq!==i||body.run!==pin.run||body.nonce!==pin.nonce||
          body.previous!==previous||plan!==body.plan_hash||
          body.status!==['observed','applied','restored'][i]||
          body.pre_state_hash!==(i?states[i-1]:body.post_state_hash)) throw Error();
      previous=hex(await hash(raw));
      states.push(body.post_state_hash);
      leaves.push(await hash(join([0],bytes(body.post_state_hash))));
      let layer=leaves;
      while(layer.length>1){
        const next=[];
        for (let j=0;j<layer.length;j+=2)
          next.push(layer[j+1]?await hash(join([1],layer[j],layer[j+1])):layer[j]);
        layer=next;
      }
      if(hex(layer[0])!==body.merkle_root) throw Error();
    }
    if(previous!==pin.final_hash||states[0]===states[1]||states[0]!==states[2]) throw Error();
    steps.forEach((step,i)=>{
      step.querySelector('code').textContent=states[i].slice(0,12)+'…';
      step.disabled=false;
    });
    trace.disabled=false;
    match.textContent='03 → 01   The restored workspace matches the first checkpoint. The middle root differs.';
    status.textContent='Three signatures verified. Restored root matches the original.';
    status.dataset.state='ok';
  }
  verifyExample().catch(()=>{
    status.textContent='Unable to verify this history. Check the files and browser support for Ed25519.';
    status.dataset.state='fail';
  });
})();
