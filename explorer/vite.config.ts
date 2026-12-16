import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import path from 'node:path'

export default defineConfig({
  base: process.env.BASE_PATH ?? './',
  plugins: [svelte()],
  optimizeDeps: {
    include: ['tweakpane', 'earcut', 'deepmerge'],
    exclude: ['matterviz', 'svelte-widgets', 'castep-outputs-wasm', '@spglib/moyo-wasm', 'h5wasm'],
  },
  worker: {
    format: 'es',
  },
  server: {
    fs: {
      allow: [path.resolve(__dirname, '..')],
    },
  },
  build: {
    target: 'esnext',
  },
})
