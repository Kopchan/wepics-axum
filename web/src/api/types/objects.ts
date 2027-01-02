export type MediaType = 'image'|'video'|'audio'|'animated'|'vector'

export interface MediaItem {
  hash: string
  sign?: string
  exp?: number
  name?: string
  ext?: string
  type?: MediaType
  ratio?: number
  width?: number
  height?: number
  size?: number
  date?: string
  ratingLevel?: number
  album?: AlbumItem
  reactions?: Reactions
  // Video
  duration?: number
  bitrate?: number
  framerate?: number
}

export interface AlbumStats {
  size?: number
  albumsCount?: number
  mediasCount?: number
  imagesCount?: number
  videosCount?: number
  audiosCount?: number
  duplicaCount?: number
  duration?: number
}

export interface AlbumItem {
  hash: string
  alias?: string
  name?: string
  pathName?: string
  title?: string
  description?: string
  access?: 'inherit' | 'private' | 'members' | 'public'
  hidden?: boolean
  path?: string
  ratingLevel?: number
  ancestors?: AlbumItem[]
  children?: AlbumItem[]
  oldAliases?: string[]
  stats?: {
    direct?: AlbumStats
    nested?: AlbumStats
  }
  orderLevel?: number
  indexedAt?: string
  createdAt?: string
  contentSort?: string
  media?: MediaItem[]
  // Admin
}

export interface AuthUser {
  token?: string
  isAdmin?: boolean
  nickname?: string
}

export interface ReactionState {
  isYouSet: boolean
  count: number
}

export type Reactions = Record<string, ReactionState>

/** Phase of a background indexing job */
export type IndexPhase = 'scanning' | 'indexing' | 'done' | 'error'

/** A single indexing progress event (SSE `GET /api/v1/index/events`) */
export interface IndexEvent {
  /** Job identifier; increments with every run */
  jobId: number
  /** Album from which the job was started (task key) */
  rootHash: string
  /** Album currently being processed (for nested indexing — a child) */
  albumHash: string
  albumName: string
  phase: IndexPhase
  filesDone: number
  filesTotal: number
  dirsDone: number
  dirsTotal: number
  /** Counters for the `albumHash` album only (for nested indexing — its own) */
  albumFilesDone: number
  albumFilesTotal: number
  albumDirsDone: number
  albumDirsTotal: number
  newAlbums: number
  newMedia: number
  /** Album data actually changed: only then should it be re-requested */
  changed: boolean
  /** File or folder the job is currently on */
  current?: string
  done: boolean
  error?: string
}

export type RatingPreset = 'hide' | 'blur'

export interface RatingItem {
  level: string | number
  code: string
  name?: string
  color?: string
  description?: string
  preset?: RatingPreset
}

export interface ServerSpace {
  total: number;
  free: number;
  used: number;
  appUsed: number;
  systemUsed: number;
  usedPercent: number;
  gotAt: string;
  isUploadDisabled: boolean;
}