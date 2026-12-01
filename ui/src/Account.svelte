<script>
  import { send } from './lib.js'
  let old = $state('')
  let next = $state('')
  let again = $state('')
  let err = $state('')
  let ok = $state('')
  let busy = $state(false)

  async function save(e) {
    e.preventDefault()
    err = ok = ''
    if (next !== again) return (err = "The new passwords don't match. Type the same one twice.")
    busy = true
    try {
      await send('/api/me/password', { old, new: next })
      ;[ok, old, next, again] = ['Password changed. Use it next time you sign in.', '', '', '']
    } catch (x) {
      err = x.message
    } finally {
      busy = false
    }
  }
</script>

<form onsubmit={save}>
  <strong>Change password</strong>
  <label>Current password<input type="password" bind:value={old} autocomplete="current-password" required /></label>
  <label>New password<input type="password" bind:value={next} autocomplete="new-password" minlength="8" required /><span class="dim hint">At least 8 characters. You stay signed in here.</span></label>
  <label>New password again<input type="password" bind:value={again} autocomplete="new-password" minlength="8" required /></label>
  {#if err}<p class="err" role="alert">{err}</p>{/if}
  {#if ok}<p class="ok" role="status">{ok}</p>{/if}
  <button class="btn p" disabled={busy}>{busy ? 'Changing…' : 'Change password'}</button>
</form>

<style>
  form { display: grid; gap: 12px; }
  strong { font-weight: 600; font-size: 14px; }
  label { display: grid; gap: 5px; font-weight: 500; }
  input { height: 36px; }
  .ok { color: var(--vio-ink); font-weight: 500; }
  .btn { justify-self: start; height: 34px; }
</style>
