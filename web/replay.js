// SPDX-License-Identifier: MIT
'use strict';
(() => {
  const get = id => document.getElementById(id);
  const pin = '404ec8d5ba1e79df09c0525683f9a98125948b755364c5f4cdd4695e3ffe4d4e';
  const publicKey = '3c60f49ec7a68d51e92cd6ee691612f51b61ad116d0232620734500e269452e5';
  const encoder = new TextEncoder();
  const requireMatch = ok => { if (!ok) throw new Error('Recording mismatch'); };
  function decode(hex, n) {
    requireMatch(hex.length === n * 2 && /^[a-f0-9]+$/.test(hex));
    return Uint8Array.from(hex.match(/../g), s => parseInt(s, 16));
  }
  async function hash(value) {
    const digest = await crypto.subtle.digest('SHA-256', encoder.encode(value));
    return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2,'0')).join('');
  }
  // The v2 signature covers the receipt header and a single 32-byte digest.
  async function verify(key, receipt, body) {
    const domain = encoder.encode('SwarmOS/receipt/v2');
    const message = new Uint8Array(domain.length + 17 + 32);
    const header = new DataView(message.buffer, domain.length);
    message.set(domain);
    header.setUint8(0, receipt.kind);
    header.setBigUint64(1, BigInt(receipt.unix_ms));
    header.setBigUint64(9, 32n);
    message.set(decode(body, 32), domain.length + 17);
    return crypto.subtle.verify('Ed25519', key, decode(receipt.signature_hex, 64), message);
  }
  async function validate(capture) {
    requireMatch(await hash(JSON.stringify(capture)) === pin);
    const events = capture.events;
    const at = n => events[n - 1].data;
    const receipt = at(39), rollback = at(44);
    requireMatch(events.length === 44 && events.every((event,i) => event.seq === i + 1));
    requireMatch(receipt.public_key_hex === publicKey && receipt.kind === 1 && rollback.kind === 4);
    requireMatch(at(41).root === at(43).root && at(41).root === rollback.restored_root &&
      at(42).root === rollback.edited_root && at(41).root !== at(42).root);
    requireMatch(await hash(at(38).source_code) === at(38).sha256);
    for (const entry of at(19).graph.evidence) requireMatch(await hash(entry.source) === entry.sha256);
    const key = await crypto.subtle.importKey('raw', decode(publicKey,32),'Ed25519',false,['verify']);
    const results = await Promise.all([
      verify(key, receipt, receipt.body_hex),
      verify(key, rollback, rollback.restored_root)
    ]);
    requireMatch(results.every(Boolean));
    return events;
  }

  const pad = n => String(n).padStart(2,'0');
  const name = s => s[0].toUpperCase() + s.slice(1).replaceAll('-',' ');
  function stamp(event) {
    const [seconds, fraction] = event.at.split('.');
    return BigInt(Date.parse(seconds + 'Z')) * 1000000n + BigInt(fraction.slice(0,-1).padEnd(9,'0'));
  }
  function element(tag, text) {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
  }
  function describe(event) {
    const content = get('content');
    content.replaceChildren();
    const d = event.data;
    const explain = text => content.append(element('p', text));
    function fields(pairs) {
      const list = document.createElement('dl');
      for (const [term,value] of pairs) list.append(element('dt', term), element('dd', value));
      content.append(list);
    }
    switch (event.kind) {
      case 'dag':
        explain(name(d.role) + ' · ' + d.from + ' → ' + d.to);
        fields([['Task', d.task_id], ['Depends on', d.depends_on.join(', ') || 'No dependencies']]);
        return name(d.task_id) + ' · ' + d.to;
      case 'claims':
        explain('Two records agree. A correction challenges the release decision.');
        for (const source of d.graph.evidence) {
          const row = document.createElement('div');
          row.className = 'quote';
          row.append(element('b', name(source.id)), element('span', source.quote));
          content.append(row);
        }
        return 'Release ' + d.decision.verdict.toLowerCase();
      case 'ifc':
        fields([['Operation', d.operation], ['Reason', d.reason], ['Source', d.label.principal]]);
        return d.allowed ? 'Action allowed' : 'Action blocked';
      case 'outbox':
        fields([['Action', d[0].id], ['Mutations', d[0].mutations], ['External actions', d[0].external]]);
        return 'Audit ' + d[0].state.toLowerCase();
      case 'checkpoint':
      case 'restore':
        fields([['Workspace root', d.root]]);
        return event.kind === 'restore' ? 'Workspace restored' : 'Workspace captured';
      case 'proof':
        explain(d.detail);
        if (d.step === 'merge') content.append(element('pre', d.source_code));
        if (d.step === 'receipt') fields([['Signed execution digest', d.body_hex]]);
        if (d.step === 'rollback') fields([['Edited root', d.edited_root], ['Signed restored root', d.restored_root]]);
        if (d.step === 'aci') fields([['Accepted before', d.accepted_before], ['Accepted after', d.accepted_after]]);
        return d.step === 'rollback' ? 'Restored root matches' : d.title;
    }
  }

  function show(events) {
    const marks = [[1,'Start'],[19,'Claims'],[23,'Policy'],[38,'Merge'],[39,'Receipt'],[44,'Restore']];
    const buttons = [];
    const offset = n => (Number(stamp(events[n-1]) - stamp(events[0])) / 1e6).toFixed(3);
    const seek = get('seek'), play = get('play');
    seek.max = events.length;
    get('meta').textContent = events[0].at.slice(0,10) + ' · ' + events.length + ' events · ' + offset(events.length) + ' ms';
    let position = 19, timer;
    function stop() {
      clearInterval(timer);
      timer = null;
      play.textContent = position === events.length ? 'Replay' : 'Play steps';
    }
    function render() {
      const event = events[position - 1];
      const title = describe(event);
      get('kind').textContent = event.kind === 'dag' ? 'Task transition' : event.kind === 'ifc' ? 'Policy' : event.kind;
      get('title').textContent = title;
      get('elapsed').textContent = '+' + offset(position) + ' ms';
      get('position').textContent = pad(position) + ' / ' + events.length;
      get('raw').textContent = JSON.stringify(event, null, 2);
      seek.value = position;
      seek.setAttribute('aria-valuetext', 'Event ' + position + ' · ' + title);
      get('prev').setAttribute('aria-disabled', String(position === 1));
      get('next').setAttribute('aria-disabled', String(position === events.length));
      buttons.forEach((button,i) => {
        if (marks[i][0] === position) button.setAttribute('aria-current','step');
        else button.removeAttribute('aria-current');
      });
      if (position === events.length) stop();
      if (!timer) get('spoken').textContent = 'Event ' + position + '. ' + title;
    }
    function go(n) {
      position = Math.max(1, Math.min(n,events.length));
      stop();
      render();
    }
    for (const [index, label] of marks) {
      const button = document.createElement('button');
      button.append(element('span',pad(index)), label);
      button.onclick = () => go(index);
      get('chapters').append(button);
      buttons.push(button);
    }
    get('prev').onclick = () => go(position-1);
    get('next').onclick = () => go(position+1);
    seek.oninput = () => go(Number(seek.value));
    play.onclick = () => {
      if (timer) { stop(); return; }
      if (position === events.length) position = 1;
      play.textContent = 'Pause';
      timer = setInterval(() => { position++; render(); }, 1000);
      render();
    };
    document.addEventListener('visibilitychange', () => { if (document.hidden) stop(); });
    render();
    get('viewer').hidden = false;
  }
  get('digest').textContent = pin;
  get('key').textContent = publicKey;
  (async () => {
    const events = await validate(JSON.parse(get('recording').textContent));
    show(events);
    get('checks').textContent = 'Both Ed25519 signatures passed. The recording, three source texts and merged code matched their SHA-256 checksums. The restored root matches the first grid checkpoint.';
    get('integrity').textContent = '2 signatures valid';
    get('integrity').dataset.result = 'ok';
  })().catch(() => {
    get('viewer').hidden = true;
    get('integrity').textContent = 'Recording unverified';
    get('integrity').dataset.result = 'error';
    get('checks').textContent = 'Playback is unavailable. The recording could not be validated. Check the files and browser support for SHA-256 and Ed25519.';
    get('evidence').open = true;
  });
})();
