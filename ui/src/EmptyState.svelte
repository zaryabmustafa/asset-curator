<script>
  /** One empty/error/first-run state in the atlas look: a tiny packed sheet, a title, a line or two, actions. */
  let { title, tone = 'plain', children, actions } = $props()
</script>

<div class="es" class:err={tone === 'error'} class:busy={tone === 'busy'} role={tone === 'error' ? 'alert' : undefined}>
  <div class="sheet" aria-hidden="true"><i></i><i></i><i class="w"></i><i></i><i class="sel"></i><i></i></div>
  <h2>{title}</h2>
  {#if children}<div class="body">{@render children()}</div>{/if}
  {#if actions}<div class="acts2">{@render actions()}</div>{/if}
</div>

<style>
  .es { max-width: 560px; padding: 56px 0 40px; }
  .sheet { display: grid; grid-template-columns: repeat(4, 22px); grid-auto-rows: 16px; gap: 3px; margin-bottom: 20px; }
  .sheet i { background: var(--nop) 0 0 / 8px 8px; border: 1px solid var(--slice); }
  .sheet .w { grid-column: span 2; }
  .sheet .sel { border-color: var(--vio); outline: 1px solid var(--vio); }
  .err .sheet i { background: var(--mag-chk) 0 0 / 8px 8px; border-color: var(--mag); }
  .err .sheet .sel { outline-color: var(--mag); }
  .busy .sheet .sel { animation: hop 2.4s steps(1) infinite; }
  @keyframes hop { 33% { grid-column: 1; grid-row: 1; } 66% { grid-column: 4; grid-row: 1; } }
  h2 { font-size: 18px; font-weight: 600; letter-spacing: -.015em; }
  .body { margin-top: 6px; color: var(--dim); font-size: 13.5px; line-height: 1.55; max-width: 62ch; display: grid; gap: 8px; }
  .body :global(b) { color: var(--txt); font-weight: 500; }
  .acts2 { display: flex; gap: 8px; margin-top: 18px; flex-wrap: wrap; }
  @media (prefers-reduced-motion: reduce) { .busy .sheet .sel { animation: none; } }
</style>
