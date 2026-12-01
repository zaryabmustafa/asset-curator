<script>
  import { get, send, ago } from './lib.js'
  let { me } = $props()

  let users = $state(null)
  let err = $state('')
  let ok = $state(null) // {text}; a new object re-shows the same message
  let draft = $state({ name: '', password: '', role: 'viewer' })
  let resetFor = $state('')
  let resetPw = $state('')

  const load = () => get('/api/users').then((u) => (users = u)).catch((e) => (err = e.message))
  load()

  async function act(fn, done) {
    err = ''
    ok = null
    try {
      await fn()
      ok = { text: done }
      await load()
      return true
    } catch (e) {
      err = e.message
    }
  }
  const add = async (e) => {
    e.preventDefault()
    if (await act(() => send('/api/users', draft), `${draft.name} can now sign in.`)) draft = { name: '', password: '', role: 'viewer' }
  }
  const setRole = (u, role) => act(() => send('/api/users', { name: u.name, role }), `${u.name} is now ${role}.`)
  const reset = async (e, u) => {
    e.preventDefault()
    if (await act(() => send('/api/users', { name: u.name, role: u.role, password: resetPw }), `${u.name}'s password was reset and they were signed out.`)) resetFor = resetPw = ''
  }
  const remove = (u) => confirm(`Delete ${u.name}? They'll be signed out and can't sign in again.`) && act(() => send(`/api/users/${encodeURIComponent(u.name)}`, undefined, 'DELETE'), `${u.name} was deleted.`)
  const isMe = (u) => u.name.toLowerCase() === me.name.toLowerCase()
</script>

<div class="intro">
  <div><h2>Users</h2><p>Viewers browse and download. Editors also file the inbox and Needs review. Admins also re-sort, undo, rescan and manage users.</p></div>
</div>

<form class="add box" onsubmit={add}>
  <strong>Add someone</strong>
  <input bind:value={draft.name} placeholder="Name" aria-label="Name" required autocomplete="off" />
  <input bind:value={draft.password} type="password" placeholder="Password, 8+ characters" aria-label="Password" minlength="8" required autocomplete="new-password" />
  <select class="sel" bind:value={draft.role} aria-label="Role"><option value="viewer">Viewer</option><option value="editor">Editor</option><option value="admin">Admin</option></select>
  <button class="btn p">Add user</button>
</form>
{#if err}<p class="err" role="alert">{err}</p>{/if}

{#if users}
  <div class="box list">
    <div class="urow head" aria-hidden="true"><span>Name</span><span>Role</span><span class="added">Added</span><span></span></div>
    {#each users as u (u.name)}
      <div class="urow">
        <span class="uname"><b>{u.name}</b>{#if isMe(u)}<span class="chip">you</span>{/if}</span>
        {#if u.env}
          <span class="fixed" title="Set by CURATOR_ADMIN_USER on the server">Admin</span>
        {:else}
          <select class="sel small" value={u.role} onchange={(e) => setRole(u, e.target.value)} aria-label="Role for {u.name}">
            <option value="viewer">Viewer</option><option value="editor">Editor</option><option value="admin">Admin</option>
          </select>
        {/if}
        <span class="added dim">{ago(u.created)}</span>
        {#if u.env}
          <span class="acts-u dim">Managed in the server's environment</span>
        {:else if resetFor === u.name}
          <form class="acts-u" onsubmit={(e) => reset(e, u)}>
            <!-- svelte-ignore a11y_autofocus -->
            <input class="small" type="password" bind:value={resetPw} placeholder="New password" aria-label="New password for {u.name}" minlength="8" required autocomplete="new-password" autofocus />
            <button class="btn small p" disabled={resetPw.length < 8}>Save</button>
            <button type="button" class="btn small" onclick={() => (resetFor = '')}>Cancel</button>
          </form>
        {:else}
          <span class="acts-u">
            <button class="btn small" onclick={() => ((resetFor = u.name), (resetPw = ''))}>Reset password</button>
            {#if !isMe(u)}<button class="btn small danger" onclick={() => remove(u)}>Delete</button>{/if}
          </span>
        {/if}
      </div>
    {/each}
  </div>
{/if}
{#key ok}{#if ok}<p class="toast" role="status">{ok.text}</p>{/if}{/key}

<style>
  .add { display: flex; gap: 8px; align-items: center; padding: 12px 14px; flex-wrap: wrap; }
  .add strong { margin-right: 6px; font-weight: 600; }
  .add input { min-width: 180px; flex: 1 1 180px; }
  .add .sel, .add .btn { height: 34px; }
  .err { margin-top: 10px; }
  .list { margin-top: 20px; }
  .urow { display: grid; grid-template-columns: minmax(0, 1fr) 120px 110px 300px; align-items: center; gap: 14px; min-height: 46px; padding: 6px 14px; border-top: 1px solid var(--rule); }
  .urow:first-child { border-top: 0; }
  .urow.head { min-height: 32px; font-size: 11.5px; font-weight: 600; color: var(--dim); }
  .uname { display: flex; gap: 8px; align-items: center; min-width: 0; }
  .uname b { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fixed { font-weight: 500; padding-left: 11px; }
  .added { font-size: 12px; }
  .acts-u { display: flex; gap: 6px; justify-content: flex-end; align-items: center; font-size: 12px; text-align: right; }
  .small { height: 30px; }
  select.small { width: 100%; }
  input.small { flex: 1; min-width: 0; padding: 0 8px; }
  .danger { color: var(--mag-ink); }
  .danger:hover { border-color: var(--mag-ink); }
  @media (max-width: 900px) {
    .urow { grid-template-columns: minmax(0, 1fr) 110px; row-gap: 6px; padding: 10px 14px; }
    .urow .added, .urow.head { display: none; }
    .acts-u { grid-column: 1 / -1; justify-content: flex-start; text-align: left; }
  }
</style>
