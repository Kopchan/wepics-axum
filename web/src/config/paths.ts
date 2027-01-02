/**
 * Parsing addresses from `.env`.
 *
 * A variable value can be:
 *   a full address            (`https://host/wepics`)
 *   an absolute path          (`/`, `/wepics`)
 *   a relative path           (`./`, `../api`, `api`) — relative to index.html
 *
 * The module does not depend on Vite or `import.meta.env`, so it is used by both
 * the runtime (`@/config`) and `vite.config.ts`.
 */

/** Full address: with a scheme (`https://host`) or protocol-relative (`//host`) */
const FULL_URL = /^(?:[a-z][a-z\d+.-]*:|\/\/)/i

/** Full address — does not depend on the current domain and folder */
export const isFullUrl = (value: string): boolean => FULL_URL.test(value)

/** Absolute path from the domain root (`/`, `/wepics`) */
export const isAbsolutePath = (value: string): boolean => value.startsWith('/')

/** Full address or absolute path: the value does not depend on the index.html address */
export const isRooted = (value: string): boolean => isFullUrl(value) || isAbsolutePath(value)

/** Strips trailing slashes; `./` and an empty value become `''` */
export const cleanPath = (value?: string): string => {
  const raw = (value ?? '').trim()
  if (!raw || raw === '.' || raw === './') return ''
  const trimmed = raw.replace(/\/+$/, '')
  if (!trimmed) return '/'
  return trimmed === '.' ? '' : trimmed
}

/** Path without domain and scheme: `https://host/wepics/` → `/wepics` */
export const pathOnly = (value: string): string => {
  if (!isFullUrl(value)) return cleanPath(value)
  return cleanPath(new URL(value, 'http://localhost').pathname) || '/'
}

/** Joins the base with the relative part, preserving the root and `..` */
export const joinPath = (base: string, ...parts: string[]): string => {
  const tail = parts
    .map(part => cleanPath(part).replace(/^\.\//, ''))
    .filter(Boolean)
    .join('/')
  const root = cleanPath(base)
  if (!root) return tail
  // `../api` goes outside the base — keep it relative to index.html
  if (/^\.\.(?:\/|$)/.test(tail)) return tail
  if (root === '/') return `/${tail}`
  return tail ? `${root}/${tail}` : root
}

/**
 * Address variable value:
 *   a full or absolute address is taken as is;
 *   a relative one is joined with the base if the base is absolute;
 *   otherwise it stays relative to index.html.
 */
export const resolvePath = (value: string | undefined, base: string, fallback: string): string => {
  const raw = cleanPath(value)
  if (!raw) return joinPath(base, fallback)
  if (isRooted(raw)) return raw === '/' ? '' : raw
  return isRooted(base) ? joinPath(base, raw) : raw
}