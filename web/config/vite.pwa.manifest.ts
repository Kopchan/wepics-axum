import { ManifestOptions } from 'vite-plugin-pwa'
import { SiteMeta } from '../src/config/env'

export const getManifest = (meta: SiteMeta): Partial<ManifestOptions> => ({
  name:        meta.name,
  short_name:  meta.name,
  description: meta.description,
  start_url: '.',
  lang: 'en',
  theme_color:      '#000000',
  background_color: '#000000',
  display: 'standalone',
  display_override: ['window-controls-overlay', 'standalone'],
  icons: [
    { src: './assets/icon/circle16.png',    sizes:   '16x16', type: 'image/png' },
    { src: './assets/icon/app24.png',       sizes:   '24x24', type: 'image/png' },
    { src: './assets/icon/app32.png',       sizes:   '32x32', type: 'image/png' },
    { src: './assets/icon/app48.png',       sizes:   '48x48', type: 'image/png' },
    { src: './assets/icon/app64.png',       sizes:   '64x64', type: 'image/png' },
    { src: './assets/icon/app96.png',       sizes:   '96x96', type: 'image/png' },
    { src: './assets/icon/app128.png',      sizes: '128x128', type: 'image/png' },
    { src: './assets/icon/app180.png',      sizes: '180x180', type: 'image/png' },
    { src: './assets/icon/app192.png',      sizes: '192x192', type: 'image/png' },
    { src: './assets/icon/app256.png',      sizes: '256x256', type: 'image/png' },
    { src: './assets/icon/app512.png',      sizes: '512x512', type: 'image/png' },
    { src: './assets/icon/maskable24.png',  sizes:   '24x24', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable32.png',  sizes:   '32x32', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable48.png',  sizes:   '48x48', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable64.png',  sizes:   '64x64', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable96.png',  sizes:   '96x96', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable128.png', sizes: '128x128', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable180.png', sizes: '180x180', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable192.png', sizes: '192x192', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable256.png', sizes: '256x256', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
    { src: './assets/icon/maskable.svg',    sizes: 'any', type: 'image/svg+xml', purpose: 'maskable' },
  ],
})

export default getManifest
