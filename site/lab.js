// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
(() => {
  const byId = id => document.getElementById(id);
  const encode = text => new TextEncoder().encode(text);
  function bytes(hex) {
    if (!/^(?:[0-9a-f]{2})+$/.test(hex)) throw Error('Invalid hex');
    return Uint8Array.from(hex.match(/../g), v => parseInt(v,16));
  }
  function join(...parts) {
    const result = new Uint8Array(parts.reduce((n,a) => n + a.length, 0));
    let offset = 0;
    for (const part of parts) {
      result.set(part, offset);
      offset += part.length;
    }
    return result;
  }
  function openKey() {
    return crypto.subtle.importKey('raw', bytes(corpus.publicKey), 'Ed25519', false, ['verify']);
  }
  async function checkRecord(key, receipt, digest) {
    const header = new Uint8Array(17);
    const view = new DataView(header.buffer);
    view.setUint8(0, receipt.kind);
    view.setBigUint64(1, BigInt(receipt.unix_ms));
    view.setBigUint64(9, BigInt(digest.length));
    return crypto.subtle.verify('Ed25519',key,bytes(receipt.signature_hex),
      join(encode('SwarmOS/receipt/v2'),header,digest));
  }
  function checkText(key, example, payload) {
    const msg = join(encode('SwarmOS/training/v1'), bytes(example.receipt.signature_hex),encode(payload));
    return crypto.subtle.verify('Ed25519',key,bytes(example.attestation_hex),msg);
  }
  function show(id, status, detail) {
    const node = byId(id);
    node.dataset.state = status;
    node.querySelector('i').textContent = {ok:'✓',fail:'×',pending:'·',unknown:'?'}[status];
    node.querySelector('span').textContent = detail;
  }
  let index = 0, flipped = false, generation = 0;
  const field = byId('proposal');
  const format = example => JSON.parse(example.payload);
  function equation(payload) {
    const match = payload.prompt.text.match(/What is (\d+) \+ (\d+)\?$/);
    if (!match) throw Error('Unexpected example');
    return [Number(match[1]), Number(match[2])];
  }
  async function verify() {
    const job = ++generation;
    const {example} = corpus.rows[index];
    const data = format(example);
    const [a,b] = equation(data);
    const proposed = field.value;
    const correct = /^\d+$/.test(proposed) && Number(proposed) === a + b;
    const changed = proposed !== data.chosen.text;
    data.chosen.text = proposed;
    const payload = changed ? JSON.stringify(data) : example.payload;
    const digest = bytes(example.receipt.body_hex);
    if (flipped) digest[0] ^= 1;
    byId('digest').textContent = Array.from(digest,v=>v.toString(16).padStart(2,'0')).join('');
    byId('when').textContent = new Date(example.receipt.unix_ms).toISOString();
    byId('flip').setAttribute('aria-pressed', String(flipped));
    byId('flip').textContent = flipped ? 'Undo bit flip' : 'Flip one bit';
    byId('change').textContent = changed ? 'Use original' : 'Change answer';
    const overall = byId('validity');
    overall.textContent = 'Checking';
    overall.dataset.state = 'pending';
    show('arithmetic',correct?'ok':'fail',correct?'The sum is correct.':'The expected sum is '+(a+b)+'.');
    show('execution','pending','Verifying execution digest');
    show('binding','pending','Verifying exact text');
    try {
      const key = await openKey();
      const [receipt, binding] = await Promise.all([
        checkRecord(key,example.receipt,digest), checkText(key,example,payload)
      ]);
      if (job !== generation) return;
      show('execution',receipt?'ok':'fail',receipt?'The signed digest matches the execution.':'This digest fails signature verification.');
      show('binding',binding?'ok':'fail',binding?'The exact answer is bound to the original receipt.':'The edited text no longer matches the signature.');
      overall.dataset.state = receipt && binding && correct ? 'ok' : 'fail';
      overall.textContent = overall.dataset.state==='ok'?'Verified':'Rejected';
    } catch {
      if (job !== generation) return;
      overall.textContent = 'Unavailable';
      for (const id of ['execution','binding']) show(id,'unknown','Use a current browser with Ed25519 support.');
    }
  }
  function select(delta) {
    const n = corpus.rows.length;
    index = (index+delta+n)%n;
    const data = format(corpus.rows[index].example);
    const [a,b] = equation(data);
    byId('equation').textContent = a+' + '+b+' =';
    byId('which').textContent = (index+1)+' / '+n;
    field.value = data.chosen.text;
    flipped = false;
    verify();
  }
  byId('key').textContent = corpus.publicKey;
  byId('prev').onclick = () => select(-1);
  byId('next').onclick = () => select(1);
  byId('restore').onclick = () => select(0);
  field.oninput = verify;
  byId('flip').onclick = () => {flipped = !flipped;verify();};
  byId('change').onclick = () => {
    const data = format(corpus.rows[index].example);
    field.value = field.value === data.chosen.text ? data.rejected.text : data.chosen.text;
    verify();
  };
  byId('audit').onclick = async function() {
    const out = byId('auditCount');
    this.disabled = true;
    out.textContent = 'Checking original records…';
    try {
      const key = await openKey();
      const checks = await Promise.all(corpus.rows.map(async ({example,refutation}) => {
        const data = format(example);
        const [x,y] = equation(data);
        if (example.receipt.kind!==1 || refutation.kind!==2 ||
            String(x+y)!==data.chosen.text || Number(data.rejected.text)===x+y) return false;
        const valid = await Promise.all([
          checkRecord(key, example.receipt, bytes(example.receipt.body_hex)),
          checkRecord(key, refutation, bytes(refutation.body_hex)),
          checkText(key, example, example.payload)
        ]);
        return valid.every(Boolean);
      }));
      out.textContent = checks.filter(Boolean).length+' / '+checks.length+
        ' original pairs passed. Each pair includes two receipts and one training signature.';
    } catch {
      out.textContent = 'Verification unavailable in this browser.';
    } finally {
      this.disabled = false;
    }
  };
  select(0);

  const slider = byId('balance');
  const m = results.mix;
  const observed = Math.round(10000*m.hidden/m.total);
  const updateMix = () => {
    const q = Number(slider.value)/10000;
    const estimate = (hits,hitsHidden) => 100*(q*hitsHidden/m.hidden+
      (1-q)*(hits-hitsHidden)/(m.total-m.hidden));
    const once = estimate(m.pool,m.poolHidden), five = estimate(m.naive,m.naiveHidden);
    const diff = once-five;
    byId('share').textContent = (q*100).toFixed(2)+'%';
    slider.setAttribute('aria-valuetext',byId('share').textContent);
    byId('once').textContent = once.toFixed(2)+'%';
    byId('five').textContent = five.toFixed(2)+'%';
    byId('advantage').textContent = Math.abs(diff)<.005 ? 'The two rules are tied to two decimals.' :
      (diff>0?'Pooling gains ':'Pooling loses ')+Math.abs(diff).toFixed(2)+' percentage points of accuracy.';
    byId('basis').textContent = Number(slider.value)===observed ?
      'Observed mix of '+m.hidden+' hidden profiles in '+m.total.toLocaleString('en-US')+' synthetic cases.' :
      'Hypothetical mix. The two measured group accuracies stay fixed. Group membership requires knowing the truth.';
  };
  slider.oninput = updateMix;
  byId('original').onclick = () => {slider.value=observed;updateMix();};
  byId('original').click();
})();


