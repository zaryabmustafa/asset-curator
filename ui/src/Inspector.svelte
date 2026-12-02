<script>
  import Icon from './Icon.svelte'
  import ModelViewer from './ModelViewer.svelte'
  import { get, send, size, libUrl, storeId, fullPath, copy, isModel, modelSource, ago, day, plural } from './lib.js'
  let { id, summary, close, filter = '', view3d, can, refresh } = $props()

  let data = $state(null)
  let err = $state('')
  let find = $state('')
  let toast = $state(null) // {text}; a new object re-shows the same message
  let cover = $state(0)
  let failed = $state('') // a cover that didn't load (replaced since the list loaded): no broken-image icon
  let checking = $state(false)
  let lb // the full-screen image dialog
  const step = (d) => a.images.length > 1 && (cover = (cover + d + a.images.length) % a.images.length)

  // re-reads the folder (a package swapped by hand) and the store page, then says what it found
  async function recheck() {
    const at = id // the inspector may switch assets while this runs
    checking = true
    let msg = ''
    await send(`/api/asset/${at}/recheck`).catch((e) => (msg = e.message))
    const d = await get('/api/asset/' + at).catch(() => null) // versions and contents may have changed
    refresh?.() // the grid and the Updates count too
    if (at !== id) return
    checking = false
    if (d) data = d
    const l = d?.asset.latest
    toast = { text: msg || (!l ? 'Checked. The store page lists no version.' : l.newer ? `The store has a newer version: ${l.name}` : 'Up to date with the Asset Store') }
  }

  // an older version (packages are newest first, so never the first one); for good, after asking
  let deleting = $state(false)
  async function remove(p) {
    const file = p.path.split('/').pop()
    if (!confirm(`Delete ${file} from the library? It's deleted for good: the Move log can't bring it back.`)) return
    const at = id
    deleting = true
    let msg = `${file} was deleted.`
    await send(`/api/asset/${at}/delete-package`, { path: p.path }).catch((e) => (msg = e.message))
    const d = await get('/api/asset/' + at).catch(() => null)
    refresh?.()
    if (at !== id) return
    deleting = false
    if (d) data = d
    toast = { text: msg }
  }

  $effect(() => {
    data = null
    err = ''
    cover = 0
    checking = deleting = false
    show3d = null
    pick = 0
    shot = false
    get('/api/asset/' + id).then((d) => (data = d)).catch((e) => (err = e.message))
  })
  $effect(() => (find = filter))

  const a = $derived(data?.asset)
  // its models, the biggest (usually the main mesh) first; shown in place of the cover when it has no picture
  const models = $derived((data?.files || []).filter((f) => isModel(f.path)).sort((x, y) => y.size - x.size))
  let show3d = $state(null) // null: decide from whether there's a picture
  let pick = $state(0)
  const live3d = $derived(models.length > 0 && (show3d ?? !(a.images.length || a.thumb)))
  // a loose model finds its textures among the asset's own files, by name
  const textures = $derived(new Map((data?.files || []).filter((f) => f.url && f.kind === 'texture').map((f) => [f.name.toLowerCase(), f.url])))
  const source = (f) => ({ ...modelSource(f), textures: f.pkg ? null : textures })

  // an asset without a picture gets one: the opening view of its main model, saved for its card (Editors)
  let shot = $state(false)
  const shoots = $derived(can?.edit && !a?.thumb && !shot && pick === 0)
  async function saveShot(m, blob) {
    const at = id
    if (!blob) return
    shot = true
    const r = await fetch(`/api/asset/${at}/render?name=${encodeURIComponent(m.name)}&size=${m.size}`, { method: 'POST', body: blob }).catch(() => null)
    if (r?.ok) refresh?.() // the grid shows it
  }
  const store = $derived(a?.packages.find((p) => p.store)?.store)
  const sid = $derived(a && storeId(a))
  const main = $derived(a?.packages[0])
  const shown = $derived.by(() => {
    const t = find.toLowerCase().split(/\s+/).filter(Boolean)
    return (data?.files || []).filter((f) => t.every((x) => f.path.toLowerCase().includes(x)))
  })

  async function copyPath() {
    await copy(fullPath(summary?.root || '', a.packages.length === 1 ? main.path : a.path))
    toast = { text: 'Path copied. Paste it into Assets › Import Package › Custom Package.' }
  }
</script>

