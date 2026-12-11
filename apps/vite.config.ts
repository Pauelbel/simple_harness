import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { contextDevTransport } from '../scripts/context-dev.mjs'
import { modelsDevTransport } from '../plugins/models/dev-transport.mjs'

import { pluginPackagesDevTransport } from '../plugins/models/dev-package-transport.mjs'

export default defineConfig(({ command }) => ({
  define: { __MSA_MODELS_CANDIDATE__: JSON.stringify(command === 'build' && process.env.VITE_MSA_MODELS_HOST === 'candidate') },
  plugins: [svelte(), modelsDevTransport(), pluginPackagesDevTransport(), contextDevTransport()],
  resolve: { dedupe: ['svelte', '@tauri-apps/api', 'remark-gfm', 'remark-parse', 'unified'] },
  optimizeDeps: { include: ['remark-gfm', 'remark-parse', 'unified'] },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1421,
    strictPort: true,
    fs: { allow: ['.', '../plugins'] },
    watch: { ignored: ['**/src-tauri/target/**'] },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
}))
