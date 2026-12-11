<script>
  import Icon from './Icon.svelte'
  import EmptyState from './EmptyState.svelte'
  import { tick } from 'svelte'
  import { get, send, size, plural as count } from './lib.js'
  let { summary, refresh } = $props()

  let s = $state(null) // {auto_file, settle, folders, offline, store: {products, unanswered}}
  let err = $state('')
  let rows = $state([]) // folder map as [{from, to}]; to '' = leave it where it is
  let saved = $state('') // JSON of the last saved map, to know when there are changes
  let msg = $state('')
  let busy = $state(false)
  let covers = $state(null) // cover preview: [{id, name, path, thumb, cover, replaces}]
  let older = $state(null) // older versions preview: [{path, size, version, newer}]

  const toMap = () => Object.fromEntries(rows.filter((r) => r.from.trim()).map((r) => [r.from.trim().replace(/^\/+|\/+$/g, ''), r.to.trim().replace(/^\/+|\/+$/g, '') || null]))
  const dirty = $derived(JSON.stringify(toMap()) !== saved)
  const cats = $derived((summary?.categories || []).map((c) => c.path))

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
  const setCovers = (el) => {
    const on = el.checked
    if (on && !confirm('Turn on cover replacement? From the next scan, folders with a store package get the Asset Store cover as Info.jpg and their older Info images are deleted. Deleted images cannot be brought back from the Move log.')) return (el.checked = false)
    run(async () => { await send('/api/settings', { replace_covers: on }); s.replace_covers = on }, on ? 'Covers are replaced on the next scan. Press Replace now to start one.' : 'Info images are left as they are.')
  }
  const previewCovers = () => run(async () => { covers = await get('/api/covers/preview') }, 'Preview ready. Nothing has changed on disk.')
  const deletes = $derived((covers || []).reduce((n, c) => n + c.replaces.length, 0))
  const store = (path, done) => run(async () => { await send(path); await refresh() }, done)
  const findOlder = () => run(async () => { older = await get('/api/older') }, 'Preview ready. Nothing has changed on disk.')
  const olderSize = $derived((older || []).reduce((n, o) => n + o.size, 0))
  const deleteOlder = () => confirm(`Delete ${count(older.length, 'older version')} (${size(olderSize)}) for good? They can't be brought back from the Move log.`) &&
    run(async () => { await send('/api/older/delete', { paths: older.map((o) => o.path) }); older = null; await refresh() }, 'Deleting older versions. Progress shows in the sidebar; each one is listed in the Move log.')
  async function addRow() {
    rows.push({ from: '', to: '' })
    await tick()
    ;[...document.querySelectorAll('.map input')].at(-2)?.focus() // the new row's old-folder field
  }
  const minutes = (n) => (n < 90 ? 'about a minute' : `about ${Math.round(n / 60)} minutes`)
  const span = (sec) => (sec >= 3600 && sec % 3600 === 0 ? count(sec / 3600, 'hour') : sec >= 60 ? count(Math.round(sec / 60), 'minute') : count(sec, 'second'))
</script>

<div class="intro"><div><h2>Settings</h2><p>Server-wide settings for everyone on this Curator. Only admins see this page.</p></div></div>

