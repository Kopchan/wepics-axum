import { createRouter, createWebHashHistory, createWebHistory, type LocationQuery, type LocationQueryRaw, type RouteRecordRaw } from 'vue-router'
import HomeView from '@/views/HomeView.vue'
import { BASE_URL } from '@/config'
import PageNotExist from '@/views/PageNotExist.vue'

/** Keep `+` and `:` readable instead of percent-encoding them in the address bar. */
const encodeQueryPart = (value: string) =>
  encodeURIComponent(value)
    .replace(/%2C/gi, ',')
    .replace(/%2F/gi, '/')
    .replace(/%3A/gi, ':')
    .replace(/%2B/gi, '+')

/** Query parser counterpart: unlike form-urlencoded, `+` stays a literal plus. */
const parseQuery = (search: string): LocationQuery => {
  const query: LocationQuery = {}
  const source = search.startsWith('?') ? search.slice(1) : search
  if (!source) return query

  for (const part of source.split('&')) {
    if (!part) continue
    const separator = part.indexOf('=')
    const rawKey = separator < 0 ? part : part.slice(0, separator)
    const rawValue = separator < 0 ? null : part.slice(separator + 1)
    const key = decodeURIComponent(rawKey)
    const value = rawValue === null ? null : decodeURIComponent(rawValue)
    const current = query[key]

    if (current === undefined) query[key] = value
    else if (Array.isArray(current)) current.push(value)
    else query[key] = [current, value]
  }

  return query
}

const stringifyQuery = (query: LocationQueryRaw | undefined): string => {
  if (!query) return ''

  const parts: string[] = []
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined) continue
    const encodedKey = encodeQueryPart(key)

    if (Array.isArray(value)) {
      for (const item of value) {
        if (item === undefined) continue
        parts.push(item === null ? encodedKey : `${encodedKey}=${encodeQueryPart(String(item))}`)
      }
    }
    else if (value === null) parts.push(encodedKey)
    else parts.push(`${encodedKey}=${encodeQueryPart(String(value))}`)
  }

  return parts.join('&')
}

const routes: RouteRecordRaw[] = [
  { // Common albums group
    component: HomeView,       path: '/',      name: 'home',      children: [{
      component: HomeView,     path: ':album', name: 'openAlbum', children: [
        { component: HomeView, path: ':type(v|i|a|e)/:media',            name: 'openAlbumMedia' },
        { component: HomeView, path: ':trueAlbum/:type(v|i|a|e)/:media', name: 'openAlbumNestedMedia' },
      ],
    }],
  },  
  { // User group
    component: HomeView,       path: '/@:user',name: 'userRoot',  children: [{
      component: HomeView,     path: ':album', name: 'userAlbum', children: [
        { component: HomeView, path: ':type(v|i|a|e)/:media',            name: 'userAlbumMedia' },
        { component: HomeView, path: ':trueAlbum/:type(v|i|a|e)/:media', name: 'userAlbumNestedMedia' },
      ],
    }],
  },

  // Redirects
  {
    path: '/album/:albumHash?',
    name: 'albumLegacy',
    redirect: to => ({ name: 'openAlbum', params: { album: to.params.albumHash }, query: to.query }),
  }, {
    path: '/root',
    name: 'toHome',
    redirect: to => ({ name: 'home', query: to.query }),
  },

  // 404 Page
  { path: '/:catchAll(.*)', name: 'notFound', component: PageNotExist },
]

export const router = createRouter({
  // BASE_URL is empty when VITE_BASE_URL is relative: then hash routing is used,
  // and the page address is taken from index.html rather than the domain root.
  history: BASE_URL
    ? createWebHistory(BASE_URL)
    : createWebHashHistory(),
  parseQuery,
  stringifyQuery,
  routes,
})

export default router
