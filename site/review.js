// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
(() => {
  const el = id => document.getElementById(id);
  const inputs = [...el('requests').querySelectorAll('button')];
  const draft = el('textDraft'), approve = el('approveDesk'), undo = el('undoEdit');
  const encoder = new TextEncoder();
  const brief = 'Field notes / July\nCheck the final sample before delivery.';
  const samples = [
    ['Brief.txt', brief], ['Budget.csv', 'category,amount\nPrinting,85\nCourier,16'],
    ['Brief copy.txt', brief], ['Notes.md', '# Next steps\nReview the budget with the team.']
  ];
  const rows = samples.map(([name], i) => {
    const row = document.createElement('button');
    row.type = 'button';
    row.innerHTML = '<span></span><code></code><b></b>';
    row.firstChild.textContent = name;
    row.onclick = () => { active = i; selectFile(); };
    el('fileRows').appendChild(row);
    return row;
  });
  let files, active, task, snapshot, committed, targets, version = 0;
  let hashes = [], activity = [];
  function record(action) {
    const previous = activity.at(-1);
    if (previous?.action===action && previous.version===version) return;
    activity.push({action,version,files:files.map((f,i)=>({
      name:f.name,folder:f.folder,sha256:hashes[i]
    }))});
    const items = activity.slice(-3).map(event=>{
      const item = document.createElement('li');
      item.textContent=event.action;
      return item;
    });
    el('progress').replaceChildren(...items);
    el('downloadPlan').disabled=false;
  }
  el('downloadPlan').onclick = () => {
    const current = files.map((f,i)=>({
      name:f.name,folder:f.folder,sha256:hashes[i],
      proposedFolder:committed ? null : targets[i]
    }));
    const log = JSON.stringify({scope:'Unsigned browser sample',current,activity},null,2);
    const url = URL.createObjectURL(new Blob([log],{type:'application/json'}));
    const link = document.createElement('a');
    link.href=url;
    link.download='swarmos-sample-log.json';
    link.click();
    setTimeout(()=>URL.revokeObjectURL(url),1000);
  };
  function compare() {
    const matches = files.filter((f,i)=>i!==active && f.text===files[active].text);
    el('checksum').querySelector('code').textContent = hashes[active] || 'Calculating SHA-256…';
    el('checksum').querySelector('p').textContent = matches.length ?
      'Identical text in '+matches.map(f=>f.name).join(', ')+'.' : 'No other file has identical text.';
  }
  const clone = files => files.map(file => ({...file}));
  const equal = (a,b) => a.name===b.name && a.folder===b.folder && a.text===b.text;
  const same = (a,b) => a.length===b.length && a.every((f,i)=>equal(f,b[i]));
  function selectFile() {
    rows.forEach((row,i) => row.setAttribute('aria-pressed',String(i===active)));
    el('editName').textContent = 'Edit ' + files[active].name;
    if (draft.value !== files[active].text) draft.value = files[active].text;
    undo.hidden = !committed || same(files,committed);
    if (!undo.hidden) {
      const count = files.filter((f,i)=>!equal(f,committed[i])).length;
      undo.textContent = count===1?'Undo edits':'Undo all edits ('+count+')';
    }
    compare();
  }
  function status(message, warn=false) {
    if (el('deskStatus').textContent!==message) el('deskStatus').textContent = message;
    el('deskStatus').classList.toggle('warn',warn);
  }
  function destination(file,i) {
    const data = file.name.endsWith('.csv');
    if (task===2) return data ? 'Data' : 'Inbox';
    if (files.slice(0,i).some(other=>other.text===file.text)) return 'Duplicates';
    if (task===1) return 'Inbox';
    return data ? 'Data' : 'Documents';
  }
  async function refresh(note='', returnFocus=false) {
    const revision = ++version;
    el('downloadPlan').disabled=true;
    const applied = Boolean(committed);
    targets = applied ? files.map(f=>f.folder) : files.map(destination);
    const count = targets.filter(t=>t!=='Inbox').length;
    el('folderMode').textContent = applied ? 'Current folders' : 'Proposed folders';
    el('fileCount').textContent = count + ' of ' + files.length + (applied?' moved':' to move');
    el('intent').textContent = [
      'Group files by type. Put exact copies in Duplicates and keep the first with its group.',
      'Keep the first occurrence in Inbox. Move only later files with identical text.',
      'Move CSV files into Data. Leave every other file in Inbox.'
    ][task];
    inputs.forEach((b,i) => {
      b.disabled = applied;
      b.setAttribute('aria-pressed',String(i===task));
    });
    approve.disabled = true;
    approve.textContent = applied ? 'Restore folder' : 'Approve moves';
    el('editHint').textContent = applied ? 'Edit a copy, then try to restore.' : 'Edit the text to recalculate matches.';
    hashes=[];
    selectFile();
    rows.forEach((row,i)=>{
      row.children[1].textContent = '…';
      row.lastChild.textContent = targets[i];
      row.lastChild.classList.toggle('unchanged',targets[i]==='Inbox');
    });
    try {
      const computed = await Promise.all(files.map(async f=>{
        const hash = await crypto.subtle.digest('SHA-256',encoder.encode(f.text));
        return Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,'0')).join('');
      }));
      if (revision!==version) return;
      hashes=computed;
      compare();
      rows.forEach((row,i)=>{
        const code = row.children[1];
        code.textContent = hashes[i].slice(0,8);
        code.title = 'SHA-256 ' + hashes[i];
        row.setAttribute('aria-label',files[i].name+', '+targets[i]+', SHA-256 starts with '+code.textContent);
      });
      approve.disabled = !count;
      if (!activity.length) record('Opened sample folder');
      if (note) record(note);
      el('downloadPlan').disabled=false;
      status(note || (applied ? 'Changes saved in this tab.' :
        count ? el('fileCount').textContent+'. Review the destinations.' : 'No files match this request.'));
      if (returnFocus && document.activeElement===document.body) {
        (approve.disabled?draft:approve).focus({preventScroll:true});
      }
    } catch {
      if (revision===version) status('SHA-256 unavailable. Moves are disabled.',true);
    }
  }
  inputs.forEach((button,i)=>button.onclick=()=>{
    if (committed) return;
    task=i;
    refresh();
  });
  draft.addEventListener('input',()=>{
    files[active].text = draft.value;
    refresh();
  });
  approve.onclick = () => {
    if (approve.disabled) return;
    if (!committed) {
      snapshot = clone(files);
      files = files.map((file,i)=>({...file,folder:targets[i]}));
      committed = clone(files);
      refresh('Moved. Your original folder is saved in this tab.',true);
      return;
    }
    const changed = files.findIndex((file,i)=>!equal(file,committed[i]));
    if (changed!==-1) {
      active=changed;
      selectFile();
      record('Restore blocked by edits to '+files[active].name);
      status('Restore blocked. ' + files[active].name + ' changed. Your edits are preserved.',true);
      return;
    }
    const restored = files.map((file,i)=>({...file,folder:snapshot[i].folder}));
    if (!same(restored,snapshot)) return status('Snapshot mismatch. Restore blocked.',true);
    files=restored;
    committed=snapshot=null;
    refresh('Restored. All four files match their pre-move content and folders.',true);
  };
  undo.onclick = () => {
    if (!committed) return;
    files = clone(committed);
    refresh('Post-move edits undone. Restore is ready.',true);
  };
  function reset() {
    activity=[];
    el('downloadPlan').disabled=true;
    el('progress').replaceChildren();
    files = samples.map(([name,text])=>({name,text,folder:'Inbox'}));
    task=0;
    active=2;
    snapshot=committed=null;
    refresh();
  }
  el('resetDesk').onclick=reset;
  reset();
})();
