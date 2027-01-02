import type { AlbumItem, MediaItem, RatingItem, ServerSpace } from './objects'

export interface ServerSpaceRes {
  space: ServerSpace
}

export interface ServerSetupsRes {
  setups: {
    reactions?: string[]
    ageRatings?: RatingItem[]
    allowedExtensions?: string[]
    allowedPreviewSizes?: number[]
    isUploadDisabled?: boolean
  }
}

export interface PaginateRes<T = string> {
  total: number,
  items: T[]
}
export type AlbumMediaRes = PaginateRes<MediaItem>
export type AlbumChildrenRes = PaginateRes<AlbumItem>

/** Response to starting indexing `GET|POST /api/v1/album/{album}/index` */
export interface AlbumIndexRes {
  /** `started` — started by this request, `running` — already running, `fresh` — not required */
  sync: 'started' | 'running' | 'fresh'
}