{#if err}
  <EmptyState title="Couldn't load settings" tone="error"><p>{err}</p></EmptyState>
{:else if s}
  <section class="srow">
    <div class="lead">
      <h3>Inbox</h3>
      <p>New items in the inbox show up within a minute either way. This decides whether they also get filed by themselves.</p>
    </div>
    <div class="ctl">
      <dl class="where">
        <div><dt>Inbox folder</dt><dd><span class="mono">{s.inbox}</span> in the library</dd></div>
        <div><dt>Drop folder</dt><dd>{#if s.drop}<span class="mono">{s.drop}</span>, its own mount: items move into the inbox once they've sat for {span(s.settle)}{:else}<span class="dim">None. Set <span class="mono">CURATOR_DROP</span> to add one on its own mount.</span>{/if}</dd></div>
      </dl>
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

  <section class="srow">
    <div class="lead">
      <h3>Store covers</h3>
      <p>When on, each scan saves the Asset Store cover beside a store package as <span class="mono">Info.jpg</span> and deletes that folder's older Info images.</p>
      <p>Deleted images can't be restored from the Move log. Preview first.</p>
    </div>
    <div class="ctl">
      <label class="switch">
        <input type="checkbox" role="switch" checked={s.replace_covers} disabled={busy || s.offline} onchange={(e) => setCovers(e.target)} />
        <span><b>Replace Info images with store covers</b>
          <small>{s.offline ? 'Unavailable: Curator runs with --offline.' : s.replace_covers ? 'On: scans write Info.jpg and delete older Info images.' : 'Off: Info images are never touched.'}</small></span>
      </label>
      <div class="bar-row">
        <button class="btn" disabled={busy} onclick={previewCovers}>Preview changes</button>
        {#if s.replace_covers}<button class="btn" disabled={busy || summary?.job} onclick={() => store('/api/scan', 'Scanning; covers are replaced as it goes. Progress shows in the sidebar.')}><Icon name="refresh" />Replace now</button>{/if}
      </div>
      {#if covers}
        {#if covers.length}
          <dl class="stats">
            <div><dt>Folders that would get a new cover</dt><dd>{covers.length.toLocaleString()}</dd></div>
            <div class:warn={deletes}><dt>Info images that would be deleted</dt><dd>{deletes.toLocaleString()}</dd></div>
          </dl>
          <ul class="cov">
            {#each covers.slice(0, 100) as c (c.id)}
              <li>
                <span class="pair">
                  {#if c.thumb}<img src={c.thumb} alt="Current cover of {c.name}" loading="lazy" />{:else}<i class="none-img">none</i>{/if}
                  <Icon name="arrow" size={14} />
                  {#if c.cover}<img src={c.cover} alt="Store cover of {c.name}" loading="lazy" referrerpolicy="no-referrer" />{:else}<i class="none-img" title="The store hasn't been looked up for this product yet; the next scan does">later</i>{/if}
                </span>
                <span class="what"><b>{c.name}</b><span class="mono dim">{c.path}</span>
                  <small>{c.replaces.length ? 'Deletes ' + c.replaces.join(', ') : 'Adds Info.jpg; nothing deleted'}</small></span>
              </li>
            {/each}
          </ul>
          {#if covers.length > 100}<p class="dim small">And {(covers.length - 100).toLocaleString()} more folders.</p>{/if}
        {:else}
          <p class="none">Nothing to change: every store folder already has its store cover.</p>
        {/if}
      {/if}
    </div>
  </section>

  <section class="srow">
    <div class="lead">
      <h3>Older versions</h3>
      <p>When the library has a newer version of an Asset Store product, an older one arriving in the inbox is deleted when it's filed. Curator compares the store's version IDs, never file dates.</p>
      <p>This finds older versions already in the library. Deleted packages can't be restored from the Move log.</p>
    </div>
    <div class="ctl">
      <div class="bar-row">
        <button class="btn" disabled={busy} onclick={findOlder}>Find older versions</button>
        {#if older?.length}<button class="btn danger" disabled={busy || summary?.job} onclick={deleteOlder}>Delete {count(older.length, 'older version')}</button>{/if}
      </div>
      {#if older}
        {#if older.length}
          <dl class="stats">
            <div class="warn"><dt>Older versions that would be deleted</dt><dd>{older.length.toLocaleString()}</dd></div>
            <div><dt>Space freed</dt><dd>{size(olderSize)}</dd></div>
          </dl>
          <ul class="cov">
            {#each older.slice(0, 200) as o (o.path)}
              <li>
                <span class="what"><b>{o.path.split('/').pop()}</b><span class="mono dim">{o.path}</span>
                  <small class="keep">Keeps {o.newer}</small></span>
                <span class="mono dim sz">{size(o.size)}</span>
              </li>
            {/each}
          </ul>
          {#if older.length > 200}<p class="dim small">And {(older.length - 200).toLocaleString()} more.</p>{/if}
        {:else}
          <p class="none">No older versions: every Asset Store product here is only its newest version.</p>
        {/if}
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
  .where { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; font-size: 12.5px; }
  .where div { display: grid; grid-template-columns: 100px minmax(0, 1fr); gap: 12px; }
  .where dt { color: var(--dim); }
  .where dd { overflow-wrap: anywhere; }
  .cov { list-style: none; border: 1px solid var(--slice); background: var(--paper); max-height: 520px; overflow-y: auto; }
  .cov li { display: flex; gap: 14px; align-items: center; padding: 8px 12px; border-top: 1px solid var(--rule); }
  .cov li:first-child { border-top: 0; }
  .pair { flex: none; display: flex; gap: 6px; align-items: center; color: var(--dim); }
  .pair img, .none-img { width: 72px; height: 48px; object-fit: cover; border: 1px solid var(--slice); background: var(--img-bg); }
  .none-img { display: grid; place-items: center; font: 11px var(--mono); font-style: normal; color: var(--dim); background: var(--nop) 0 0 / 8px 8px; }
  .what { min-width: 0; display: grid; gap: 2px; }
  .what b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .what .mono { font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .what small { font-size: 12px; color: var(--mag-ink); }
  .small { font-size: 12px; }
  .what small.keep { color: var(--dim); }
  .sz { margin-left: auto; flex: none; font-size: 12px; }
  .btn.danger { color: var(--mag-ink); border-color: var(--mag); }
  .btn.danger:hover:not(:disabled) { background: var(--mag-wash); }
  @media (max-width: 900px) { .srow { grid-template-columns: minmax(0, 1fr); gap: 12px; } .bar-row .dim { text-align: left; } }
</style>
