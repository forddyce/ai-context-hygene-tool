import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte()],
  build: {
    // Output lives inside the binary crate so `cargo package` can ship the
    // prebuilt UI (crates can only include files under their own directory).
    outDir: '../crates/ctx-clean/web-dist',
    emptyOutDir: true,
  },
  server: {
    proxy: {
      '/api': process.env.CTX_CLEAN_API ?? 'http://127.0.0.1:7878',
    },
  },
})