(() => {
  const select = find('#trial');
  const buttons = find('.scoring');
  let exact = true;
  const matches = (row,key) => {
    const text = row[key].trim();
    return (exact ? text : text.match(/-?\d+/g)?.at(-1)) === String(row.answer);
  };
  trials.forEach((row,i) => {
    const option = document.createElement('option');
    option.value = i;
    option.textContent = (i+1)+' of '+trials.length+'  ·  '+row.question.split('What is ')[1];
    select.append(option);
  });
  function display() {
    const target = find('#replies');
    target.replaceChildren();
    const row = trials[Number(select.value)];
    for (const [key,name] of [['base','Base model'],['tuned','Tuned model']]) {
      const article = document.createElement('article');
      const label = document.createElement('b');
      label.textContent = name;
      const count = document.createElement('em');
      count.textContent = trials.filter(t=>matches(t,key)).length+' / '+trials.length+' overall';
      const answer = document.createElement('p');
      answer.textContent = row[key];
      const status = document.createElement('small');
      const match = matches(row,key);
      if (match) article.className = 'match';
      status.textContent = (match?'Match':'Miss')+' / Expected '+row.answer;
      article.append(label,count,answer,status);
      target.append(article);
    }
  }
  buttons.querySelectorAll('button').forEach((button,i)=>{
    button.onclick = () => {choose(buttons,button);exact = !i;display();};
  });
  select.onchange = display;
  select.value = '4';
  display();
})();
