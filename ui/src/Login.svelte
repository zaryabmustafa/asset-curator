<script>
  import Mark from './Mark.svelte'
  import { send } from './lib.js'
  let { onin } = $props()
  let name = $state('')
  let password = $state('')
  let err = $state('')
  let busy = $state(false)

  async function submit(e) {
    e.preventDefault()
    busy = true
    err = ''
    try {
      onin(await send('/api/login', { name, password }))
    } catch (x) {
      err = x.status === 401 ? 'Wrong name or password.' : x.message
      password = ''
    } finally {
      busy = false
    }
  }
</script>

<main class="login">
  <form onsubmit={submit} aria-labelledby="login-title">
    <div class="brand"><Mark />Curator</div>
    <h1 id="login-title">Sign in to your asset library</h1>
    <!-- svelte-ignore a11y_autofocus -->
    <label>Name<input bind:value={name} autocomplete="username" required autofocus /></label>
    <label>Password<input type="password" bind:value={password} autocomplete="current-password" required /></label>
    {#if err}<p class="err" role="alert">{err}</p>{/if}
    <button class="btn p" disabled={busy}>{busy ? 'Signing in…' : 'Sign in'}</button>
    <p class="dim hint">No account? Ask whoever runs Curator for your studio.</p>
  </form>
</main>

<style>
  .login { min-height: 100vh; display: grid; place-items: center; padding: 24px;
    background: repeating-conic-gradient(var(--chk) 0 25%, var(--sheet) 0 50%) 0 0 / 16px 16px; }
  form { width: min(360px, 100%); background: var(--paper); border: 1px solid var(--slice-strong); padding: 28px; display: grid; gap: 14px; }
  .brand { padding: 0; color: var(--txt); --mark-mid: var(--slice-strong); }
  h1 { font-size: 18px; font-weight: 600; letter-spacing: -.015em; margin-bottom: 4px; }
  label { display: grid; gap: 5px; font-weight: 500; }
  input, .btn { height: 38px; }
</style>
