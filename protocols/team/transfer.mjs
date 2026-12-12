// SPDX-License-Identifier: MIT
// Offline checks for a single reviewed source file. The caller pins the commit,
// fetches both responses at that revision, and compares BOTH size and blob.
// A Contents response alone may have followed a Git symlink.
import { createHash } from 'node:crypto'
import { isUtf8 } from 'node:buffer'

const LIMIT = 512 * 1024
const ROOTS = new Set(['contracts','controlplane','desktop','engine','eval','native','protocols','site','tests','web'])
const SOURCE = /\.(?:c|cc|cpp|cs|go|h|hpp|rs|py|ps1|js|mjs|cjs|ts|jsx|tsx|html|css)$/
const MANIFESTS = new Set([
  'desktop/Cargo.toml','desktop/Cargo.lock','desktop/tauri.conf.json','desktop/capabilities/main.json',
  'desktop/src/coordinator.txt','desktop/guest/boundary.txt','controlplane/go.mod',
  'engine/CMakeLists.txt','engine/CMakePresets.json','contracts/vectors.json',
])
const DEVICE = /^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)/i
const PRIVATE = /(?:^|[_.-])(?:inboxes?|receipts?|logs?|private|personal|backups?|users?|profiles?|coordination|downloads?|outputs?|history|conversations?|dumps?|temp|tmp|cache|node_modules|id_rsa|id_ed25519)(?:[_.-]|$)/i
const GENERATED = /^(?:work|build|target|dist)$/i
const SECRET = /(?:secret|credential|password|passwd|api[-_]?key|token|oauth|cookie|session[-_]?key|private[-_]?key|keychain|keystore|\.env(?:\.|$))/i
const SHA = /^[a-f0-9]{40}$/
const record = v => v !== null && typeof v === 'object' && !Array.isArray(v) &&
  (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null)
const requireThat = (ok, reason) => {if (!ok) throw new Error(reason)}
const validSha = v => typeof v === 'string' && SHA.test(v)
const validSize = n => Number.isSafeInteger(n) && n > 0 && n <= LIMIT

export function validatePath(raw) {
  requireThat(typeof raw === 'string' && raw.length > 0 && raw.length <= 240, 'Invalid project path')
  const parts = raw.split('/')
  requireThat(parts.length >= 2 && parts.length <= 20 && ROOTS.has(parts[0]), 'Unapproved project root')
  for (const part of parts) {
    requireThat(/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,119}$/.test(part) &&
      !part.endsWith('.') && !part.includes('..') && !DEVICE.test(part) &&
      !GENERATED.test(part) && (!PRIVATE.test(part) || raw === 'site/history.js') &&
      !SECRET.test(part), 'Unsafe project path')
  }
  const file = parts.at(-1)
  const schema = /^(?:contracts|protocols\/v1)\/[a-z0-9_-]+\.schema\.json$/.test(raw)
  requireThat(SOURCE.test(file) || file === 'README.md' || MANIFESTS.has(raw) || schema, 'Unapproved source type')
  return raw
}

function ordinary(entry) {
  return !('target' in entry || 'submodule_git_url' in entry || 'symlink' in entry ||
    'link' in entry || 'entries' in entry || 'download_url' in entry && entry.download_url === null)
}

// Verify every prefix of the path against a complete recursive Git tree.
// Reject alternate Windows spellings instead of normalizing them into matches.
export function regularFile(payload, path) {
  validatePath(path)
  requireThat(record(payload) && payload.truncated === false && Array.isArray(payload.tree) &&
    payload.tree.length <= 100000 && (!('sha' in payload) || validSha(payload.sha)), 'Incomplete Git tree')
  const parts = path.split('/')
  const prefixes = parts.map((_,i)=>parts.slice(0,i+1).join('/'))
  const targets = new Map(prefixes.map(p=>[p.toUpperCase(),p]))
  const found = new Map()
  for (const entry of payload.tree) {
    requireThat(record(entry) && typeof entry.path === 'string' && entry.path.length > 0 &&
      entry.path.length <= 4096 && !/[\\:\x00-\x1f\x7f~]/.test(entry.path), 'Invalid tree entry')
    const segments = entry.path.split('/')
    requireThat(segments.every(part=>part && !part.endsWith('.') && !part.endsWith(' ')), 'Unsafe Git tree spelling')
    let prefix = ''
    for (const part of segments) {
      prefix += (prefix ? '/' : '') + part
      const exact = targets.get(prefix.normalize('NFKC').toUpperCase())
      if (!exact) break
      requireThat(exact === prefix, 'Case or normalization collision in Git tree')
      requireThat(prefix !== path || prefix === entry.path, 'File is also a parent directory')
      if (prefix === entry.path) {
        requireThat(!found.has(prefix) && validSha(entry.sha) && ordinary(entry), 'Ambiguous Git tree entry')
        found.set(prefix,entry)
      }
    }
  }
  for (const parent of prefixes.slice(0,-1)) {
    const entry = found.get(parent)
    requireThat(entry?.type === 'tree' && entry.mode === '040000', 'Missing or linked parent tree')
  }
  const file = found.get(path)
  requireThat(file?.type === 'blob' && ['100644','100755'].includes(file.mode) && validSize(file.size),
    'Expected a bounded regular Git blob')
  return {blob:file.sha, size:file.size}
}

export function decodeFile(object, expectedPath) {
  validatePath(expectedPath)
  requireThat(record(object) && object.type === 'file' && object.encoding === 'base64' &&
    object.path === expectedPath && object.name === expectedPath.split('/').at(-1) &&
    ordinary(object) && (!('mode' in object) || ['100644','100755'].includes(object.mode)),
    'Unexpected GitHub Contents entry')
  requireThat(validSize(object.size) && validSha(object.sha), 'Invalid Git blob metadata')
  const encoded = object.content
  const length = 4 * Math.ceil(object.size/3)
  // GitHub wraps base64 with newlines. Reject all other whitespace, URL-safe
  // variants, extra padding and nonzero pad bits, which Buffer silently accepts.
  requireThat(typeof encoded === 'string' && encoded.length >= length &&
    encoded.length <= length + 2 * Math.ceil(length/60) && !encoded.startsWith('\n') &&
    !encoded.startsWith('\r') && !/\n\r?\n/.test(encoded), 'Invalid base64 length')
  const compact = encoded.replace(/\r?\n/g,'')
  requireThat(compact.length === length, 'Invalid base64 size')
  const data = Buffer.from(compact,'base64')
  requireThat(data.length === object.size && data.toString('base64') === compact, 'Invalid base64 content')
  const blob = createHash('sha1').update('blob ' + data.length + '\0').update(data).digest('hex')
  requireThat(blob === object.sha, 'Git blob ID mismatch')
  requireThat(isUtf8(data) && !data.includes(0), 'Expected UTF-8 source text')
  const text = data.toString('utf8')
  requireThat(!/-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----|(?:github_pat_|gh[pousr]_)[A-Za-z0-9_]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16}/.test(text),
    'Potential credential material')
  return {data, sha256:createHash('sha256').update(data).digest('hex'), size:data.length, blob}
}
