<script>
  import Icon from './Icon.svelte'
  import EmptyState from './EmptyState.svelte'
  import { get, send, size } from './lib.js'
  let { summary, version, select, refresh, rescan, can } = $props()

  let items = $state(null)
  let choice = $state({}) // asset path -> category
  let busy = $state(false)
  let err = $state('')

  $effect(() => {
    version
    get('/api/review').then((r) => {
      ;[items, err] = [r, '']
      for (const it of r) choice[it.asset.path] ??= it.suggest?.join('/') || ''
    }).catch((e) => (err = e.message))
  })
  const cats = $derived((summary?.categories || []).map((c) => c.path))
  const ready = $derived((items || []).filter((it) => choice[it.asset.path]))
  const unreached = $derived((items || []).some((it) => it.why.startsWith('Asset Store not reached')))

  async function file(list) {
    busy = true
    try {
      await send('/api/file', list.map((it) => ({ path: it.asset.path, category: choice[it.asset.path] })))
      await refresh()
    } catch (e) {
      alert(e.message)
    } finally {
      busy = false
    }
  }
</script>

<div class="intro">
  <div><h2>Needs review</h2><p>Curator couldn't place these on its own. Pick a category and file them, or leave them here; nothing moves until you say so.</p></div>
  {#if (ready.length && can.edit) || (unreached && can.admin)}<div class="act">
    {#if unreached && can.admin}<button class="btn" disabled={busy || summary?.job} onclick={rescan} title="Scan the library now; it looks up the products the Asset Store didn't answer for"><Icon name="refresh" />Retry Asset Store lookups</button>{/if}
    {#if ready.length && can.edit}<button class="btn p" disabled={busy || summary?.job} onclick={() => file(ready)}><Icon name="check" />File {ready.length} with a category</button>{/if}
  </div>{/if}
</div>
{#if err}
  <EmptyState title="Couldn't load Needs review" tone="error"><p>{err}</p></EmptyState>
{:else if items?.length}
  <div class="box">
    {#each items as it (it.asset.id)}
      <div class="row1" style="display:grid;grid-template-columns:84px minmax(0,1fr) 260px 70px;gap:14px;padding:10px 14px;font:inherit">
        {#if it.asset.thumb}<img src={it.asset.thumb} alt="" style="width:84px;height:56px;object-fit:cover;border:1px solid var(--slice)" loading="lazy" />
        {:else}<div class="nop" style="width:84px;height:56px;background:var(--mag-chk) 0 0/10px 10px"></div>{/if}
        <button style="text-align:left;min-width:0;font:inherit" onclick={() => select(it.asset.id)}>
          <b class="ell" style="font-weight:600">{it.asset.name}</b>
          <span class="dim" style="display:block;font-size:12px">{it.from ? 'From ' + it.from.split('/').slice(0, -1).join('/') + '/ · ' : ''}{size(it.asset.size)}</span>
          <span class="mono" style="display:block;font-size:11.5px;color:var(--mag-ink)">{it.why}</span>
        </button>
        <select class="sel" style="height:34px;width:100%" bind:value={choice[it.asset.path]} disabled={!can.edit} aria-label="Category for {it.asset.name}">
          <option value="">Choose category</option>
          {#if it.suggest && !cats.includes(it.suggest.join('/'))}<option value={it.suggest.join('/')}>{it.suggest.join(' / ')} (suggested)</option>{/if}
          {#each cats as c}<option value={c}>{c.replaceAll('/', ' / ')}{it.suggest?.join('/') === c ? ' (suggested)' : ''}</option>{/each}
        </select>
        {#if can.edit}<button class="btn" class:p={choice[it.asset.path]} disabled={!choice[it.asset.path] || busy || summary?.job} onclick={() => file([it])}>File</button>{:else}<span></span>{/if}
      </div>
    {/each}
  </div>
{:else if items}
  <p class="empty">Nothing needs review.</p>
{/if}
