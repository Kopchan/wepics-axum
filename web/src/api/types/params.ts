import type { Component } from 'vue'
import type { SelectorOption } from '@/types'
import {
  ArrowDownUpIcon, BookAIcon, CalendarIcon, DicesIcon, RulerDimensionLineIcon, ProportionsIcon,
  RatioIcon, SaveIcon, SmileIcon, HourglassIcon, GalleryHorizontalEndIcon,
  FoldersIcon, FileIcon, ImageIcon, VideoIcon, Music2Icon, FolderPlusIcon, SearchCheckIcon,
  ArchiveIcon,
} from '@lucide/vue'

// ========= QUERY PARAMETERS ELEMENT =========

/** Preview size axis */
export type PreviewDimension = 'h' | 'w' | 'q'

/** Media type (image/video/audio/animation/vector) */
export type MediaTypeShort = 'img' | 'vid' | 'aud' | 'ani' | 'vec';

// Sorting _________

/** Sorting option skeleton (friendly name/api name/default direction/icon) */
export interface SortType extends SelectorOption {
  name: string
  value: string
  reverse: boolean | null
  icon: Component
}

/** Media sorting options */
export const mediaSortTypes = [
  { name: 'Name'      , value: 'name'      , reverse: false , icon: BookAIcon },
  { name: 'Date'      , value: 'date'      , reverse: true  , icon: CalendarIcon },
  { name: 'Random'    , value: 'random'    , reverse: null  , icon: DicesIcon },
  { name: 'Size'      , value: 'size'      , reverse: true  , icon: SaveIcon },
  { name: 'Height'    , value: 'height'    , reverse: true  , icon: RulerDimensionLineIcon },
  { name: 'Width'     , value: 'width'     , reverse: true  , icon: RulerDimensionLineIcon },
  { name: 'Ratio'     , value: 'ratio'     , reverse: true  , icon: ProportionsIcon },
  { name: 'Squareness', value: 'square'    , reverse: false , icon: RatioIcon },
  { name: 'Reacts'    , value: 'reacts'    , reverse: true  , icon: SmileIcon },
  { name: 'Duration'  , value: 'duration'  , reverse: true  , icon: HourglassIcon },
  { name: 'Bitrate'   , value: 'bitrate'   , reverse: true  , icon: ArrowDownUpIcon },
  { name: 'Framerate' , value: 'framerate' , reverse: true  , icon: GalleryHorizontalEndIcon },
//{ name: 'Frames'    , value: 'frames'    , reverse: true  , icon: ImagesIcon },
] as const satisfies readonly SortType[]
export type MediaSort      = typeof mediaSortTypes[number];
export type MediaSortValue = MediaSort['value'] | 'order';

/** Album sorting options */
export const albumSortTypes = [
  { name: 'Name'    , value: 'name'      , reverse: false , icon: BookAIcon },
  { name: 'Content' , value: 'content'   , reverse: true  , icon: ArchiveIcon },
  { name: 'Random'  , value: 'random'    , reverse: null  , icon: DicesIcon },
  { name: 'Size'    , value: 'size'      , reverse: true  , icon: SaveIcon },
  { name: 'Duration', value: 'duration'  , reverse: true  , icon: HourglassIcon },
  { name: 'Albums'  , value: 'albums'    , reverse: true  , icon: FoldersIcon },
  { name: 'Medias'  , value: 'medias'    , reverse: true  , icon: FileIcon },
  { name: 'Images'  , value: 'images'    , reverse: true  , icon: ImageIcon },
  { name: 'Videos'  , value: 'videos'    , reverse: true  , icon: VideoIcon },
  { name: 'Audios'  , value: 'audios'    , reverse: true  , icon: Music2Icon },
  { name: 'Created' , value: 'created'   , reverse: true  , icon: FolderPlusIcon },
  { name: 'Indexed' , value: 'indexed'   , reverse: true  , icon: SearchCheckIcon },
//{ name: 'Frames'  , value: 'frames'    , reverse: true  , icon: ImagesIcon },
] as const satisfies readonly SortType[]
export type AlbumSort      = typeof albumSortTypes[number];
export type AlbumSortValue = AlbumSort['value'] | 'order';

/** Selected sorting */
export interface SortCombo<T extends string = string> {
  name: T
  reverse?: boolean|null
  special?: string|null
}
export type MediaSortCombo = SortCombo<MediaSortValue>
export type AlbumSortCombo = SortCombo<AlbumSortValue>


// ========= QUERY PARAMETERS COMPOSITE =========

/** Array of parameters that can be */
export type QueryList<T> = readonly (T | undefined)[]

/** Limit with possible infinite selection */
export type LimitItem = number | '*'

/** Query parameters for a portion of an album's media list */
export interface AlbumMediaParams {
  /** Page/chunk number */
  page   ?: number
  /** Chain of sortings with direction */
  sort   ?: QueryList<MediaSortCombo>
  /** Limit on the number of items in a portion. '*' - infinity */
  limit  ?: LimitItem
  /** Filter by types */
  type   ?: QueryList<MediaTypeShort>
  /** Filter by tags */
  tag    ?: QueryList<string>
  /** Filter by age rating */
  rating ?: QueryList<string | number>
  /** Various meta value filters */
  filter ?: QueryList<string>
  /** Include nested results */
  nest   ?: boolean
}

/** Basic query parameters for album information */
interface BaseAlbumQueryParams {
  // Related albums
  /** Chain of album sortings with direction (also applies to albums nested in the album) */
  asort  ?: QueryList<AlbumSortCombo>
  /** Layer switch - display child albums.
   * From root ([0]), children (e.g. [10]), children and grandchildren (e.g. [10,10]).
   * Limit on the number of items in a portion (at each layer).
   * '*' - infinity */
  alimit ?: QueryList<LimitItem>

  // Related media
  /** Chain of media sortings with direction (also applies to albums nested in the album) */
  msort  ?: QueryList<MediaSortCombo>
  /** Limit on the number of media items in a portion.
   * Each array value is for a separate layer (for root [30]/children [0,30]/grandchildren [0,30,4] albums) */
  mlimit ?: QueryList<LimitItem>
  /** Filter media by types on them */
  mtype  ?: QueryList<MediaTypeShort>
  /** Filter media by age rating on them */
  mrating?: QueryList<string | number>
  /** Filter media by tags on them */
  mtag   ?: QueryList<string>
  /** Filter media by their meta values */
  mfilter?: QueryList<string>
  /** Include nested media in results. Each array value is for a separate layer ([false,false,true]) */
  mnest  ?: QueryList<boolean>
}

/** Query parameters for a portion of the album's children/grandchildren list */
export interface AlbumChildrenParams extends BaseAlbumQueryParams {
  /** Page/chunk number */
  page?: number
}

/** Parameters for starting album reindexing */
export interface AlbumReindexParams {
  /** Index even if the index is fresh */
  force ?: boolean
  /** Index the entire subtree, not just the current folder */
  nested?: boolean
}

/** Parameters for requesting album information */
export interface AlbumInfoParams extends BaseAlbumQueryParams {
  /** Get the chain of ancestors */
  ancests?: boolean
}
