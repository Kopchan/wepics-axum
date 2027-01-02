import { resolveAppConfig } from './env'

const config = resolveAppConfig(import.meta.env)

export const BASE_URL         = config.baseUrl
export const BACKEND_PATH     = config.backendPath
export const API_PATH         = config.apiPath
export const FILE_PATH        = config.filePath
export const THUMB_PATH       = config.thumbPath
export const TRANSC_PATH      = config.transcPath

export const PROJECT_NAME     = config.meta.projectName
export const SITE_NAME        = config.meta.name
export const SITE_TITLE       = config.meta.title
export const SITE_DESCRIPTION = config.meta.description
export const SITE_URL         = config.meta.url
export const STORAGE_PREFIX   = config.storagePrefix
