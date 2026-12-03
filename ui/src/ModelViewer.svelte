<script>
  import { onMount } from 'svelte'
  import Icon from './Icon.svelte'

  /** src: URL of the model; pkg: the package it came from (textures are looked up there by file name).
   *  textures: for a loose model, its asset's files by lowercase name -> URL. inline: drawn in the page, not a dialog;
   *  onexpand opens the full-screen one. onshot: called once with a JPEG of the opening view when the model and
   *  its textures are in (null if it can't be shown), for a card image. */
  let { src, name, pkg = null, path = '', textures = null, inline = false, onclose, onexpand, onshot } = $props()

  let dialog, canvas, wrap
  let status = $state('loading') // loading | ready | error
  let err = $state('')
  let stats = $state('')
  let wire = $state(false)
  let spin = $state(!matchMedia('(prefers-reduced-motion: reduce)').matches)
  let root = null // loaded model
  let controls = null

  $effect(() => {
    wire
    root?.traverse((o) => o.isMesh && [o.material].flat().forEach((m) => (m.wireframe = wire)))
  })
  $effect(() => {
    if (controls) controls.autoRotate = spin
  })

  onMount(() => {
    if (!inline) dialog.showModal()
    let frame, renderer, observer, closed = false
    ;(async () => {
      try {
        const THREE = await import('three')
        const { OrbitControls } = await import('three/examples/jsm/controls/OrbitControls.js')
        const ext = name.split('.').pop().toLowerCase()

        const manager = new THREE.LoadingManager()
        const settled = new Promise((res) => {
          manager.onLoad = res // the model and every texture it asked for are done
          manager.onError = () => {}
        })
        if (pkg) {
          // a model refers to its textures by name (often an absolute path on the author's machine): fetch them
          // from the same package by file name instead
          manager.setURLModifier((u) =>
            u === src || u.startsWith('blob:') || u.startsWith('data:')
              ? u
              : `/api/extract?pkg=${encodeURIComponent(pkg)}&name=${encodeURIComponent(decodeURIComponent(u).split(/[\\/]/).pop())}` +
                (/\.tga$/i.test(u) ? '' : '&as=image'), // tif/psd/bmp arrive as PNG; TGALoader reads .tga itself
          )
        } else if (textures) {
          // a loose model names its textures by the path on the author's machine: find them among its files by name
          manager.setURLModifier((u) =>
            u === src || u.startsWith('blob:') || u.startsWith('data:')
              ? u
              : textures.get(decodeURIComponent(u).split(/[\\/]/).pop().toLowerCase()) || u,
          )
        }
        const { TGALoader } = await import('three/examples/jsm/loaders/TGALoader.js')
        manager.addHandler(/\.tga$/i, new TGALoader(manager))

        const load = {
          fbx: async () => new (await import('three/examples/jsm/loaders/FBXLoader.js')).FBXLoader(manager).loadAsync(src),
          obj: async () => new (await import('three/examples/jsm/loaders/OBJLoader.js')).OBJLoader(manager).loadAsync(src),
          gltf: async () => (await new (await import('three/examples/jsm/loaders/GLTFLoader.js')).GLTFLoader(manager).loadAsync(src)).scene,
          dae: async () => (await new (await import('three/examples/jsm/loaders/ColladaLoader.js')).ColladaLoader(manager).loadAsync(src)).scene,
        }
        load.glb = load.gltf
        // STL and PLY are bare meshes: give them a plain material (PLY may carry vertex colours)
        const mesh = (g) => {
          g.computeVertexNormals() // scanners often save none, some STL exporters save zeros
          return new THREE.Mesh(g, new THREE.MeshStandardMaterial({ vertexColors: !!g.attributes.color }))
        }
        load.stl = async () => mesh(await new (await import('three/examples/jsm/loaders/STLLoader.js')).STLLoader(manager).loadAsync(src))
        load.ply = async () => mesh(await new (await import('three/examples/jsm/loaders/PLYLoader.js')).PLYLoader(manager).loadAsync(src))
        load.usdz = async () => new (await import('three/examples/jsm/loaders/USDZLoader.js')).USDZLoader(manager).loadAsync(src)
        const obj = await load[ext]()
        root = obj

        // dress it the way Unity would: the model's import settings -> its Unity materials -> their textures
        let textured = 0
        if (pkg && path) {
          await Promise.race([settled, new Promise((r) => setTimeout(r, 4000))])
          const mats = await fetch(`/api/materials?pkg=${encodeURIComponent(pkg)}&path=${encodeURIComponent(path)}`).then((r) => (r.ok ? r.json() : null)).catch(() => null)
          if (mats) {
            const loader = new THREE.TextureLoader()
            const cache = {}
            const tex = (p, srgb) => {
              if (!cache[p]) {
                cache[p] = loader.load(`/api/extract?pkg=${encodeURIComponent(pkg)}&path=${encodeURIComponent(p)}&as=image`)
                if (srgb) cache[p].colorSpace = THREE.SRGBColorSpace
              }
              return cache[p]
            }
            obj.traverse((o) => {
              if (!o.isMesh) return
              for (const m of [o.material].flat()) {
                if (m.map && !m.map.image) m.map = null // the FBX loader's placeholder for textures it can't read (PSD)
                const d = mats.materials[(m.name || '').toLowerCase()] || (!m.map && mats.fallback)
                if (!d) continue
                if (d.color) m.color?.setRGB(d.color[0], d.color[1], d.color[2], THREE.SRGBColorSpace)
                if (d.map) {
                  m.map = tex(d.map, true)
                  if (!d.color) m.color?.set(0xffffff)
                  textured++
                }
                if (d.normal && 'normalMap' in m) m.normalMap = tex(d.normal, false)
                m.needsUpdate = true
              }
            })
          }
        }

        if (closed) return // closed while loading: don't start a renderer nothing will dispose
        renderer = new THREE.WebGLRenderer({ canvas, antialias: true })
        renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
        renderer.outputColorSpace = THREE.SRGBColorSpace
        const scene = new THREE.Scene()
        const css = (v) => getComputedStyle(document.documentElement).getPropertyValue(v).trim()
        scene.background = new THREE.Color(css('--stage'))
        scene.add(new THREE.HemisphereLight(0xffffff, 0x8d8b85, 2.4))
        const sun = new THREE.DirectionalLight(0xffffff, 2)
        sun.position.set(3, 5, 4)
        scene.add(sun)

        // center the model and frame it, whatever units the author used
        const box = new THREE.Box3().setFromObject(obj)
        const size = box.getSize(new THREE.Vector3()).length() || 1
        const center = box.getCenter(new THREE.Vector3())
        obj.position.sub(center)
        scene.add(obj)
        const grid = new THREE.GridHelper(size * 2, 20, css('--slice-strong'), css('--slice'))
        grid.position.y = box.min.y - center.y
        scene.add(grid)

        const camera = new THREE.PerspectiveCamera(40, 1, size / 200, size * 200)
        camera.position.set(size * 0.7, size * 0.45, size * 0.9)
        controls = new OrbitControls(camera, canvas)
        controls.enableDamping = true
        controls.autoRotate = spin
        controls.autoRotateSpeed = 1.2

        let meshes = 0, tris = 0
        obj.traverse((o) => {
          if (!o.isMesh) return
          meshes++
          const g = o.geometry
          tris += (g.index ? g.index.count : g.attributes.position.count) / 3
        })
        const clips = obj.animations || []
        const mixer = clips.length ? new THREE.AnimationMixer(obj) : null
        mixer?.clipAction(clips[0]).play()
        stats = [
          `${meshes} mesh${meshes === 1 ? '' : 'es'}`,
          `${Math.round(tris).toLocaleString()} triangles`,
          clips.length && `${clips.length} animation${clips.length === 1 ? '' : 's'}`,
          textured && `${textured} textured material${textured === 1 ? '' : 's'}`,
        ].filter(Boolean).join(' · ')

        const resize = () => {
          const { clientWidth: w, clientHeight: h } = wrap
          renderer.setSize(w, h, false)
          camera.aspect = w / h
          camera.updateProjectionMatrix()
        }
        observer = new ResizeObserver(resize)
        observer.observe(wrap)
        resize()
        const clock = new THREE.Clock()
        const tick = () => {
          mixer?.update(clock.getDelta())
          controls.update()
          renderer.render(scene, camera)
          frame = requestAnimationFrame(tick)
        }
        tick()
        status = 'ready'
        if (onshot) {
          const home = camera.clone() // the opening view: the turntable moves the camera meanwhile
          await Promise.race([settled, new Promise((r) => setTimeout(r, 4000))])
          if (closed) return
          renderer.render(scene, home)
          canvas.toBlob((b) => onshot(b), 'image/jpeg', 0.85) // copies the frame just drawn
        }
      } catch (e) {
        const v = /FileVersion: (\d+)/.exec(e?.message || '')
        err = v ? `It's an FBX ${v[1] / 1000} file; the viewer reads FBX 7 (2011) and newer. Unity still opens it.` : e?.message || String(e)
        status = 'error'
        onshot?.(null)
      }
    })()
    return () => {
      closed = true
      cancelAnimationFrame(frame)
      observer?.disconnect()
      controls?.dispose()
      renderer?.dispose()
      renderer?.forceContextLoss() // browsers keep only a few WebGL contexts: give this one back now
    }
  })