<aside class="ins" aria-label="Asset details">
  {#if err}
    <div class="insb"><p>{err}</p><button class="btn" onclick={close}>Close</button></div>
  {:else if a}
    {#if live3d}
      {@const m = models[pick] || models[0]}
      {#key m.path}<ModelViewer inline {...source(m)} onexpand={() => view3d(source(m))} onshot={shoots ? (b) => saveShot(m, b) : null} />{/key}
    {:else if (a.images[cover] || a.thumb) && failed !== (a.images[cover] || a.thumb)}
      <button class="zoom" onclick={() => lb.showModal()} aria-label="View image full screen"><img class="cover" src={a.images[cover] || a.thumb} alt="" onerror={(e) => (failed = e.currentTarget.getAttribute('src'))} /></button>
      <dialog bind:this={lb} class="lb" aria-label="Images of {a.name}" onkeydown={(e) => (e.key === 'ArrowLeft' ? step(-1) : e.key === 'ArrowRight' && step(1))}
        onclick={(e) => e.target === lb && lb.close()}>
        <img src={a.images[cover] || a.thumb} alt="" />
        <button class="btn x" onclick={() => lb.close()} aria-label="Close"><Icon name="close" /></button>
        {#if a.images.length > 1}
          <button class="btn nav back" onclick={() => step(-1)} aria-label="Previous image"><Icon name="chev" /></button>
          <button class="btn nav" onclick={() => step(1)} aria-label="Next image"><Icon name="chev" /></button>
          <span class="n mono">{cover + 1} / {a.images.length}</span>
        {/if}
      </dialog>
    {:else}<div class="cover nop"></div>{/if}
    <div class="insb">
      <div style="display:flex;gap:8px;align-items:start">
        <div style="flex:1;min-width:0">
          <h1>{a.name}</h1>
          <div class="pub">{store?.publisher?.label || (a.packages.length ? 'Not on the Asset Store' : 'Loose files')}{#if store}<span class="chip">Asset Store</span>{/if}</div>
        </div>
        <button class="btn" style="width:30px;padding:0" onclick={close} aria-label="Close"><Icon name="close" /></button>
      </div>
      {#if models.length && (models.length > 1 || !live3d || a.images.length || a.thumb)}
        <div class="m3d">
          {#if live3d && models.length > 1}
            <select class="sel" bind:value={pick} aria-label="Model to show">
              {#each models.slice(0, 300) as m, i}<option value={i}>{m.name}</option>{/each}
            </select>
          {/if}
          {#if !live3d}<button class="btn" onclick={() => (show3d = true)}><Icon name="cube" />View in 3D</button>
          {:else if a.images.length || a.thumb}<button class="btn" onclick={() => (show3d = false)}>Show pictures</button>{/if}
          <span class="dim mono">{plural(models.length, 'model')}</span>
        </div>
      {/if}
      {#if a.images.length > 1 && !live3d}
        <div style="display:flex;gap:6px;overflow-x:auto">
          {#each a.images as img, i}<button onclick={() => (cover = i)}><img class="pv" style="width:56px;height:38px;{i === cover ? 'border-color:var(--vio)' : ''}" src={img} alt="" loading="lazy" /></button>{/each}
        </div>
      {/if}
      <div class="acts">
        <button class="btn p" onclick={copyPath}><Icon name="copy" />Copy path</button>
        {#if sid}
          <a class="btn" href="https://assetstore.unity.com/packages/slug/{sid}" target="_blank" rel="noopener"><Icon name="ext" />Asset Store</a>
        {:else}
          <a class="btn" href="https://assetstore.unity.com/?q={encodeURIComponent(a.name.replace(/\bv?\d+(\.\d+)+\w*/g, ''))}" target="_blank" rel="noopener"><Icon name="search" />Search store</a>
        {/if}
        {#if main}<a class="btn" href={libUrl(main.path)} download><Icon name="download" />Download</a>{/if}
      </div>
      <dl>
        <dt>Category</dt><dd>{a.category.join(' / ') || '—'}</dd>
        {#if store?.category?.label}<dt>Store category</dt><dd>{store.category.label}</dd>{/if}
        {#if a.version}<dt>Version</dt><dd>{a.version}</dd>{/if}
        {#if a.latest || (sid && can?.edit)}
          <dt>On the store</dt>
          <dd class="store">
            {#if a.latest}<span>{a.latest.name}</span>{#if a.latest.date}<span class="dim">· {day(a.latest.date)}</span>{/if}
              {#if a.latest.newer}<span class="chip new">newer</span>{:else}<span class="chip">up to date</span>{/if}
            {:else}<span class="dim">Not checked yet</span>{/if}
            {#if a.latest?.checked || (sid && can?.edit)}
              <span class="seen">
                {#if a.latest?.checked}<span>Checked {ago(a.latest.checked)}</span>{/if}
                {#if sid && can?.edit}<button class="lnk" class:spin={checking} disabled={checking} onclick={recheck}
                    title="Read this asset's folder again and look it up on the Asset Store"><Icon name="refresh" size={13} />{checking ? 'Checking…' : 'Re-check'}</button>{/if}
              </span>
            {/if}
          </dd>
        {/if}
        {#if store?.unity_version}<dt>Min Unity</dt><dd>{store.unity_version}</dd>{/if}
        {#if store?.pubdate}<dt>Published</dt><dd>{store.pubdate}</dd>{/if}
        <dt>Size</dt><dd>{size(a.size)}</dd>
        <dt>Location</dt><dd>{fullPath(summary?.root || '', a.path)}</dd>
      </dl>
      {#if a.packages.length}
        <div class="sect"><h3>Versions on the share <span>{a.packages.length}</span></h3>
          {#each a.packages as p, i}
            <div class="row1"><b style="font-weight:500">{p.version || '—'}</b><span title={p.path}>{p.path.split('/').pop()}</span>
              <span class="r">{p.error ? "can't read" : size(p.size)}</span>
              {#if i && can?.admin}<button class="lnk del" disabled={deleting} onclick={() => remove(p)} aria-label="Delete {p.path.split('/').pop()}">Delete</button>{/if}</div>
          {/each}
        </div>
      {/if}
      <div class="sect">
        <h3>Contents <span>{(data.files.length >= 5000 ? '5,000+' : data.files.length.toLocaleString())} files</span></h3>
        {#if data.files.length > 8}<input class="filter" bind:value={find} placeholder="Filter files" aria-label="Filter files" />{/if}
        {#each shown.slice(0, 300) as f}
          <div class="row1">
            {#if f.preview}<img class="pv" src={f.preview} alt="" loading="lazy" />{:else}<span class="pv kd" class:model={f.kind === 'model'} title={f.kind}>{f.kind.slice(0, 3)}</span>{/if}
            <span title={f.path}>{f.path}</span>
            {#if f.url && f.kind === 'audio'}<audio controls preload="none" src={f.url} style="height:26px;width:120px"></audio>
            {:else}<span class="r">{size(f.size)}</span>{/if}
            {#if isModel(f.path)}<button class="lnk view3d" onclick={() => view3d(source(f))} aria-label="View {f.name} in 3D">View</button>{/if}
          </div>
        {:else}<p class="dim">{data.files.length ? 'No files match.' : 'Not indexed yet, or nothing to list.'}</p>{/each}
        {#if shown.length > 300}<p class="dim" style="margin-top:6px">+ {(shown.length - 300).toLocaleString()} more, refine the filter</p>{/if}
      </div>
    </div>
  {:else}
    <div class="cover nop"></div>
  {/if}
</aside>
{#key toast}{#if toast}<div class="toast" role="status">{toast.text}</div>{/if}{/key}

<style>
  .zoom { display: block; width: 100%; padding: 0; border: 0; background: none; cursor: zoom-in; flex: none; }
  /* always dark: a light frame around artwork reads as glare */
  .lb { position: fixed; inset: 0; width: 100%; height: 100%; max-width: none; max-height: none; margin: 0; padding: 48px 56px;
    border: 0; background: var(--ink); display: flex; align-items: center; justify-content: center; overflow: hidden; cursor: zoom-out; }
  .lb:not([open]) { display: none; }
  .lb::backdrop { background: transparent; }
  /* the ink comes up, then the image settles into it */
  .lb[open] { animation: fade .18s ease-out; }
  @media (prefers-reduced-motion: no-preference) { .lb[open] img { animation: lb-img .32s var(--out); } }
  @keyframes lb-img { from { opacity: 0; scale: .96; } }
  .lb img { max-width: 100%; max-height: 100%; min-width: 0; min-height: 0; object-fit: contain; cursor: default; }
  .lb .btn { position: absolute; width: 36px; padding: 0; background: var(--ink-2); border-color: var(--ink-3); color: var(--bone); }
  .lb .btn:hover { background: var(--ink-3); }
  .x { top: 10px; right: 10px; }
  .nav { top: 50%; right: 10px; transform: translateY(-50%); height: 56px; }
  .nav.back { right: auto; left: 10px; transform: translateY(-50%) rotate(180deg); }
  .n { position: absolute; bottom: 14px; left: 50%; transform: translateX(-50%); color: var(--bone-dim); font-size: 12px; }
  .m3d { display: flex; align-items: center; gap: 8px; }
  .m3d .sel { flex: 1; min-width: 0; }
  .m3d span { margin-left: auto; font-size: 12px; white-space: nowrap; }
  .store { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 6px; }
  .store .chip { margin-left: 2px; }
  .new { color: var(--vio-ink); border-color: var(--vio); }
  .seen { flex-basis: 100%; display: flex; align-items: center; gap: 12px; font: 12px var(--sans); color: var(--dim); }
  .seen .lnk:disabled, .del:disabled { color: var(--dim); cursor: default; }
  .del { flex: none; font: 500 12px var(--sans); color: var(--mag-ink); }
  .spin :global(.ic) { animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin :global(.ic) { animation: none; } }
  @media (max-width: 600px) { .lb { padding: 52px 8px; } .nav { top: auto; bottom: 8px; transform: none; height: 36px; } .nav.back { transform: rotate(180deg); } }
</style>
