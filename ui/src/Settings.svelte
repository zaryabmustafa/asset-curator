<script>
  import Icon from './Icon.svelte'
  import EmptyState from './EmptyState.svelte'
  import { tick } from 'svelte'
  import { get, send } from './lib.js'
  let { summary, refresh } = $props()

  let s = $state(null) // {auto_file, settle, folders, offline, store: {products, unanswered}}
  let err = $state('')
  let rows = $state([]) // folder map as [{from, to}]; to '' = leave it where it is
  let saved = $state('') // JSON of the last saved map, to know when there are changes
  let msg = $state('')
  let busy = $state(false)

  const toMap = () => Object.fromEntries(rows.filter((r) => r.from.trim()).map((r) => [r.from.trim().replace(/^\/+|\/+$/g, ''), r.to.trim().replace(/^\/+|\/+$/g, '') || null]))
  const dirty = $derived(JSON.stringify(toMap()) !== saved)
  const cats = $derived((summary?.categories || []).map((c) => c.path))
  const inbox = $derived(summary?.inbox_name || '_Unsorted')

  async function load() {
    try {
      s = await get('/api/settings')
      rows = Object.entries(s.folders).map(([from, to]) => ({ from, to: to ?? '' }))
      saved = JSON.stringify(toMap())
    } catch (e) {
      err = e.message
    }
  }
  load()

  async function run(fn, done) {
    busy = true
    try {
      await fn()
      msg = { text: done } // a new object each time, so the same message shows again
    } catch (e) {
      msg = { text: e.message }
    } finally {
      busy = false
    }
  }
  // only the flag: a reload here would drop unsaved folder-map edits
  const setAuto = (on) => run(async () => { await send('/api/settings', { auto_file: on }); s.auto_file = on }, on ? 'The inbox is filed automatically.' : 'The inbox waits for File inbox.')
  const saveMap = (e) => (e.preventDefault(), run(async () => { await send('/api/settings', { folders: toMap() }); await load() }, 'Folder map saved. It applies to the next filing or re-sort.'))
  const store = (path, done) => run(async () => { await send(path); await refresh() }, done)
  async function addRow() {
    rows.push({ from: '', to: '' })
    await tick()
    ;[...document.querySelectorAll('.map input')].at(-2)?.focus() // the new row's old-folder field
  }
  const minutes = (n) => (n < 90 ? 'about a minute' : `about ${Math.round(n / 60)} minutes`)
  const count = (n, unit) => `${n} ${unit}${n === 1 ? '' : 's'}`
  const span = (sec) => (sec >= 3600 && sec % 3600 === 0 ? count(sec / 3600, 'hour') : sec >= 60 ? count(Math.round(sec / 60), 'minute') : count(sec, 'second'))
</script>

<div class="intro"><div><h2>Settings</h2><p>Server-wide settings for everyone on this Curator. Only admins see this page.</p></div></div>

