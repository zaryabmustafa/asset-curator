<script>
  import Icon from './Icon.svelte'
  import { size } from './lib.js'
  let { asset, picked = false, dest = '', need = false, wait = false, when = '', onclick } = $props()
  const indexing = $derived(asset.packages.some((p) => !p.nfiles && !p.error && p.path.endsWith('.unitypackage')))
  const broken = $derived(asset.packages.some((p) => p.error))
  // a newer upload under the same version name: the publisher re-uploaded it
  const bare = (v) => String(v ?? '').trim().replace(/^v/i, '')
  const reupload = $derived(!!asset.latest?.newer && bare(asset.version) === bare(asset.latest.name))
  let failed = $state('') // a thumb that didn't load (replaced or deleted since the list loaded)
</script>

<button class="t" class:pick={picked} class:need class:idxing={indexing} class:err={broken} {onclick} title={asset.name}>
  {#if asset.thumb && !need && failed !== asset.thumb}
    <img class="img" src={asset.thumb} alt="" loading="lazy" decoding="async" onerror={() => (failed = asset.thumb)} />
  {:else}
    <div class="nop">{need ? '' : 'no preview'}</div>
  {/if}
  {#if dest}
    <span class="dest" class:wait>{dest}</span>
    {#if !wait}<span class="flag"><Icon name={need ? 'bang' : 'check'} size={13} /></span>{/if}
  {/if}
  <div class="cap">
    <b>{asset.name}</b>
    {#if asset.latest?.newer && !need}
      {#if reupload}
        <span class="upd" title="Version {asset.latest.name} was uploaded again to the Asset Store">{when && when + ' · '}v{asset.version} · re-uploaded</span>
      {:else}
        <span class="upd" title="Version {asset.latest.name} is on the Asset Store">{when && when + ' · '}v{asset.version} → {asset.latest.name}</span>
      {/if}
    {:else}
      <span>{broken ? "can't read package" : need ? 'pick a category' : [when, asset.models && '3D', asset.version && 'v' + asset.version, size(asset.size)].filter(Boolean).join(' · ')}</span>
    {/if}
  </div>
  {#if picked}
    <i class="hd" style="top:-4px;left:-4px"></i><i class="hd" style="top:-4px;right:-4px"></i>
    <i class="hd" style="bottom:-4px;left:-4px"></i><i class="hd" style="bottom:-4px;right:-4px"></i>
  {/if}
</button>
