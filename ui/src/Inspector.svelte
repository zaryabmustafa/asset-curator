<script>
  import Icon from './Icon.svelte'
  import { get, send, size, libUrl, storeId, fullPath, copy, isModel, modelSource } from './lib.js'
  let { id, summary, close, filter = '', view3d, can, refresh } = $props()

  let data = $state(null)
  let err = $state('')
  let find = $state('')
  let toast = $state(null) // {text}; a new object re-shows the same message
  let cover = $state(0)
  let checking = $state(false)

  async function recheck() {
    const at = id // the inspector may switch assets while this runs
    checking = true
    try {
      const r = await send(`/api/asset/${at}/recheck`)
      if (at === id && data) data.asset = r
      refresh?.() // the Updates count may change
    } catch (e) {
      toast = { text: e.message }
    } finally {
      if (at === id) checking = false
    }
  }

  $effect(() => {
    data = null
    err = ''
    cover = 0
    checking = false
    get('/api/asset/' + id).then((d) => (data = d)).catch((e) => (err = e.message))
  })
  $effect(() => (find = filter))

  const a = $derived(data?.asset)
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
    {#if a.images[cover] || a.thumb}
      <img class="cover" src={a.images[cover] || a.thumb} alt="" />
    {:else}<div class="cover nop"></div>{/if}
    <div class="insb">
      <div style="display:flex;gap:8px;align-items:start">
        <div style="flex:1;min-width:0">
          <h1>{a.name}</h1>
          <div class="pub">{store?.publisher?.label || (a.packages.length ? 'Not on the Asset Store' : 'Loose files')}{#if store}<span class="chip">Asset Store</span>{/if}</div>
        </div>
        <button class="btn" style="width:30px;padding:0" onclick={close} aria-label="Close"><Icon name="close" /></button>
      </div>
      {#if a.images.length > 1}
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
          <dd>{#if a.latest}{a.latest.name}{a.latest.date ? ' · ' + new Date(a.latest.date).toLocaleDateString() : ''}
              {#if a.latest.newer}<span class="chip" style="color:var(--vio-ink);border-color:var(--vio)">newer</span>{:else}<span class="chip">up to date</span>{/if}
            {:else}<span class="dim">Not checked yet</span>{/if}
            {#if sid && can?.edit}<button class="lnk recheck" disabled={checking} onclick={recheck} title="Look this product up on the Asset Store now">{checking ? 'Checking…' : 'Re-check'}</button>{/if}</dd>
        {/if}
        {#if store?.unity_version}<dt>Min Unity</dt><dd>{store.unity_version}</dd>{/if}
        {#if store?.pubdate}<dt>Published</dt><dd>{store.pubdate}</dd>{/if}
        <dt>Size</dt><dd>{size(a.size)}</dd>
        <dt>Location</dt><dd>{fullPath(summary?.root || '', a.path)}</dd>
      </dl>
      {#if a.packages.length}
        <div class="sect"><h3>Versions on the share <span>{a.packages.length}</span></h3>
          {#each a.packages as p}
            <div class="row1"><b style="font-weight:500">{p.version || '—'}</b><span title={p.path}>{p.path.split('/').pop()}</span>
              <span class="r">{p.error ? "can't read" : size(p.size)}</span></div>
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
            {#if isModel(f.path)}<button class="lnk view3d" onclick={() => view3d(modelSource(f))} aria-label="View {f.name} in 3D">View</button>{/if}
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
