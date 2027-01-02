/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_BASE_URL?: string
  readonly BACKEND_PATH?: string
  readonly VITE_API_URL?: string
  readonly FILE_PATH?: string
  readonly THUMB_PATH?: string
  readonly TRANSC_PATH?: string
  readonly VITE_PROJECT_NAME?: string
  readonly VITE_SITE_NAME?: string
  readonly VITE_STORAGE_PREFIX?: string
}

declare const __COMMIT_HASH__: string
declare const __COMMIT_DATE__: string
declare const __BUILD_TIME__: string
declare const __BUILD_TYPE__: 'dev'|'prod'

interface ImportMeta {
  readonly env: ImportMetaEnv
}
