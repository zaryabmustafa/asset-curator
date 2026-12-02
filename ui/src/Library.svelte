<script>
  import Icon from './Icon.svelte'
  import Tile from './Tile.svelte'
  import EmptyState from './EmptyState.svelte'
  import { get, send, href, size, inDir, sortAssets, fullPath, plural } from './lib.js'
  let { assets, summary, route, q, sort, selected, select, refresh, version, error, walking, rescan, clearSearch, can } = $props()

  const inboxName = $derived(summary?.inbox_name || '_Unsorted')
  const special = (a) => inDir(a.path, inboxName) || inDir(a.path, '_Needs Review')
  const library = $derived(assets.filter((a) => !special(a)))
  const inbox = $derived(assets.filter((a) => inDir(a.path, inboxName)))
  const cat = $derived(route.path.startsWith('/c/') ? route.path.slice(3) : '')

  const terms = $derived(q.toLowerCase().split(/\s+/).filter(Boolean))
  const hay = (a) => [a.name, a.path, ...a.category, ...a.packages.flatMap((p) => [p.store?.title, p.store?.publisher?.label])].join(' ').toLowerCase()
  const matches = $derived(terms.length ? sortAssets(library.filter((a) => terms.every((t) => hay(a).includes(t))), sort) : [])
  const outdated = $derived(sortAssets(library.filter((a) => a.latest?.newer), sort))
  const checked = $derived(library.some((a) => a.latest))
  const inCat = $derived(cat ? sortAssets(library.filter((a) => (a.category.join('/') + '/').startsWith(cat + '/')), sort) : [])

  /** One strip per category, two levels deep: "Tools / Behavior AI". */
  const stripsOf = (all) => [...Map.groupBy(all, (a) => a.category.slice(0, 2).join('/') || '(top level)')]
    .sort((x, y) => x[0].localeCompare(y[0])).map(([k, list]) => ({ key: k, list: sortAssets(list, sort), size: list.reduce((s, a) => s + a.size, 0) }))
  const strips = $derived(stripsOf(library))
  const models = $derived(stripsOf(library.filter((a) => a.models)))

  // inbox plan: where each waiting item will go
  let plan = $state(null) // null until the server has worked it out
  let filing = $state(false)
  $effect(() => {
    version
    if (inbox.length) get('/api/inbox').then((p) => (plan = p)).catch(() => {})
  })
  /** Each inbox item: ready (has a destination), wait (the scan or the copy isn't done) or need (a person decides). */
  const WAIT = ['not looked up yet', 'not read yet', 'changed in the last few minutes']
  function stateOf(a) {
    if (!plan) return { kind: 'wait', text: 'Working out where it goes…' }
    const d = plan.moves.find((m) => m.src === a.path)?.dst.split('/').slice(0, -1).join(' / ')
    if (d && !d.startsWith('_Needs Review')) return { kind: 'ready', text: d }
    const why = plan.notes.find((n) => n.path === a.path)?.why || "Curator can't tell where it goes"
    return { kind: WAIT.some((w) => why.includes(w)) ? 'wait' : 'need', text: why }
  }
  const states = $derived(new Map(inbox.map((a) => [a.id, stateOf(a)])))
  const count = (k) => inbox.filter((a) => states.get(a.id).kind === k).length
  const ready = $derived(inbox.filter((a) => states.get(a.id).kind === 'ready'))

  async function fileInbox() {
    filing = true
    try { await send('/api/inbox/apply'); await refresh() } catch (e) { alert(e.message) } finally { filing = false }
  }
</script>

