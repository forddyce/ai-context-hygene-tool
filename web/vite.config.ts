import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// Dev mode: run `ctx-clean ui --port 7878 --no-open` and `npm run dev`, then open
// http://localhost:5173/api/session?t=<token from the terminal>.
const api = process.env.CTX_CLEAN_API ?? 'http://127.0.0.1:7878'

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
      // The server only accepts its own Host and Origin, so present the proxy as it.
      '/api': { target: api, changeOrigin: true, headers: { origin: api } },
    },
  },
})
