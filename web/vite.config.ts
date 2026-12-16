import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// `pnpm dev` serves the page with hot reload and asks a `gaia serve`
// running on its default port for the data.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: { '/api': { target: 'http://127.0.0.1:7070', changeOrigin: true } },
  },
  build: { assetsInlineLimit: 0 },
})
