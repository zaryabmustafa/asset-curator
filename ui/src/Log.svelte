<script>
  import Icon from './Icon.svelte'
  import EmptyState from './EmptyState.svelte'
  import { get, send } from './lib.js'
  let { version, refresh, can } = $props()

  let data = $state(null)
  let open = $state(null)
  let busy = $state(false)
  let err = $state('')

  $effect(() => {
    version
    get('/api/log').then((d) => ((data = d), (err = ''))).catch((e) => (err = e.message))
  })

  const plan = $derived(data?.plan)
  const moving = $derived((plan?.moves || []).filter((m) => m.kind !== 'delete'))
  const dropped = $derived((plan?.moves.length || 0) - moving.length)
  const toReview = $derived(moving.filter((m) => m.dst.startsWith('_Needs Review')).length)
  const byTop = $derived(Object.entries(Object.groupBy(moving, (m) => m.dst.split('/')[0]))
    .filter(([k]) => k !== '_Needs Review').map(([k, l]) => [k, l.length]).sort((a, b) => b[1] - a[1]))
  const when = (ms) => new Date(+ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
  const trigger = { inbox: 'Inbox', all: 'Re-sort of whole library', manual: 'Filed by hand', recheck: 'Renamed by Re-check' }

  async function act(url, body, method) {
    busy = true
    try { await send(url, body, method); await refresh() } catch (e) { alert(e.message) } finally { busy = false }
  }
</script>

{#snippet move(m, css, size)}
  <div class="row1" style="display:grid;grid-template-columns:minmax(0,1fr) 18px minmax(0,1fr);{css}">
    <span class="dim">{m.src}</span><span style="color:var(--vio)"><Icon name="arrow" {size} /></span>{#if m.kind === 'delete'}<span style="color:var(--mag-ink)">deleted: an older version</span>{:else}<span>{m.dst}</span>{/if}
  </div>
{/snippet}

<div class="intro">
  <div><h2>Move log</h2><p>Every move Curator makes is recorded here and can be undone. Deletions can't be undone; they're listed under Deleted.</p></div>
  {#if !plan && can.admin}<div class="act"><button class="btn" disabled={busy} onclick={() => act('/api/plan')}>Preview re-sort of whole library</button></div>{/if}
</div>

{#if plan}
  <div class="box" style="border-color:var(--vio)">
    <div class="sh" style="padding:14px 16px;border-bottom:1px solid var(--slice)">
      <h2>Re-sort preview</h2><span class="meta">dry run · {when(plan.created)}</span>
      {#if can.admin}<div class="act">
        <button class="btn" disabled={busy} onclick={() => act('/api/plan', undefined, 'DELETE')}>Discard</button>
        <button class="btn p" disabled={busy || !plan.moves.length} onclick={() => act('/api/plan/apply')}><Icon name="check" />Apply {plan.moves.length.toLocaleString()} changes</button>
      </div>{/if}
    </div>
    <div style="display:flex;gap:28px;padding:12px 16px;flex-wrap:wrap">
      <span><b class="mono">{moving.length.toLocaleString()}</b> to move</span>
      <span><b class="mono" style="color:var(--mag-ink)">{toReview}</b> to Needs review</span>
      <span><b class="mono" style={dropped ? 'color:var(--mag-ink)' : ''}>{dropped}</b> deleted</span>
      {#each byTop.slice(0, 6) as [top, n]}<span class="dim">{top} <b class="mono" style="color:var(--txt)">{n}</b></span>{/each}
    </div>
    {#each plan.moves.slice(0, 8) as m}{@render move(m, 'padding:0 16px', 14)}{/each}
    {#if plan.moves.length > 8}<div class="row1 dim" style="padding:0 16px">+ {(plan.moves.length - 8).toLocaleString()} more · every move is logged and can be undone{dropped ? '; deletions can\'t be' : ''}</div>{/if}
  </div>
{/if}

<h3 style="font-size:15px;font-weight:600;margin:22px 0 8px">History</h3>
{#if err}
  <EmptyState title="Couldn't load the move log" tone="error"><p>{err}</p></EmptyState>
{:else if data?.runs.length}
  <div class="box">
    {#each data.runs as r (r.run)}
      <div class="row1 log-row" style="{r.undone ? 'color:var(--dim)' : ''}">
        <button style="display:contents;font:inherit" onclick={() => (open = open === r.run ? null : r.run)}>
          <span class="mono when">{when(r.run)}</span>
          <span class="ell why">{trigger[r.trigger] || r.trigger}{r.by ? ' · ' + (r.by === 'auto' ? 'automatic' : r.by) : ''}{r.undone && r.undone_by ? ' · undone by ' + r.undone_by : ''}</span>
          <span class="mono r">{#if r.undone}<s>{r.moves.length}</s> undone{:else}{r.moves.length} moved{/if}</span>
        </button>
        {#if !r.undone && can.admin}<button class="lnk" style="flex:none;margin-left:12px" disabled={busy} onclick={() => act('/api/undo', { run: r.run })}><Icon name="undo" size={14} />Undo</button>{/if}
      </div>
      {#if open === r.run}
        {#each r.moves as m}{@render move(m, 'padding:0 14px 0 28px;background:var(--hush)', 13)}{/each}
      {/if}
    {/each}
  </div>
{:else if data}
  <p class="empty">No moves yet.</p>
{/if}

{#if data?.deleted?.length}
  <h3 style="font-size:15px;font-weight:600;margin:22px 0 8px">Deleted <span class="dim mono" style="font-size:12px;font-weight:400">for good · newest first</span></h3>
  <div class="box">
    {#each data.deleted as d}
      <div class="row1 log-row">
        <span class="mono when">{when(d.at)}</span>
        <span class="why" style="display:grid;padding:6px 0">
          <span class="ell" title={d.deleted}>{d.deleted}</span>
          <small class="ell dim" style="font-size:12px" title={d.why}>{d.why || 'deleted in the detail panel'}{d.by ? ' · ' + (d.by === 'auto' ? 'automatic' : d.by) : ''}</small>
        </span>
      </div>
    {/each}
  </div>
{/if}
