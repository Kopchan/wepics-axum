import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Plugin } from 'vite'

const colorIconsDir = path.resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../assets/icons/color',
)

const contentTypes: Record<string, string> = {
  '.ico': 'image/x-icon',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
}

function contentType(file: string): string {
  return contentTypes[path.extname(file).toLowerCase()] ?? 'application/octet-stream'
}

function resolveSharedFile(relative: string): string | null {
  if (!relative || relative.includes('\0')) return null
  const root = path.resolve(colorIconsDir)
  const target = path.resolve(root, relative)
  if (target !== root && !target.startsWith(root + path.sep)) return null
  return target
}

function requestFile(url: string): string | null {
  const pathname = decodeURIComponent((url.split('?')[0] ?? '').split('#')[0] ?? '')
  const iconMarker = '/assets/icon/'
  const iconIndex = pathname.indexOf(iconMarker)
  if (iconIndex !== -1) return pathname.slice(iconIndex + iconMarker.length)
  if (pathname === '/favicon.ico' || pathname.endsWith('/favicon.ico')) return 'favicon.ico'
  return null
}

/** Serves the color icon set under the historical /assets/icon URLs in dev and
 * copies it into the built site. Keeps `robots.txt` in Vite's normal publicDir. */
export function sharedIcons(): Plugin {
  let outDir = ''

  return {
    name: 'wepics-shared-icons',
    configResolved(config) {
      outDir = path.resolve(config.root, config.build.outDir)
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const relative = requestFile(req.url ?? '')
        if (!relative) return next()
        const file = resolveSharedFile(relative)
        if (!file || !fs.existsSync(file) || !fs.statSync(file).isFile()) return next()
        res.statusCode = 200
        res.setHeader('Content-Type', contentType(file))
        res.setHeader('Cache-Control', 'no-cache')
        res.end(fs.readFileSync(file))
      })
    },
    writeBundle() {
      const iconsOut = path.join(outDir, 'assets', 'icon')
      fs.mkdirSync(iconsOut, { recursive: true })
      for (const entry of fs.readdirSync(colorIconsDir, { withFileTypes: true })) {
        if (!entry.isFile() || entry.name === 'favicon.ico') continue
        fs.copyFileSync(path.join(colorIconsDir, entry.name), path.join(iconsOut, entry.name))
      }
      fs.copyFileSync(path.join(colorIconsDir, 'favicon.ico'), path.join(outDir, 'favicon.ico'))
    },
  }
}