</script>

<svelte:element this={inline ? 'section' : 'dialog'} bind:this={dialog} class="mv" class:inline onclose={onclose} aria-label="3D preview of {name}">
  <header>
    <div class="ttl"><b>{name}</b><span class="mono dim">{status === 'ready' ? stats : status === 'loading' ? 'Loading…' : ''}</span></div>
    {#if status === 'ready'}
      <button class="btn" class:on={wire} aria-pressed={wire} onclick={() => (wire = !wire)}>Wireframe</button>
      <button class="btn" class:on={spin} aria-pressed={spin} onclick={() => (spin = !spin)}>Turntable</button>
    {/if}
    {#if inline}
      {#if onexpand}<button class="btn" onclick={onexpand} aria-label="Open {name} full screen" title="Full screen"><Icon name="ext" /></button>{/if}
    {:else}<button class="btn" onclick={() => dialog.close()} aria-label="Close preview"><Icon name="close" /></button>{/if}
  </header>
  <div class="stage" bind:this={wrap}>
    <canvas bind:this={canvas}></canvas>
    {#if status === 'loading'}
      <div class="over">
        <p>{pkg ? 'Pulling the model out of its package…' : 'Loading the model…'}</p>
        <div class="bar run"></div>
      </div>
    {:else if status === 'error'}
      <div class="over">
        <p><b>This model can't be shown here.</b></p>
        <p class="dim">{err}</p>
      </div>
    {/if}
  </div>
  {#if !inline}<footer class="dim">Drag to orbit · scroll to zoom · right-drag to pan · materials are approximate (Unity shaders aren't available outside Unity)</footer>{/if}
</svelte:element>

<style>
  .mv { position: fixed; inset: 28px; width: auto; height: auto; max-width: none; max-height: none; margin: 0; padding: 0;
    border: 1px solid var(--slice-strong); background: var(--paper); display: flex; flex-direction: column; color: var(--txt); }
  .mv:not([open], .inline) { display: none; }
  .mv::backdrop { background: #14151899; }
  /* arrives over a dimming page (clientWidth, which sizes the canvas, ignores the scale) */
  .mv[open], .mv[open]::backdrop { animation: fade .18s ease-out; }
  @media (prefers-reduced-motion: no-preference) { .mv[open] { animation: mv-in .28s var(--out); } }
  @keyframes mv-in { from { opacity: 0; scale: .98; } }
  /* in the inspector, in place of the cover */
  .mv.inline { position: relative; inset: auto; height: 300px; flex: none; border: 0; border-bottom: 1px solid var(--slice); }
  .inline header { padding: 6px 8px 6px 12px; }
  .inline .ttl { flex-direction: column; gap: 0; }
  .inline .btn { height: 28px; padding: 0 8px; font-size: 12px; }
  header { display: flex; align-items: center; gap: 8px; padding: 10px 12px 10px 16px; border-bottom: 1px solid var(--slice); }
  .ttl { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: 12px; }
  .ttl b { font-weight: 600; font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ttl span { font-size: 12px; white-space: nowrap; }
  .btn.on { background: var(--sel-bg); border-color: var(--sel-bg); color: var(--sel-fg); }
  .stage { position: relative; flex: 1; min-height: 0; }
  canvas { display: block; width: 100%; height: 100%; touch-action: none; }
  .over { position: absolute; inset: 0; display: grid; place-content: center; gap: 10px; text-align: center; background: var(--stage); padding: 24px; }
  .over p { max-width: 56ch; }
  .bar { height: 2px; width: 180px; justify-self: center; }
  footer { padding: 8px 16px; border-top: 1px solid var(--slice); font-size: 12px; }
</style>