{#if err}
  <EmptyState title="Couldn't load settings" tone="error"><p>{err}</p></EmptyState>
{:else if s}
  <section class="srow">
    <div class="lead">
      <h3>Inbox</h3>
      <p>New items in <span class="mono">{inbox}</span> show up within a minute either way. This decides whether they also get filed by themselves.</p>
    </div>
    <div class="ctl">
      <label class="switch">
        <input type="checkbox" role="switch" checked={s.auto_file} disabled={busy} onchange={(e) => setAuto(e.target.checked)} />
        <span><b>File the inbox automatically</b>
          <small>{s.auto_file ? `On: every minute, items that have sat for ${span(s.settle)} are filed.` : 'Off: items wait until an editor presses File inbox.'}</small></span>
      </label>
    </div>
  </section>

  <form class="srow" onsubmit={saveMap}>
    <div class="lead">
      <h3>Folder map {#if rows.some((r) => r.from.trim())}<span>{rows.filter((r) => r.from.trim()).length}</span>{/if}</h3>
      <p>Where items that aren't on the Asset Store go, by the folder they were in. The longest matching folder wins. Leave the category empty to keep a folder where it is.</p>
      <p>Store packages always go to their store category.</p>
    </div>
    <div class="ctl">
      <datalist id="cats">{#each cats as c}<option value={c}></option>{/each}</datalist>
      {#if rows.length}
        <div class="map">
          <span class="mh">Old folder</span><span></span><span class="mh">Category</span><span></span>
          {#each rows as r, i}
            <input bind:value={r.from} placeholder="e.g. Old/Props" aria-label="Old folder {i + 1}" />
            <Icon name="arrow" size={14} />
            <input bind:value={r.to} list="cats" placeholder="Leave where it is" aria-label="Category for {r.from || 'folder ' + (i + 1)}" />
            <button type="button" class="rm" onclick={() => rows.splice(i, 1)} aria-label="Remove {r.from || 'row ' + (i + 1)}" title="Remove"><Icon name="close" size={14} /></button>
          {/each}
        </div>
      {:else}
        <p class="none">No folders mapped yet. Curator places non-store items by what's inside them, or sends them to Needs review.</p>
      {/if}
      <div class="bar-row">
        <button type="button" class="btn" onclick={addRow}>Add folder</button>
        <span class="dim">{dirty ? 'Unsaved changes' : ''}</span>
        <button class="btn p" disabled={!dirty || busy}>Save folder map</button>
      </div>
    </div>
  </form>

  <section class="srow">
    <div class="lead">
      <h3>Asset Store</h3>
      <p>Curator looks each product up once a week for its category, cover and latest version. To re-check one asset, open it and press Re-check next to "On the store".</p>
    </div>
    <div class="ctl">
      {#if s.offline}
        <p class="none">Curator runs with <span class="mono">--offline</span>, so it never contacts the Asset Store. Restart it without that flag to look products up.</p>
      {:else}
        <dl class="stats">
          <div><dt>Products in your library</dt><dd>{s.store.products.toLocaleString()}</dd></div>
          <div class:warn={s.store.unanswered}><dt>Not answered yet</dt><dd>{s.store.unanswered.toLocaleString()}</dd></div>
        </dl>
        <div class="bar-row">
          <button class="btn" disabled={!s.store.unanswered || busy || summary?.job} onclick={() => store('/api/scan', 'Scanning; failed lookups are retried during the scan. Progress shows in the sidebar.')}>
            <Icon name="refresh" />Retry failed lookups</button>
          <button class="btn" disabled={!s.store.products || busy || summary?.job} onclick={() => confirm(`Look all ${s.store.products} products up again? It takes ${minutes(s.store.products)} (one request per second).`) && store('/api/store/recheck-all', 'Re-checking every product. Progress shows in the sidebar.')}>
            Re-check all products</button>
        </div>
      {/if}
    </div>
  </section>
{/if}
{#key msg}{#if msg}<p class="toast" role="status">{msg.text}</p>{/if}{/key}

<style>
  /* label column + control column, rules between sections; stacks on narrow screens */
  .srow { display: grid; grid-template-columns: minmax(200px, 300px) minmax(0, 1fr); gap: 16px 48px; padding: 24px 0; border-top: 1px solid var(--slice); }
  .lead { display: grid; gap: 8px; align-content: start; }
  .lead p { color: var(--dim); max-width: 46ch; }
  h3 { font-size: 14px; font-weight: 600; display: flex; gap: 8px; align-items: baseline; }
  h3 span { font: 12px var(--mono); font-weight: 400; color: var(--dim); }
  .ctl { display: grid; gap: 14px; align-content: start; min-width: 0; }
  .switch { display: flex; gap: 12px; align-items: flex-start; cursor: pointer; padding: 14px 16px; border: 1px solid var(--slice); background: var(--paper); }
  .switch input { width: 18px; height: 18px; margin-top: 1px; accent-color: var(--vio); flex: none; }
  .switch > span { display: grid; gap: 4px; }
  .switch b { font-weight: 500; }
  .switch small { color: var(--dim); font-size: 12.5px; }
  .map { display: grid; grid-template-columns: minmax(0, 1fr) 16px minmax(0, 1fr) 32px; gap: 6px 10px; align-items: center; color: var(--dim); }
  .map .mh { font-size: 11.5px; font-weight: 600; }
  .map input { min-width: 0; color: var(--txt); }
  .rm { width: 32px; height: 32px; display: grid; place-items: center; border-radius: 5px; color: var(--dim); }
  .rm:hover { color: var(--mag-ink); background: var(--hush); }
  .none { color: var(--dim); padding: 14px 16px; border: 1px dashed var(--slice-strong); }
  .bar-row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .bar-row .btn { height: 34px; }
  .bar-row .dim { flex: 1; font-size: 12px; text-align: right; }
  .bar-row .dim:empty { visibility: hidden; }
  .stats { display: flex; gap: 0; border: 1px solid var(--slice); background: var(--paper); }
  .stats div { flex: 1; padding: 12px 16px; display: grid; gap: 2px; }
  .stats div + div { border-left: 1px solid var(--slice); }
  .stats dt { font-size: 12px; color: var(--dim); }
  .stats dd { font: 600 20px var(--mono); letter-spacing: -.02em; }
  .stats .warn dd { color: var(--mag-ink); }
  @media (max-width: 900px) { .srow { grid-template-columns: minmax(0, 1fr); gap: 12px; } .bar-row .dim { text-align: left; } }
</style>
