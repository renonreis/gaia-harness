import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// `pnpm dev` serves the page with hot reload and asks a `gaia serve` for the
// data: the one on its default port, or the one in GAIA_SERVE.
const SERVE = process.env.GAIA_SERVE ?? 'http://127.0.0.1:7070'

// gaia serve hands its write token only to the page it serves. In
// development the page comes from Vite, so Vite takes the token from that
// page, on this machine, and puts it in its own.
function token(): Plugin {
  return {
    name: 'gaia-token',
    apply: 'serve',
    async transformIndexHtml() {
      try {
        const page = await (await fetch(`${SERVE}/`)).text()
        const meta = page.match(/<meta name="gaia-token" content="[0-9a-f]+">/)
        return meta ? [{ tag: 'meta', attrs: { name: 'gaia-token', content: meta[0].split('"')[3] } }] : []
      } catch {
        return []
      }
    },
  }
}

export default defineConfig({
  plugins: [react(), tailwindcss(), token()],
  server: {
    proxy: {
      '/api': {
        target: SERVE,
        changeOrigin: true,
        // A write from this page must reach gaia serve as its own page's.
        configure: (proxy) => {
          proxy.on('proxyReq', (request) => {
            if (request.getHeader('origin')) request.setHeader('origin', SERVE)
          })
        },
      },
    },
  },
  build: { assetsInlineLimit: 0 },
})
