import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// dev: the Rust server serves the API and library files
const api = 'http://127.0.0.1:8777'
export default defineConfig({
  plugins: [svelte()],
  build: { chunkSizeWarningLimit: 800 }, // three.js is its own lazy chunk, loaded only by the 3D viewer
  server: { proxy: { '/api': api, '/lib': api, '/prev': api } },
})
