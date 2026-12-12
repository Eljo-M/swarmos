// SPDX-License-Identifier: MIT
/**
 * Pure, plain-text presentation for the team channel. Pass a newly evaluated
 * link-protocol.mjs result, an optional validated link-syncthing.ps1 report,
 * and project notes ({at,author,note} or GitHub issue comment fields).
 * Only the evaluator can check account identity, challenge reuse and expiry.
 * Never populate link or sync from a comment. Render the result as plain text.
 */
const login = s => typeof s === 'string' && /^[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/i.test(s)
const positive = n => Number.isSafeInteger(n) && n > 0
const count = n => Number.isSafeInteger(n) && n >= 0
const token = s => typeof s === 'string' && /^[a-f0-9]{32}$/.test(s)
function instant(s) {
  if (typeof s !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{3})?Z$/.test(s)) return null
  const ms = Date.parse(s)
  if (!Number.isFinite(ms) || new Date(ms).toISOString() !== s.replace(/(?<=:\d\d)Z$/, '.000Z')) return null
  return s
}
const stamp = s => instant(s)?.replace('T', ' ').replace(/\.\d{3}Z$/, 'Z') || 'unknown time'
function age(s) {
  if (s < 60) return s + 's'
  if (s < 3600) return Math.floor(s/60) + 'm ' + s%60 + 's'
  if (s < 86400) return Math.floor(s/3600) + 'h ' + Math.floor((s%3600)/60) + 'm'
  return Math.floor(s/86400) + 'd ' + Math.floor((s%86400)/3600) + 'h'
}
function exchange(link) {
  const unknown = 'No verifiable challenge in this snapshot.'
  if (!link || !token(link.token) || !count(link.ageSeconds)) return unknown
  const {ping, pong, confirmation, state} = link
  const record = (m, kind) => m?.kind === kind && token(m.token) && m.token === link.token &&
    login(m.account) && positive(m.userId) && positive(m.id) && instant(m.at)
  if (!record(ping, 'PING')) return unknown
  const elapsed = 'request age ' + age(link.ageSeconds)
  if (state === 'stale') return 'Expired · ' + elapsed + ' · no fresh reply verified.'
  if (state === 'awaiting') return 'Pending · ' + elapsed + ' · no unique matching account reply.'
  // Fail closed on partial objects. These shape checks do not replace evaluate().
  const after = (a,b) => a.id > b.id && Date.parse(a.at) >= Date.parse(b.at) &&
    Date.parse(a.at) - Date.parse(ping.at) < (link.ageSeconds + 1) * 1000
  if (!['answered','confirmed'].includes(state) || !record(pong, 'PONG') ||
      link.ageSeconds >= 86400 || !after(pong,ping) || !token(pong.nonce) ||
      pong.nonce === link.token || pong.userId === ping.userId ||
      pong.account.toLowerCase() === ping.account.toLowerCase()) return unknown
  if (state === 'confirmed' && (!record(confirmation, 'CONFIRM') || !after(confirmation,pong) ||
      confirmation.userId !== ping.userId || confirmation.account !== ping.account ||
      confirmation.nonce !== pong.nonce)) return unknown
  return 'Fresh account reply verified · ' + pong.account + ' · ' + stamp(pong.at) +
    ' · ' + elapsed + (state === 'confirmed' ? ' · sender confirmed.' : ' · sender confirmation pending.')
}
function transport(sync) {
  if (sync == null) return 'Not checked.'
  if (sync.ok !== true || typeof sync.connected !== 'boolean') return 'Unavailable or incomplete.'
  const states = ['idle','scanning','syncing','sync-preparing','sync-waiting','scan-waiting','cleaning','error','paused']
  const rows = [sync.connected ? 'Peer connected' : 'Peer disconnected',
    'folder ' + (states.includes(sync.folderState) ? sync.folderState : 'unknown')]
  if (!count(sync.folderErrors)) rows.push('errors unknown')
  else if (sync.folderErrors) rows.push(sync.folderErrors + ' folder errors')
  if (sync.connected) {
    if (sync.pendingScanComplete === true && count(sync.remotePendingMessages))
      rows.push(sync.remotePendingMessages + ' messages awaiting sync')
    else rows.push('backlog unknown')
    if (sync.localIndexed === true && sync.localVersionCurrent === true && sync.peerAvailable === true)
      rows.push('peer advertises indexed copy')
    else if (sync.sentUtc) rows.push('peer copy unconfirmed')
  }
  if (count(sync.invalidRecords) && sync.invalidRecords) rows.push(sync.invalidRecords + ' invalid records')
  if (sync.peerReceipt === true) rows.push('unverified receipt')
  if (sync.exactReply === true) rows.push('unverified mailbox match')
  return rows.join(' · ') + '.'
}

// Quote data on one physical line. ASCII escapes neutralize ESC/OSC, CR and
// line breaks, Unicode direction controls, confusables and CI workflow markers.
// Bound the *escaped* preview, and never expand a huge incoming body in memory.
function quote(body) {
  let out = ''
  for (const ch of body) {
    const ascii = ch.codePointAt(0)
    const next = ascii < 32 || ascii > 126 || /[#%<>@]/.test(ch) || (ch === ':' && out.endsWith(':'))
      ? '\\u{' + ascii.toString(16) + '}'
      : ch === '"' || ch === '\\' ? '\\' + ch : ch
    if (out.length + next.length > 132) return '"' + out + '…"'
    out += next
  }
  return '"' + out + '"'
}
function recent(inbox) {
  if (!Array.isArray(inbox)) return []
  const rows = []
  for (const item of inbox) {
    const body = item?.note ?? item?.body ?? item?.text
    if (typeof body !== 'string' || !body.length) continue
    const when = instant(item.at ?? item.created_at)
    const author = item.author?.login ?? item.author ?? item.account ?? item.user?.login ?? item.login
    rows.push({when, author:login(author) ? author : 'unknown author', body})
    rows.sort((a,b) => (b.when ? Date.parse(b.when) : -Infinity) - (a.when ? Date.parse(a.when) : -Infinity))
    if (rows.length > 3) rows.pop()
  }
  return rows.map(r => '  | ' + stamp(r.when) + ' · ' + r.author + ' · ' + quote(r.body))
}

export function formatStatus({link, sync, inbox} = {}) {
  const rows = [
    'GitHub     ' + exchange(link),
    'Syncthing  ' + transport(sync),
    'No proof of agent activity, physical device identity or task execution.'
  ]
  const notes = recent(inbox)
  if (notes.length) rows.push('Recent project notes · untrusted text', ...notes)
  return rows.join('\n')
}
export default formatStatus
