// API calls, routing and small formatters shared by every view.

/** A signed-out session anywhere sends the app back to its login screen. */
export const signedOut = { handler: () => {} }

async function check(r) {
  if (r.ok) return r.json()
  const msg = (await r.json().catch(() => ({}))).error || r.statusText
  if (r.status === 401) signedOut.handler()
  throw Object.assign(new Error(msg), { status: r.status })
}

export const get = async (url) => check(await fetch(url))

export const send = async (url, body, method = 'POST') =>
  check(await fetch(url, { method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }))

export function parseRoute() {
  const [path, qs] = (location.hash.slice(1) || '/').split('?')
  return { path: decodeURIComponent(path), params: new URLSearchParams(qs) }
}

export function href(path, params = {}) {
  const qs = new URLSearchParams(Object.entries(params).filter(([, v]) => v)).toString()
  return '#' + encodeURI(path) + (qs ? '?' + qs : '')
}

export const size = (n) => (n >= 1e9 ? (n / 1e9).toFixed(1) + ' GB' : n >= 1e6 ? Math.round(n / 1e6) + ' MB' : Math.max(1, Math.round(n / 1e3)) + ' KB')
/** "1 item", "2 items" */
export const plural = (n, one, many = one + 's') => `${n.toLocaleString()} ${n === 1 ? one : many}`
export const libUrl = (p) => '/lib/' + p.split('/').map(encodeURIComponent).join('/')
export const storeId = (a) => a.packages.map((p) => p.store?.link?.id ?? p.store?.id).find(Boolean)
/** When an asset arrived (seconds); an index from before arrival times has only file times. */
export const addedAt = (a) => a.added || a.mtime
export const inDir = (path, dir) => path.startsWith(dir + '/')

/** Full path as the team sees it (e.g. U:\Tools\...), for pasting into Unity's Import Package dialog. */
export function fullPath(root, rel) {
  const win = /^[A-Za-z]:|^\\\\/.test(root)
  const p = rel ? root.replace(/[\\/]$/, '') + '/' + rel : root
  return win ? p.replaceAll('/', '\\') : p
}

/** Clipboard API needs https; on a plain-http LAN page fall back to the old copy command. */
export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const t = Object.assign(document.createElement('textarea'), { value: text })
    document.body.append(t)
    t.select()
    document.execCommand('copy')
    t.remove()
  }
}

export function sortAssets(list, sort) {
  const by = {
    new: (a, b) => addedAt(b) - addedAt(a),
    name: (a, b) => a.name.localeCompare(b.name),
    size: (a, b) => b.size - a.size,
  }[sort]
  return [...list].sort(by)
}

/** "3 min ago" style; empty for missing times. */
export function ago(ms) {
  if (!ms) return ''
  const s = (Date.now() - ms) / 1000
  if (s < 45) return 'just now'
  if (s < 5400) return `${Math.round(s / 60)} min ago`
  if (s < 129600) return `${Math.round(s / 3600)} h ago`
  return day(ms)
}

/** "4 Nov 2026", like the store's publish dates. */
export const day = (d) => new Date(d).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })

/** Files the 3D viewer can open, and where to load them from (a /lib url, or pulled out of their package). */
export const isModel = (path) => ['fbx', 'obj', 'gltf', 'glb', 'dae', 'stl', 'ply', 'usdz'].includes(path.split('.').pop().toLowerCase())
export const modelSource = (f) => ({
  name: f.name,
  pkg: f.pkg,
  path: f.path,
  src: f.url || `/api/extract?pkg=${encodeURIComponent(f.pkg)}&path=${encodeURIComponent(f.path)}`,
})

// Theme: a stored 'light' | 'dark', or the system setting when none is stored. CSS reads <html data-theme>.
export const darkQuery = matchMedia('(prefers-color-scheme: dark)')
const system = () => (darkQuery.matches ? 'dark' : 'light')
export function applyTheme() {
  return (document.documentElement.dataset.theme = localStorage.getItem('curator-theme') || system())
}
/** Picking the system's own theme forgets the choice, so the app follows the system again. */
export function setTheme(t) {
  t === system() ? localStorage.removeItem('curator-theme') : localStorage.setItem('curator-theme', t)
  return applyTheme()
}
