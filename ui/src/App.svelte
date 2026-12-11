<script>
  import { onMount } from 'svelte'
  import { slide } from 'svelte/transition'
  import Icon from './Icon.svelte'
  import Mark from './Mark.svelte'
  import Library from './Library.svelte'
  import Inspector from './Inspector.svelte'
  import Files from './Files.svelte'
  import Review from './Review.svelte'
  import Log from './Log.svelte'
  import ModelViewer from './ModelViewer.svelte'
  import Login from './Login.svelte'
  import Users from './Users.svelte'
  import Settings from './Settings.svelte'
  import Account from './Account.svelte'
  import { get, send, parseRoute, href, size, ago, signedOut, darkQuery, applyTheme, setTheme, inDir, addedAt } from './lib.js'

  let route = $state(parseRoute())
  let summary = $state(null)
  let assets = $state([])
  let version = $state(0) // bumps when a job or scan finishes, so views reload
  let error = $state('')
  let lastOk = $state(0) // when the server last answered
  let sort = $state(localStorage.getItem('curator-sort') || 'new')
  let tile = $state(localStorage.getItem('curator-tile') || 'M')
  let searchEl = $state()
  let model = $state(null) // the file open in the 3D viewer
  let me = $state(undefined) // undefined: checking; null: signed out; else {name, role, signin}
  const can = $derived({ edit: me?.role === 'editor' || me?.role === 'admin', admin: me?.role === 'admin' })
  signedOut.handler = () => (me = null)
  let theme = $state(applyTheme()) // 'light' | 'dark', what is showing now
  const still = matchMedia('(prefers-reduced-motion: reduce)')
  // the whole page crossfades between themes where the browser can, instead of flashing
  const swapTheme = () => {
    const root = document.documentElement
    root.classList.add('swap') // no colour easing: everything changes in the same frame
    const go = () => {
      theme = setTheme(other) // a view transition calls this a frame later, so the class comes off after it
      requestAnimationFrame(() => requestAnimationFrame(() => root.classList.remove('swap')))
    }
    document.startViewTransition && !still.matches ? document.startViewTransition(go) : go()
  }
  const other = $derived(theme === 'dark' ? 'light' : 'dark')
  async function signOut() {
    await send('/api/logout').catch(() => {})
    me = null
  }

  const view = $derived(route.path.split('/')[1] || 'library')
  const filed = $derived(assets.filter((a) => !inDir(a.path, summary?.inbox_name || '_Unsorted') && !inDir(a.path, '_Needs Review')))
  const models = $derived(filed.filter((a) => a.models).length)
  const week = $derived(filed.filter((a) => addedAt(a) > Date.now() / 1000 - 7 * 86400).length) // added in the last 7 days
  const q = $derived(route.params.get('q') || '')
  const selected = $derived(route.params.get('a'))
  const scope = $derived(view === 'files' ? 'files' : 'assets')
  const tops = $derived((summary?.categories || []).filter((c) => !c.path.includes('/')))
  const openTop = $derived(route.path.startsWith('/c/') ? route.path.slice(3).split('/')[0] : '')
  const subsOf = (top) => (summary?.categories || []).filter((s) => s.path.startsWith(top + '/'))
  // on a phone the rail is a scrolling strip: keep the current view's link in sight
  let railEl = $state()
  $effect(() => {
    view
    const on = railEl?.querySelector('.nv.on')
    if (!on || railEl.scrollWidth <= railEl.clientWidth) return
    const [r, o] = [railEl.getBoundingClientRect(), on.getBoundingClientRect()]
    if (o.left < r.left || o.right > r.right) railEl.scrollTo({ left: railEl.scrollLeft + o.left - r.left - 8, behavior: still.matches ? 'auto' : 'smooth' })
  })
  let open = $state({}) // expanded categories in the rail; the one you're viewing opens itself
  $effect(() => {
    if (openTop) open[openTop] = true
  })

  $effect(() => localStorage.setItem('curator-sort', sort))
  $effect(() => {
    localStorage.setItem('curator-tile', tile)
    document.documentElement.style.setProperty('--tile', { S: '150px', M: '190px', L: '250px' }[tile])
  })

  /** Change the hash without growing history on every keystroke. */
  function nav(path, params, replace = false) {
    const h = href(path, params)
    replace ? history.replaceState(null, '', h) : (location.hash = h)
    route = parseRoute()
  }
  const select = (id = '') => nav(route.path, { ...Object.fromEntries(route.params), a: id }) // no id: close the inspector
  const setQuery = (v) => nav(scope === 'files' ? '/files' : ['library', 'c', 'inbox', 'updates'].includes(view) ? route.path : '/', { q: v, a: selected }, true)

  let lastKey = ''
  let bumped = 0
  // only the files listed, and only those with an identical copy in the library (checked on the server)
  async function deleteDupes(list) {
    const total = list.reduce((n, f) => n + f.size, 0)
    if (!confirm(`Delete ${list.length.toLocaleString()} duplicates (${size(total)}) for good? Each is compared byte for byte with its copy in the library first, and kept if it differs or has none. They can't be brought back from the Move log.`)) return
    try { await send('/api/duplicates/delete', { paths: list.map((f) => f.path) }); await refresh() } catch (e) { alert(e.message) }
  }

  async function refresh(force = false) {
    if (!me) return
    try {
      summary = await get('/api/summary')
      error = ''
      lastOk = Date.now()
      // reload assets when a scan or job finishes or the asset count changes. While packages are being read the
      // asset list stays as it is (the scan rewrites it at the end), so views that follow the reading (inbox plan,
      // Needs review) reload every 30 s instead of the whole library every few packages.
      const key = `${summary.scan.last}|${summary.job}|${summary.counts.assets}`
      if (force === true || key !== lastKey) { // true: one asset was re-read (Re-check), not a scan
        if (lastKey) version++
        lastKey = key
        bumped = Date.now()
        assets = await get('/api/assets')
      } else if (summary.scan.running && summary.scan.done && Date.now() - bumped > 30e3) {
        version++
        bumped = Date.now()
      }
    } catch (e) {
      if (e.status !== 401) error = e.message || 'no response'
    }
  }
  async function rescan() {
    try { await send('/api/scan'); await refresh() } catch (e) { alert(e.message) }
  }
  const scan = $derived(summary?.scan)
  const startedBy = (b) => (!b ? '' : b === 'automatic' ? 'Started automatically' : b === 'command line' ? 'Started from the command line' : 'Started by ' + b)
  const walking = $derived(scan?.running && (scan.phase === 'folders' || (!scan.phase && !scan.total)))
  const eta = $derived.by(() => {
    if (!scan?.started || scan.done < 5 || !scan.total) return ''
    const left = ((Date.now() - scan.started) / scan.done) * (scan.total - scan.done)
    return left < 90e3 ? 'about a minute left' : left < 5400e3 ? `about ${Math.round(left / 60e3)} min left` : `about ${Math.round(left / 3600e3)} h left`
  })

  onMount(() => {
    get('/api/me').then((u) => ((me = u), refresh())).catch(() => (me = null))
    // ponytail: polling; cheap at one small JSON every few seconds. A slow server (busy disks) gets no second poll
    // until the last one answered, so requests don't pile up.
    let polling = false
    const poll = () => !polling && ((polling = true), refresh().finally(() => (polling = false)))
    const t = setInterval(poll, 4000)
    const onSystem = () => (theme = applyTheme()) // follows the system unless a theme was picked
    darkQuery.addEventListener('change', onSystem)
    return () => (clearInterval(t), darkQuery.removeEventListener('change', onSystem))
  })
  const onHash = () => ((route = parseRoute()), (model = null)) // leaving the page closes the 3D viewer
  const onKey = (e) => {
    if (e.key === '/' && !['INPUT', 'SELECT', 'TEXTAREA'].includes(document.activeElement.tagName)) {
      e.preventDefault()
      searchEl.focus()
    }
    // an open dialog (3D viewer, image lightbox) takes Escape for itself
    if (e.key === 'Escape' && selected && !model && !document.querySelector('dialog:modal')) select()
  }
