import { fileURLToPath, URL } from 'node:url'
import { defineConfig, loadEnv } from 'vite'
import type { BuildEnvironmentOptions, HtmlTagDescriptor, PluginOption, ServerOptions } from 'vite'
import vue from '@vitejs/plugin-vue'
import fs from 'node:fs'
import path from 'node:path'
import basicSsl from '@vitejs/plugin-basic-ssl'
import { VitePWA } from 'vite-plugin-pwa'
import { isAbsolutePath, isFullUrl, isRooted, joinPath, pathOnly } from '../src/config/paths'
import { getGitInfo } from './vite.gitinfo.execs'
import { getManifest } from './vite.pwa.manifest'
import { sharedIcons } from './vite.shared-icons'
import { resolveAppConfig } from '../src/config/env'

const __dirname = fileURLToPath(new URL('.', import.meta.url))
const rootDir = path.resolve(__dirname, '..')
const envDir = path.resolve(__dirname, 'env')
const outDir = path.resolve(rootDir, '../crates/server/site')

export default defineConfig(({ command, mode }) => {
  // ================== BASICS ==================
  const env = loadEnv(mode, envDir, '') // Mode environment variables
  const plugins: PluginOption[] = [ vue(), sharedIcons() ]    // Bundler plugins
  const config = resolveAppConfig(env)         // Unified app config
  const server: ServerOptions = {}             // DEV host options (development mode)
  const define: Record<string, unknown> = {}   // Injected constants

  // ================== BASE BUILD PATH ==================
  // Application base address: `https://host/wepics`, `/wepics`, `/`, `./`, `./wepics`
  const envBase = (env.VITE_BASE_URL || '').trim()
  const isRootedBase = isFullUrl(envBase) || isAbsolutePath(envBase)
  // Vite accepts an absolute path (`/wepics/`) or a relative one (`./`)
  const base = isRootedBase
    ? `${pathOnly(envBase).replace(/\/+$/, '')}/`
    : (envBase && envBase !== '.' ? `${envBase.replace(/\/+$/, '')}/` : './')

  // ================== SEO AND OG METADATA ==================

  const { meta } = config

  plugins.push({
    name: 'inject-site-meta',
    transformIndexHtml() {
      const tags: HtmlTagDescriptor[] = [
        { tag: 'title',                                    children: meta.title        , injectTo: 'head-prepend' },
        { tag: 'meta', attrs: { property: 'og:site_name'  , content: meta.name        }, injectTo: 'head' },
        { tag: 'meta', attrs: { property: 'og:title'      , content: meta.title       }, injectTo: 'head' },
        { tag: 'meta', attrs: { property: 'og:description', content: meta.description }, injectTo: 'head' },
        { tag: 'meta', attrs: { name    :    'description', content: meta.description }, injectTo: 'head' },
      ]
      if (meta.url) tags.push(
        { tag: 'meta', attrs: { property: 'og:url'        , content: meta.url + '/'   }, injectTo: 'head' },
      )
      return tags
    },
  })

  // ================== APP WORKER AND MANIFEST ==================
  /** Escapes special characters for a regular expression */
  const escapeRegex = (value: string): string => value.replace(/[-/\\^$*+?.()|[\]{}]/g, '\\$&')

  /** Absolute base (`'/'`, `'/wepics'`) or `''` for a relative build */
  const appBase = config.baseUrl

  /** Builds a pathname regex considering an absolute or relative base */
  const appPathPattern = (subPath: string, isDir = false): RegExp => {
    // joinPath('/', 'api') -> '/api'
    // joinPath('/wepics', 'api') -> '/wepics/api'
    // joinPath('', 'api') -> 'api'
    const full = joinPath(appBase, subPath)
    const suffix = isDir ? '(?:/|$)' : '$'

    return appBase
      ? new RegExp(`^${escapeRegex(full)}${suffix}`)
      : new RegExp(`(?:^|/)${escapeRegex(full)}${suffix}`)
  }

  /** Directories (API, media, static assets) that must not fall back to index.html */
  const serviceDirs = [
    config.apiPath,
    config.filePath,
    config.thumbPath,
    config.transcPath,
    'health',
    'assets',
  ].filter(path => path && path !== '/')

  /** Service files in the app root (cannot be album names) */
  const serviceFiles = [
    'sw.js',
    'registerSW.js',
    'manifest.webmanifest',
    'favicon.ico',
    'robots.txt',
  ]

  /** Workbox chunks (for example, workbox-abeb32eb.js) */
  const workboxChunkPattern = appBase
    ? new RegExp(`^${escapeRegex(joinPath(appBase, 'workbox-'))}[^/]+\\.js$`)
    : /(?:^|\/)workbox-[^/]+\.js$/

  /** Regex for `navigateFallbackDenylist` — Workbox tests it against the pathname.
    * With a relative base (hash routing) the app may live in any
    * folder, so the path is matched anywhere in the address. */
  const servicePattern = (dir: string): RegExp =>
    isRooted(dir)
      ? new RegExp(`^${escapeRegex(dir)}(?:/|$)`)
      : new RegExp(`(?:^|/)${escapeRegex(dir)}(?:/|$)`)

  plugins.push(VitePWA({
    registerType: 'autoUpdate',
    // Do not block HTML parsing with the separate worker registration script
    injectRegister: 'inline',
    devOptions: { enabled: true },
    manifest: getManifest(meta),
    includeManifestIcons: false,
    workbox: {
      globPatterns: command === 'build' ? ['**/*.{js,css,html,ico,svg,woff2}'] : [],
      // Do not serve index.html instead of API, files and previews on direct navigation
      navigateFallbackDenylist: [
        ...serviceDirs.map(servicePattern),
        ...serviceFiles.map(file => appPathPattern(file, false)),
        workboxChunkPattern,
      ],
      runtimeCaching: [
        {
          urlPattern: servicePattern('assets/icon'),
          handler: 'CacheFirst',
          options: {
            cacheName: 'app-icons-cache',
            expiration: { maxEntries: 30, maxAgeSeconds: 60 * 60 * 24 * 30 },
            cacheableResponse: { statuses: [0, 200] },
          },
        },
      ],
    },
  }))

  plugins.push({
    name: 'move-workbox-to-assets',
    apply: 'build',
    // enforce: 'post' ensures the hook runs after VitePWA
    enforce: 'post',
    closeBundle() {
      const distDir = outDir
      const swPath = path.join(distDir, 'sw.js')

      if (!fs.existsSync(swPath)) return

      const files = fs.readdirSync(distDir)
      const wbFile = files.find(f => /^workbox-[^/]+\.js$/.test(f))


      if (wbFile) {
        const assetsDir = path.join(distDir, 'assets')
        if (!fs.existsSync(assetsDir)) {
          fs.mkdirSync(assetsDir, { recursive: true })
        }

        // 1. Move workbox-*.js into dist/assets/
        fs.renameSync(
          path.join(distDir, wbFile),
          path.join(assetsDir, wbFile)
        )

        // 2. Update the path inside sw.js (accounting for a possible base)
        const wbBaseName = wbFile.replace(/\.js$/, '')

        let swContent = fs.readFileSync(swPath, 'utf-8')
        swContent = swContent.replaceAll(`./${wbBaseName}`, `./assets/${wbBaseName}`)
        fs.writeFileSync(swPath, swContent, 'utf-8')
      }
    },
  })

  // ================== DEV SERVER OPTIONS ==================

  server.host = true // Listen on the whole LAN
  server.port = 33673

  // ================== SSL CERTIFICATE ON DEV HOST ==================
  if (command === 'serve') {
    const keyPath  = path.resolve(rootDir, 'certkey.pem')
    const certPath = path.resolve(rootDir, 'cert.pem')
    const hasLocalCert = fs.existsSync(keyPath)
                      && fs.existsSync(certPath)

    if (!hasLocalCert)
      // If certificate files are missing, generate them
      plugins.push(basicSsl())

    else server.https = {
      // Otherwise use the provided files
      key:  fs.readFileSync(keyPath),
      cert: fs.readFileSync(certPath),
    }
  }

  // ================== BUILD INFO INJECTION ==================
  const gitInfo = getGitInfo()
  define['__COMMIT_HASH__'] = JSON.stringify(gitInfo.hash)
  define['__COMMIT_DATE__'] = JSON.stringify(gitInfo.date)
  define['__BUILD_TIME__' ] = JSON.stringify(new Date().toISOString())
  define['__BUILD_TYPE__' ] = JSON.stringify(command === 'serve' ? 'dev' : 'prod')

  // ================== BUILT FILE PATHS ==================
  const build: BuildEnvironmentOptions = {
    outDir,
    emptyOutDir: true,
    rollupOptions: {
      output: {
        assetFileNames: (assetInfo) => {
          const fileName = assetInfo.names?.[0] ?? ''

          // Place fonts in a separate folder
          if (/\.(woff2?|ttf|eot|otf)$/i.test(fileName))
            return 'assets/font/[name]-[hash][extname]'

          return 'assets/[name]-[hash][extname]'
        },
      },
    },
  }

  // ================== VITE CONFIG ==================
  return { root: rootDir, envDir, base, plugins, server, define, build,
    resolve: { alias: {
      '@': path.resolve(rootDir, 'src'),
    }},
  }
})
