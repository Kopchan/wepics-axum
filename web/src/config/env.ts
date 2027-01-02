import { cleanPath, isAbsolutePath, isFullUrl, pathOnly, resolvePath } from './paths'

export interface SiteMeta {
  projectName: string
  name: string
  title: string
  description: string
  url?: string
}

export interface AppConfig {
  baseUrl: string
  backendPath: string
  apiPath: string
  filePath: string
  thumbPath: string
  transcPath: string
  storagePrefix: string
  meta: SiteMeta
}

const DEFAULTS = {
  projectName: 'Wepics',
  suffix: 'Media gallery',
  description: 'Media board with easily view, navigate and share through a collection of images, GIFs and videos',
}

export const resolveSiteMeta = (env: Record<string, string | undefined>): SiteMeta => {
  const projectName = env.VITE_PROJECT_NAME    ?.trim() || DEFAULTS.projectName
  const name        = env.VITE_SITE_NAME       ?.trim() || projectName
  const suffix      = env.VITE_SITE_SUFFIX     ?.trim() ?? DEFAULTS.suffix
  const title       = env.VITE_SITE_TITLE      ?.trim() || (suffix ? `${name} — ${suffix}` : name)
  const description = env.VITE_SITE_DESCRIPTION?.trim() || DEFAULTS.description
  const url         = env.VITE_SITE_URL        ?.trim().replace(/\/+$/, '') || cleanPath(env.VITE_BASE_URL) || undefined
  return { projectName, name, title, description, url }
}

export const resolveAppConfig = (env: Record<string, string | undefined>): AppConfig => {
  const rawBase = cleanPath(env.VITE_BASE_URL)

  const baseUrl = isFullUrl(rawBase)
    ? pathOnly(rawBase)
    : (isAbsolutePath(rawBase) ? rawBase : '')

  const backendPath = (env.VITE_BACKEND_URL ?? '').trim()
    ? cleanPath(env.VITE_BACKEND_URL)
    : baseUrl

  const apiPath    = resolvePath(env.VITE_API_URL,    backendPath, 'api')
  const filePath   = resolvePath(env.VITE_FILE_URL,   backendPath, 'file')
  const thumbPath  = resolvePath(env.VITE_THUMB_URL,  backendPath, 'thumb')
  const transcPath = resolvePath(env.VITE_TRANSC_URL, backendPath, 'transc')

  const meta = resolveSiteMeta(env)
  const storagePrefix = env.VITE_STORAGE_PREFIX?.trim() || `${baseUrl}:${meta.projectName.toLowerCase()}`

  return { baseUrl, backendPath, apiPath, filePath, thumbPath, transcPath, storagePrefix, meta }
}