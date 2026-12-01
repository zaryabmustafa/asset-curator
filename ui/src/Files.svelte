<script>
  import Icon from './Icon.svelte'
  import { get, size, isModel, modelSource, plural } from './lib.js'
  let { q, kind, selected, select, nav, view3d } = $props()

  let res = $state(null)
  let err = $state('')
  let playing = $state(null)
  let timer

  $effect(() => {
    const query = q, k = kind
    clearTimeout(timer)
    if (!query.trim()) return (res = null)
    timer = setTimeout(() => {
      get(`/api/files?q=${encodeURIComponent(query)}${k ? '&kind=' + k : ''}`).then((r) => ((res = r), (err = ''))).catch((e) => (err = e.message))
    }, 200)
  })

  /** Split a name into plain/matched parts, so highlighting needs no HTML injection. */
  function parts(text) {
    const t = q.toLowerCase().split(/\s+/).filter(Boolean)
    if (!t.length) return [[text, false]]
    const re = new RegExp('(' + t.map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|') + ')', 'ig')
    return text.split(re).filter(Boolean).map((s) => [s, t.includes(s.toLowerCase())])
  }
</script>

{#if !q.trim()}
  <p class="empty">Search every file inside every package, e.g. <b>explosion wav</b> or <b>soldier prefab</b>.</p>
{:else if err}
  <p class="empty">{err}</p>
{:else if res}
  <div class="chips">
    <button class="chipf" class:on={!kind} onclick={() => nav('/files', { q })}>All <span>{res.total}</span></button>
    {#each Object.entries(res.kinds).sort((a, b) => b[1] - a[1]) as [k, n]}
      <button class="chipf" class:on={kind === k} onclick={() => nav('/files', { q, kind: k })}>{k} <span>{n}</span></button>
    {/each}
    <span class="dim mono" style="margin-left:auto">{res.total >= 2000 ? '2,000+ files' : plural(res.total, 'file')} in {plural(res.groups.length, 'asset')}</span>
  </div>
  {#each res.groups as g (g.asset.id)}
    <div class="box" style="margin-top:14px">
      <button class="row1" style="width:100%;padding:8px 12px;background:var(--hush);border-top:0;font:inherit" onclick={() => select(g.asset.id)}>
        {#if g.asset.thumb}<img class="pv lg" style="width:54px" src={g.asset.thumb} alt="" loading="lazy" />{:else}<span class="pv lg" style="width:54px"></span>{/if}
        <b class="ell" style="font-weight:600;flex:0 1 auto;min-width:0">{g.asset.name}</b>
        <span class="dim mono">{g.asset.category.join(' / ')} · {plural(g.count, 'match', 'matches')}</span>
        <span class="lnk r" style="flex:none">Open asset</span>
      </button>
      {#each g.files.slice(0, 50) as f}
        <div class="row1" style="padding:0 12px;min-height:50px;{g.asset.id === selected ? 'background:var(--vio-wash)' : ''}">
          {#if f.url && f.kind === 'audio'}
            <button class="pv lg" style="display:grid;place-items:center;background:var(--sel-bg);color:var(--sel-fg);border-color:var(--sel-bg)"
              aria-label="Play {f.name}" onclick={() => (playing = playing === f.url ? null : f.url)}><Icon name="play" size={14} /></button>
          {:else if f.preview}<img class="pv lg" src={f.preview} alt="" loading="lazy" />
          {:else}<span class="pv lg"></span>{/if}
          <button style="flex:1;min-width:0;text-align:left;font:inherit" onclick={() => select(g.asset.id)}>
            <b class="ell" style="font:500 13px var(--sans);color:var(--txt)">{#each parts(f.name) as [s, m]}{#if m}<mark>{s}</mark>{:else}{s}{/if}{/each}</b>
            <span class="ell dim">{#if f.version}<b style="font-weight:500;color:var(--txt-2)">v{f.version}</b> · {/if}{f.path}</span>
          </button>
          {#if f.url && playing === f.url}<audio src={f.url} autoplay controls style="height:28px;width:180px" onended={() => (playing = null)}></audio>{/if}
          {#if isModel(f.path)}<button class="btn" style="height:26px;flex:none" onclick={() => view3d(modelSource(f))}>View in 3D</button>{/if}
          <span class="chip" style="flex:none">{f.kind}</span>
          <span class="r" style="width:64px;text-align:right">{size(f.size)}</span>
        </div>
      {/each}
      {#if g.files.length > 50}<div class="row1 dim" style="padding:0 12px">+ {g.files.length - 50} more in this asset</div>{/if}
    </div>
  {:else}<p class="empty">No files match “{q}”.</p>{/each}
{/if}
