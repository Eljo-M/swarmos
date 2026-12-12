// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
(() => {
  'use strict';
  const box = document.querySelector('#relay');
  const $ = id => box.querySelector('#r' + id);
  const cards = Array.from(box.querySelectorAll('.rOutput'));
  const wires = Array.from(box.querySelectorAll('.rWire'));
  const capture = typeof recordedRouting === 'object' && recordedRouting;
  if (!capture || !capture.anchor || !Array.isArray(capture.receipts) ||
      capture.receipts.length !== 10 || !Array.isArray(capture.responses) ||
      capture.responses.length !== 2 || !capture.responses.every(r => {
        const reply = r?.structuredContent;
        return Number.isSafeInteger(reply?.total) && Array.isArray(reply.values) &&
          reply.values.length > 0 && reply.values.every(Number.isSafeInteger);
      })) {
    box.dataset.verdict = 'error';
    $('Summary').textContent = 'Recording missing or incomplete. Extract the whole archive and reopen this page.';
    box.querySelectorAll('button').forEach(button => { button.disabled = true; });
    box.querySelector('.rMap').hidden = $('Inspect').hidden = true;
    return;
  }
  const {receipts, anchor, responses} = capture;
  const utf8 = new TextEncoder();
  const text = s => utf8.encode(s);
  const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2,'0')).join('');
  function bytes(s) {
    if (!/^(?:[a-f0-9]{2})+$/.test(s)) throw Error('Malformed bytes');
    return Uint8Array.from(s.match(/../g), v => parseInt(v,16));
  }
  const sha = async b => hex(await crypto.subtle.digest('SHA-256',b));
  function sorted(value) {
    if (Array.isArray(value)) return value.map(sorted);
    if (!value || typeof value !== 'object') return value;
    return Object.fromEntries(Object.keys(value).sort().map(k => [k,sorted(value[k])]));
  }
  const labels = ['Alpine','Harbor'];
  const agents = ['Analyst','Auditor'];
  let swapped = false, flipped = false, selected = 0, revision = 0;

  async function measure(changeBit) {
    const key = await crypto.subtle.importKey('raw',bytes(anchor.public_key),'Ed25519',false,['verify']);
    const prefix = text('SwarmOS/receipt/v1\0');
    const rows = await Promise.all(receipts.map(async (r,i) => {
      const raw = bytes(r.body);
      const body = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(raw));
      const sig = bytes(r.signature);
      if (changeBit && i === 6) sig[0] ^= 1;
      const signed = new Uint8Array(prefix.length + raw.length);
      signed.set(prefix);
      signed.set(raw,prefix.length);
      const valid = await crypto.subtle.verify('Ed25519',key,sig,signed);
      return {valid,body,hash:await sha(raw)};
    }));
    if (rows.length !== 10 || rows.length !== anchor.count || rows.at(-1).hash !== anchor.final_hash ||
        !rows.every(({body:b},i) => b.seq === i && b.v === 1 && b.run === anchor.run &&
          b.nonce === anchor.nonce && receipts[i].alg === 'Ed25519-SW' &&
          receipts[i].public_key === anchor.public_key && b.previous === (i ? rows[i-1].hash : '0'.repeat(64))))
      throw Error('Unexpected chain');
    const hashes = await Promise.all(responses.map(r => sha(text(JSON.stringify(sorted(r))))));
    const expected = [6,3].map((seq,i) => {
      const row = rows[seq].body;
      if (row.tool_invocations.length !== 1 || row.tool_invocations[0] !== 'work.' + i + '.mcp.response' ||
          row.status !== 'observed') throw Error('Unexpected assignment');
      return row.post_state_hash;
    });
    return {hashes,expected,valid:rows.filter(r => r.valid).length,rows};
  }

  function inspect(i) {
    selected = i;
    cards.forEach((card,j) => card.setAttribute('aria-pressed',String(i === j)));
    const owner = swapped ? 1-i : i;
    $('Inspect').querySelector('summary').textContent = 'Inspect ' + labels[i] + ' → ' + agents[owner];
    $('Explain').textContent = agents[owner] + ' requested ' + labels[owner] + '. The assigned reply contains ' +
      labels[i] + ' readings.';
    if (!last) return;
    $('Want').textContent = last.expected[owner];
    $('Got').textContent = last.hashes[i];
    const index = owner ? 3 : 6;
    $('Explain').textContent += ' Receipt sequence ' + index +
      (last.rows[index].valid ? ' has a valid signature.' : ' failed its signature check.');
  }

  let last;
  async function refresh() {
    const token = ++revision;
    last = null;
    $('Want').textContent = $('Got').textContent = 'Checking…';
    $('Swap').setAttribute('aria-pressed',String(swapped));
    $('Flip').setAttribute('aria-pressed',String(flipped));
    box.dataset.crossed = String(swapped);
    for (const [i,card] of cards.entries()) {
      const {values,total} = responses[i].structuredContent;
      const name = agents[swapped ? 1-i : i];
      card.querySelector('small').textContent = labels[i] + ' → ' + name;
      card.querySelector('strong').textContent = total;
      card.querySelector('span').textContent = values.join(' + ');
      card.setAttribute('aria-label','Inspect ' + labels[i] + ' total ' + total + ' sent to ' + name);
      const start = i ? 150 : 50, end = swapped ? 200-start : start;
      wires[i].setAttribute('d','M0 '+start+' C105 '+start+' 95 '+end+' 200 '+end);
    }
    inspect(selected);
    const sums = responses.filter(r => {
      const {values,total} = r.structuredContent;
      return values.reduce((s,n) => s+n,0) === total;
    }).length;
    $('Math').textContent = sums + '/2 sums correct';
    $('Paths').textContent = $('Keys').textContent = '';
    $('Summary').textContent = 'Checking the recorded signatures…';
    box.dataset.verdict = 'pending';
    try {
      const result = await measure(flipped);
      if (token !== revision) return;
      last = result;
      const matched = result.expected.filter((h,i) => h === result.hashes[swapped ? 1-i : i]).length;
      $('Paths').textContent = matched + '/2 replies matched';
      $('Keys').textContent = result.valid + '/10 signatures valid';
      const pass = sums === 2 && matched === 2 && result.valid === 10;
      box.dataset.verdict = pass ? 'ok' : 'error';
      $('Summary').textContent = pass ? 'Both agents received the expected reply.' :
        result.valid !== 10 ? (matched === 2 ? 'A signature failed. Treat this run as unverified.' :
          'A signature failed and the replies went to the wrong agents.') :
          matched !== 2 ? 'The sums still work. The replies went to the wrong agents.' : 'A total is incorrect.';
      inspect(selected);
    } catch {
      if (token !== revision) return;
      box.dataset.verdict = 'error';
      $('Summary').textContent = 'Could not verify this recording. Check the files and browser support for Ed25519.';
      $('Want').textContent = $('Got').textContent = 'Unavailable';
    }
  }
  cards.forEach((card,i) => card.onclick = () => { inspect(i); $('Inspect').open = true; });
  $('Swap').onclick = () => { swapped = !swapped; refresh(); };
  $('Flip').onclick = () => { flipped = !flipped; selected = swapped ? 1 : 0; refresh(); };
  $('Reset').onclick = () => { swapped = flipped = false; selected = 0; $('Inspect').open = false; refresh(); };
  refresh();
})();