{#snippet grid(list, title, sub, meta, link, lazy)}
  <section class="strip" style={lazy ? null : 'content-visibility:visible'}>
    <div class="sh">
      <h2>{title}{#if sub}<span>&nbsp;/ {sub}</span>{/if}</h2><span class="meta">{meta}</span>
      {#if link}<div class="act"><a class="lnk" href={link[0]}>{link[1]}<Icon name="chev" size={14} /></a></div>{/if}
    </div>
    <div class="band" class:all={!lazy}>{#each list as a (a.id)}<Tile asset={a} picked={a.id === selected} onclick={() => select(a.id)} />{/each}</div>
  </section>
{/snippet}

{#snippet inboxStrip(compact)}
  <section class="strip" id="inbox" style="content-visibility:visible">
    <div class="sh">
      <h2>Inbox</h2>
      <span class="meta">{plural(inbox.length, 'item')} · {#if plan}{ready.length} ready to file · {count('need')} need you{#if count('wait')} · {count('wait')} waiting for the scan{/if}{:else}working out where they go…{/if}</span>
      <div class="act">
        {#if compact && inbox.length > 6}<a class="lnk" href="#/inbox">See all {inbox.length.toLocaleString()}<Icon name="chev" size={14} /></a>{/if}
        {#if can.edit}<button class="btn p" disabled={!ready.length || filing || summary?.job} onclick={fileInbox}><Icon name="check" />File inbox</button>{/if}
      </div>
    </div>
    <div class="band" class:all={!compact}>
      {#each compact ? inbox.slice(0, 12) : inbox as a (a.id)}
        {@const st = states.get(a.id)}
        <Tile asset={a} picked={a.id === selected} dest={st.text} need={st.kind === 'need'} wait={st.kind === 'wait'} onclick={() => select(a.id)} />
      {/each}
    </div>
  </section>
{/snippet}

{#snippet skeleton(rows)}
  {#each Array(rows) as _, r}
    <section class="strip skel" aria-hidden="true" style="content-visibility:visible">
      <div class="sh"><b class="bar1" style="width:{[150, 210, 120][r % 3]}px"></b></div>
      <div class="band">{#each Array(6) as _}<div class="t"><div class="nop"></div><div class="cap"><b class="bar1"></b><b class="bar1 s"></b></div></div>{/each}</div>
    </section>
  {/each}
{/snippet}

{#if !summary}
  {#if error}
    <EmptyState title="Can't reach the Curator server" tone="error">
      <p>The page couldn't load your library. If Curator is restarting, this fixes itself in a few seconds; otherwise check that <b>curator serve</b> is running.</p>
      {#snippet actions()}<button class="btn" onclick={refresh}>Retry now</button>{/snippet}
    </EmptyState>
  {:else}
    <div aria-busy="true" aria-label="Loading library">{@render skeleton(3)}</div>
  {/if}
{:else if !assets.length && walking}
  <EmptyState title="Reading your library" tone="busy">
    <p>Curator is walking <b>{fullPath(summary.root, '')}</b> to find every package, folder and preview. On a network share this takes a few minutes; your assets appear here as soon as it's done.</p>
    <p>After that it reads each package for its files, Asset Store details and thumbnails. You can browse and search while that runs.</p>
  </EmptyState>
  {@render skeleton(2)}
{:else if !assets.length}
  <EmptyState title="No assets in this folder yet">
    <p>Curator found nothing to catalog in <b>{fullPath(summary.root, '')}</b>. It looks for <b>.unitypackage</b>, <b>.zip</b>, <b>.rar</b> and <b>.7z</b> files, and folders with an Info image or Unity project files.</p>
    <p>Check that this is the right folder (<span class="mono">--root</span>), or drop packages into <b>{inboxName}</b> and scan again.</p>
    {#snippet actions()}{#if can.admin}<button class="btn p" onclick={rescan} disabled={summary.job || summary.scan.running}>Scan again</button>{/if}{/snippet}
  </EmptyState>
{:else if terms.length}
  {#if matches.length}
    {@render grid(matches, 'Results', '', `${matches.length.toLocaleString()} of ${plural(library.length, 'asset')}`)}
  {:else}
    <EmptyState title="No assets match “{q}”">
      <p>Asset search looks at names, publishers and categories. The file you want may be inside a package.</p>
      {#snippet actions()}
        <a class="btn p" href={href('/files', { q })}>Search files inside packages</a>
        <button class="btn" onclick={clearSearch}>Clear search</button>
      {/snippet}
    </EmptyState>
  {/if}
{:else if cat}
  {@render grid(inCat, cat.split('/')[0], cat.split('/').slice(1).join(' / '), `${plural(inCat.length, 'asset')} · ${size(inCat.reduce((s, a) => s + a.size, 0))}`)}
{:else if route.path === '/updates'}
  {#if outdated.length}
    {@render grid(outdated, 'Updates', '', `${plural(outdated.length, 'asset has', 'assets have')} a newer version on the Asset Store`)}
  {:else}
    <EmptyState title={checked ? 'Everything is up to date' : 'Not checked yet'}>
      <p>Curator compares the version inside each package with the newest one on the Asset Store. Store pages are re-checked once a week during scans{checked ? '' : '; the first check runs after your packages are read'}.</p>
    </EmptyState>
  {/if}
{:else if route.path === '/models'}
  {#each models as s (s.key)}
    {@const [top, sub] = s.key.split('/')}
    {@render grid(s.list, top, sub, `${plural(s.list.length, 'asset')} with 3D models · ${size(s.size)}`)}
  {:else}
    <EmptyState title="No 3D models yet">
      <p>Assets holding model files (<span class="mono">.fbx</span>, <span class="mono">.obj</span>, <span class="mono">.gltf</span>/<span class="mono">.glb</span>, <span class="mono">.blend</span> and more), loose or inside packages, show up here once the scan has read them.</p>
    </EmptyState>
  {/each}
{:else if route.path === '/inbox'}
  {#if inbox.length}
    {@render inboxStrip(false)}
  {:else}
    <EmptyState title="Inbox is empty">
      <p>The inbox is a drop folder: <b class="mono">{fullPath(summary.root, inboxName)}</b>. Copy new packages, zips or asset folders into it.</p>
      <p>Curator then shows where each one will go, using its Asset Store category (or your folder map, or what's inside it), and files it there when you press <b>File inbox</b>, or every minute by itself when it runs with <span class="mono">--watch</span>. Anything it can't place goes to Needs review. Every filing can be undone from the Move log.</p>
      {#snippet actions()}<a class="btn" href="#/">Back to library</a>{/snippet}
    </EmptyState>
  {/if}
{:else}
  {#if !inbox.length}
    <div class="inbox-empty" id="inbox">
      <Icon name="inbox" />
      <span><b>Inbox is empty.</b> Drop packages into <span class="mono">{fullPath(summary.root, inboxName)}</span> and Curator files them by Asset Store category.</span>
    </div>
  {:else}
    {@render inboxStrip(true)}
  {/if}
  {#each strips as s (s.key)}
    {@const [top, sub] = s.key.split('/')}
    {@render grid(s.list.slice(0, 12), top, sub, `${plural(s.list.length, 'asset')} · ${size(s.size)}`, s.list.length > 1 && [href('/c/' + s.key), `See all ${s.list.length}`], true)}
  {:else}
    <p class="empty">Everything here is still in the inbox or waiting for review.</p>
  {/each}
{/if}