</script>

<svelte:window onhashchange={onHash} onkeydown={onKey} />

{#if me === null}
  <Login onin={(u) => ((me = u), (lastKey = ''), refresh())} />
{:else if me}
<div class="app" class:has-ins={selected}>
  <nav class="rail" aria-label="Library" bind:this={railEl}>
    <div class="rail-head">
    <div class="brand"><Mark />Curator</div>
    <a class="nv" class:on={view === 'library' || view === 'c'} href="#/"><Icon name="library" />Library<span class="n">{summary?.counts.assets ?? ''}</span></a>
    <a class="nv" class:on={view === 'inbox'} href="#/inbox"><Icon name="inbox" />Inbox
      {#if summary?.counts.inbox}<span class="n hot">{summary.counts.inbox}</span>{/if}</a>
    <a class="nv" class:on={view === 'review'} href="#/review"><Icon name="alert" />Needs review
      {#if summary?.counts.review}<span class="n mag">{summary.counts.review}</span>{/if}</a>
    <a class="nv" class:on={view === 'updates'} href="#/updates"><Icon name="up" />Updates
      {#if summary?.counts.updates}<span class="n hot">{summary.counts.updates}</span>{/if}</a>
    <a class="nv" class:on={view === 'recent'} href="#/recent"><Icon name="clock" />Recently added<span class="n" title="Added in the last 7 days">{week || ''}</span></a>
    <a class="nv" class:on={view === 'models'} href="#/models"><Icon name="cube" />3D models<span class="n">{models || ''}</span></a>
    <a class="nv" class:on={view === 'duplicates'} href="#/duplicates"><Icon name="dupes" />Duplicates<span class="n">{summary?.counts.duplicates || ''}</span></a>
    <a class="nv" class:on={view === 'log'} href="#/log"><Icon name="log" />Move log</a>
    {#if can.admin && me.signin}<a class="nv" class:on={view === 'users'} href="#/users"><Icon name="users" />Users</a>{/if}
    {#if can.admin}<a class="nv" class:on={view === 'settings'} href="#/settings"><Icon name="settings" />Settings</a>{/if}
    </div>

    <div class="rail-cats">
      <div class="lbl">Categories</div>
      {#if !tops.length}<p class="lbl-note">{summary?.scan.running ? 'Appear as your library is read' : 'None yet'}</p>{/if}
      <ul class="tree">
        {#each tops as c (c.path)}
          {@const subs = subsOf(c.path)}
          <li>
            <div class="ct" class:on={route.path === '/c/' + c.path}>
              {#if subs.length}
                <button class="tw" aria-expanded={!!open[c.path]} aria-label="{open[c.path] ? 'Collapse' : 'Expand'} {c.path}"
                  onclick={() => (open[c.path] = !open[c.path])}><Icon name="chev" size={12} /></button>
              {:else}<span class="tw"></span>{/if}
              <a href={href('/c/' + c.path)}><span class="nm">{c.path}</span><span class="cnt">{c.count}</span></a>
            </div>
            {#if subs.length && open[c.path]}
              <ul class="subs" in:slide={{ duration: still.matches ? 0 : 180 }} out:slide={{ duration: still.matches ? 0 : 110 }}>
                {#each subs as s (s.path)}
                  <li><a class="ct sub" class:on={route.path === '/c/' + s.path} href={href('/c/' + s.path)}>
                    <span class="nm">{s.path.slice(c.path.length + 1)}</span><span class="cnt">{s.count}</span></a></li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    </div>

    <div class="status" aria-live="polite">
      {#if error}
        <span class="st-err">Not connected</span>
        <div class="bar off"></div>
        Retrying every few seconds
      {:else if summary?.job}
        <em>{summary.job}</em>
        <div class="bar run"></div>
        Moves are logged; undo from the Move log
      {:else if walking}
        <em>Reading folders</em>
        <div class="bar run"></div>
        {scan.started ? 'Started ' + ago(scan.started) : 'Usually a few minutes'}
        {#if scan.by}<span class="by">{startedBy(scan.by)}</span>{/if}
      {:else if scan?.running}
        {@const [label, unit] = { store: ['Checking Asset Store', ' products · versions, covers'], covers: ['Fetching store covers', ' covers'] }[scan.phase] ?? ['Reading packages', eta ? ' · ' + eta : '']}
        <em>{label}</em>
        <div class="bar"><b style="width:{scan.total ? (100 * scan.done) / scan.total : 0}%"></b></div>
        <span class="mono">{scan.done.toLocaleString()}</span> of {scan.total.toLocaleString()}{unit}
        {#if scan.by}<span class="by">{startedBy(scan.by)}</span>{/if}
      {:else if summary}
        <div class="st-row">
          <span class="st-idle"><em>{scan.last ? 'Library indexed' : 'Not indexed yet'}</em><span>{scan.last ? ago(scan.last) : 'Scan to build the catalog'}</span></span>
          {#if can.admin}<button class="ib" onclick={rescan} title="Scan the library now" aria-label="Scan the library now"><Icon name="refresh" /></button>{/if}
        </div>
      {/if}
    </div>
    <div class="who">
      {#if me.signin}
        <svelte:element this={me.env ? 'span' : 'button'} class="me" popovertarget={me.env ? null : 'pw'}
          title={me.env ? "Admin from the server's environment" : 'Change your password'}>
          <span class="av" aria-hidden="true">{me.display.slice(0, 1)}</span>
          <span class="id"><b>{me.display}</b><small>{me.role}</small></span>
        </svelte:element>
        {#if !me.env}<div id="pw" popover class="pw-pop"><Account /></div>{/if}
      {:else}
        <span class="me" title="Set CURATOR_ADMIN_PASSWORD to turn on sign-in">
          <span class="av local" aria-hidden="true"></span>
          <span class="id"><b>Local mode</b><small>No sign-in</small></span>
        </span>
      {/if}
      <button class="ib" onclick={swapTheme} title="Switch to {other} theme" aria-label="Switch to {other} theme">
        <Icon name={other === 'dark' ? 'moon' : 'sun'} /></button>
      {#if me.signin}<button class="ib" onclick={signOut} title="Sign out" aria-label="Sign out"><Icon name="logout" /></button>{/if}
    </div>
  </nav>

  <main>
    <div class="top">
      <label class="search">
        <Icon name="search" />
        <input bind:this={searchEl} value={q} oninput={(e) => setQuery(e.target.value)} aria-label="Search"
          placeholder={scope === 'files' ? 'Search files inside packages, e.g. explosion wav' : `Search ${summary?.counts.assets?.toLocaleString() ?? ''} assets, publishers, categories`} />
        <kbd>/</kbd>
      </label>
      <div class="seg" role="tablist">
        <button class:on={scope === 'assets'} role="tab" aria-selected={scope === 'assets'} onclick={() => nav('/', { q })}>Assets</button>
        <button class:on={scope === 'files'} role="tab" aria-selected={scope === 'files'} onclick={() => nav('/files', { q })}>Files inside</button>
      </div>
      {#if scope === 'assets'}
        {#if view !== 'recent'}<select class="sel" bind:value={sort} aria-label="Sort">
          <option value="new">Recently added</option><option value="name">Name</option><option value="size">Size</option>
        </select>{/if}
        <div class="seg cells" aria-label="Tile size">
          {#each ['S', 'M', 'L'] as s}<button class:on={tile === s} onclick={() => (tile = s)}>{s}</button>{/each}
        </div>
      {/if}
    </div>
    {#if error && summary}
      <div class="banner" role="alert">
        <i aria-hidden="true"></i>
        <span><b>Can't reach the Curator server.</b> Showing the last update ({ago(lastOk) || 'earlier'}); this page reconnects by itself.</span>
        <button class="btn" onclick={refresh}>Retry now</button>
      </div>
    {/if}
    <div class="scroll">
      {#if view === 'files'}
        <Files {q} kind={route.params.get('kind')} {selected} {select} {nav} view3d={(m) => (model = m)} />
      {:else if view === 'review'}
        <Review {summary} {version} {select} {refresh} {rescan} {can} />
      {:else if view === 'log'}
        <Log {version} {refresh} {can} />
      {:else if view === 'settings' && can.admin}
        <Settings {summary} {refresh} />
      {:else if view === 'users' && can.admin}
        <Users {me} />
      {:else if view === 'duplicates'}
        {#key version}
          {#await get('/api/duplicates') then list}
            <div class="intro"><div><h2>Duplicates</h2><p>Copies (same name and size) set aside while sorting. Delete duplicates removes the ones identical, byte for byte, to a file in the library; the rest stay.</p></div>
              {#if can.admin && list.length}<div class="act"><button class="btn" disabled={!!summary?.job} onclick={() => deleteDupes(list)}>Delete duplicates</button></div>{/if}</div>
            {#if list.length}
              <div class="box">{#each list as f}<div class="row1" style="padding:0 12px"><span>{f.path}</span><span class="r">{size(f.size)}</span></div>{/each}</div>
            {:else}<p class="empty">No duplicates.</p>{/if}
          {/await}
        {/key}
      {:else}
        <Library {assets} {summary} {route} {q} {sort} {selected} {select} {refresh} {version} {error} {walking} {rescan} {can}
          clearSearch={() => nav(route.path, {})} />
      {/if}
    </div>
  </main>

  {#if selected}
    <Inspector id={selected} {summary} {can} refresh={() => refresh(true)} close={() => select()} filter={scope === 'files' ? q : ''} view3d={(m) => (model = m)} />
  {/if}
</div>

{#if model}<ModelViewer {...model} onclose={() => (model = null)} />{/if}
{/if}
