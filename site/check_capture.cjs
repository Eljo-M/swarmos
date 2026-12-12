// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
'use strict';
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');

const read = name => readFileSync(join(__dirname, name), 'utf8');
function extract(text, pattern) {
  const matches = [...text.matchAll(pattern)];
  assert.equal(matches.length, 1, 'Expected one literal matching ' + pattern);
  return matches[0][1];
}

// Parse only the literal data. Neither page runs during this check.
const {events} = JSON.parse(extract(read('../web/index.html'), /^const capture\s*=\s*(\{[\s\S]*?^\});/gm));
const site = read('site.js');
const cards = JSON.parse(extract(site, /^const captured\s*=\s*(\[[\s\S]*?^\]);/gm));
const digest = extract(site, /^const gridDigest\s*=\s*'([a-f0-9]{64})';/gm);
const controls = extract(read('index.html'), /<div id="runSteps"[^>]*>([\s\S]*?)<\/div>/g);
const ids = [...controls.matchAll(/<small>(\d+)<\/small>/g)].map(m => Number(m[1]));
assert.deepEqual(ids, [19, 23, 38, 44]);
assert.equal(cards.length, ids.length);
function event(seq, kind) {
  const row = events[seq - 1];
  assert.equal(row.seq, seq);
  assert.equal(row.kind, kind);
  return row.data;
}

assert.equal(event(1, 'proof').source, 'replay');
const {decision, target, graph} = event(ids[0], 'claims');
assert.equal(target, 'release');
assert.equal(decision.verdict, 'CONTESTED');
assert.equal(decision.mus.length, 2);
const [claim, counter] = decision.mus;
assert.equal(claim, target);
assert.ok(graph.claims.find(c => c.id === claim).contradicts.includes(counter));
assert.ok(graph.claims.find(c => c.id === counter).evidence.includes('correction'));
assert.deepEqual(cards[0].slice(0, 3), ['Claim review', decision.verdict, decision.mus.join('\n')]);

const policy = event(ids[1], 'ifc');
assert.equal(policy.operation, 'publish');
assert.equal(policy.allowed, false);
const details = ['Operation     ' + policy.operation, 'Principal     ' + policy.label.principal,
  'Visibility    ' + policy.label.confidentiality, 'Reason        ' + policy.reason];
assert.deepEqual(cards[1].slice(0, 3), ['Publish request', 'Blocked', details.join('\n')]);
assert.match(cards[1][3], /Event 25 recorded a local audit entry with zero external actions/);
const prepared = event(24, 'outbox');
assert.equal(prepared.length, 1);
assert.match(prepared[0].id, /^audit-/);
assert.equal(prepared[0].state, 'PREPARED');
assert.equal(prepared[0].external, 0);
assert.deepEqual(event(25, 'outbox'), [{...prepared[0], state: 'COMMITTED'}]);

const build = event(ids[2], 'proof');
assert.deepEqual([build.step, build.status], ['merge', 'succeeded']);
assert.deepEqual(cards[2], ['grid.go', 'Build passed', build.source_code, build.detail]);
assert.equal(digest, build.sha256);
assert.equal(createHash('sha256').update(cards[2][2], 'utf8').digest('hex'), digest);

const original = event(41, 'checkpoint').root;
const edited = event(42, 'checkpoint').root;
const restored = event(43, 'restore').root;
const rollback = event(ids[3], 'proof');
for (const root of [original, edited]) assert.match(root, /^[a-f0-9]{64}$/);
assert.notEqual(original, edited);
assert.equal(restored, original);
assert.deepEqual([rollback.step, rollback.status], ['rollback', 'verified']);
assert.deepEqual([rollback.edited_root, rollback.restored_root], [edited, restored]);
const roots = ['Original   ' + original, 'Edited     ' + edited, 'Restored   ' + restored];
assert.deepEqual(cards[3], ['Workspace roots', 'Restored', roots.join('\n'), rollback.detail]);
console.log('Four recorded cards match the replay, grid.go checksum and workspace roots.');
