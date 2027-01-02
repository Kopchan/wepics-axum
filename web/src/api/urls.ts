import { API_PATH, FILE_PATH, THUMB_PATH, TRANSC_PATH } from '@/config'
import type {
  MediaItem, PreviewDimension, AlbumChildrenParams, AlbumInfoParams, AlbumMediaParams,
  AlbumReindexParams, QueryList, SortCombo,
} from './types'

/** Builder for the Secure Link suffix for a file (media preview/original file) */
const mediaSecureLinkPart = (media?: MediaItem): string => {
  const query = [
    qParam('sign', media?.sign),
    qParam('exp', media?.exp),
  ].filter(Boolean).join('&')
  return query ? `?${query}` : ''
}

const hasValue = (data?: QueryList<number | boolean | string>): boolean => {
  if (!data) return false
  const valid = data.filter((item): item is number | boolean | string => item != null)
  return valid.length > 0 && !(valid.length === 1 && !valid[0])
}

/** Builder for a sorting string element */
const buildSort = ({name, reverse = false, special = undefined}: SortCombo): string =>
  `${reverse ? '-' : ''}${name}${special ? `:${special}` : ''}`

const buildBool = (v: boolean): string =>
  (v ? '+' : '-')

type QueryPrimitive = string | number | boolean | null | undefined

/** Parameter for flags without a value (e.g. ancests: true -> 'ancests') */
const qFlag = (key: string, value?: boolean | null): string =>
  value ? key : ''

/** Parameter for single values (string, number) */
const qParam = (key: string, value: QueryPrimitive): string =>
  value !== undefined && value !== null && value !== ''
    ? `${key}=${value}`
    : ''

/** Parameter for arrays (ignores only undefined and null, preserving false and 0) */
const qList = <T>(
  key: string,
  items?: QueryList<T> ,
  separator = ',',
  mapFn: (item: T) => QueryPrimitive = String,
): string => {
  if (!items || items.length === 0) return ''

  const validItems = items.filter((item): item is T => item != null)
  if (validItems.length === 0) return ''

  const joined = validItems
    .map(mapFn)
    .filter((v) => v !== '' && v != null)
    .join(separator)

  return joined ? `${key}=${joined}` : ''
}

/** Builder for the final URL with parameters (drops empty string parameters, joins parameters) */
const buildUrl = (baseUrl: string, params: string[]): string => {
  const query = params.filter(Boolean).join('&')
  return query ? `${baseUrl}?${query}` : baseUrl
}


/** URI/URL ROUTES for interacting with the backend */
export const urls = {
  // ROOT
  /** Get common presets     `GET /api/v1/setups` */
  setups: (): string => `${API_PATH}/v1/setups`,
  /** Get storage information  `GET /api/v1/space` */
  space:  (): string => `${API_PATH}/v1/space`,

  // AUTHENTICATION
  /** Signup  `POST /api/v1/auth/signup` */
  authSignUp: (): string => `${API_PATH}/v1/auth/signup`,
  /** Login         `POST /v1/auth/login` */
  authLogIn : (): string => `${API_PATH}/v1/auth/login`,
  /** Logout        `POST /v1/auth/logout` */
  authLogOut: (): string => `${API_PATH}/v1/auth/logout`,

  // USERS
  /** Get all system users  `GET /api/v1/users` */
  users: (): string => `${API_PATH}/v1/users`,

  // ALBUM
  /** Reindex album  `GET|POST /api/v1/album/{album}/index` */
  albumReindex: (albumHash: string, {
    force  = true,
    nested = false,
  }: AlbumReindexParams = {}): string =>
    buildUrl(`${API_PATH}/v1/album/${albumHash}/index`, [
      qFlag('force',  force),
      qFlag('nested', nested),
    ]),

  /** Progress stream of all running indexing jobs  `GET /api/v1/index/events` (SSE) */
  indexEvents: (): string => `${API_PATH}/v1/index/events`,

  /** Set album access rule  `POST /api/v1/album/{album}/access` */
  albumAccess : (albumHash: string): string =>
    `${API_PATH}/v1/album/${albumHash}/access`,

  // Actions on album  `POST /api/v1/album/{album}`
  album: (albumHash: string) => `${API_PATH}/v1/album/${albumHash}`,

  /** Get album info and (optionally) first pages of children/grandchildren with some media  `GET /api/v1/album/{album}` */
  albumInfo: (albumHash: string, {
    alimit  = [0], // [10,10], ['*','*']
    mlimit  = [0], // [30,30,4]
    mnest   = [false], // [0,0,1]
    ancests = false,
    asort   = [{name: 'name'}],
    msort   = [{name: 'name'}],
    mtype   = [],
    mtag    = [],
    mrating = [],
    mfilter = [],
  }: AlbumInfoParams = {}): string =>
    buildUrl(`${API_PATH}/v1/album/${albumHash}`, [
      qList('alimit',  alimit, '/'),
      hasValue(alimit) ? qList('asort', asort, ',', buildSort) : '',
      qFlag('ancests', ancests),
      qList('mlimit',  mlimit, '/'),
      hasValue(mlimit) ? qList('msort', msort, ',', buildSort) : '',
      hasValue(mnest)  ? qList('mnest', mnest, '/', buildBool) : '',
      qList('mtype',   mtype),
      qList('mtag',    mtag),
      qList('mrating', mrating),
      qList('mfilter', mfilter, ',', encodeURIComponent),
    ]),

  /** Get a portion of the child albums list and (optionally) with grandchildren and some media  `GET /api/v1/album/{album}/childs` */
  albumChildren: (albumHash: string, {
    page    = 1,
    alimit  = [10], // [10,10]
    mlimit  = [0], // [30,4]
    mnest   = [false], // [0,1]
    asort   = [{name: 'name'}],
    msort   = [{name: 'name'}],
    mtype   = [],
    mtag    = [],
    mrating = [],
    mfilter = [],
  }: AlbumChildrenParams = {}): string =>
    buildUrl(`${API_PATH}/v1/album/${albumHash}/childs`, [
      qParam('page',   page),
      qList('alimit',  alimit, '/'),
      hasValue(alimit) ? qList('asort', asort, ',', buildSort) : '',
      qList('mlimit',  mlimit, '/'),
      hasValue(mlimit) ? qList('msort', msort, ',', buildSort) : '',
      hasValue(mnest)  ? qList('mnest', mnest, '/', buildBool) : '',
      qList('mtype',   mtype),
      qList('mtag',    mtag),
      qList('mrating', mrating),
      qList('mfilter', mfilter, ',', encodeURIComponent),
    ]),

  /** Get a portion of the album's media list  `GET /api/v1/album/{album}/media` */
  albumMedia: (albumHash: string, {
    page   = 1,
    limit  = 30,
    sort   = [{name: 'name'}],
    nest   = false,
    type   = [],
    tag    = [],
    rating = [],
    filter = [],
  }: AlbumMediaParams = {}): string =>
    buildUrl(`${API_PATH}/v1/album/${albumHash}/media`, [
      qParam('page',   page),
      qParam('limit',  limit),
      qList ('sort',   sort, ',', buildSort),
      qFlag ('nest',   nest),
      qList ('type',   type),
      qList ('tag',    tag),
      qList ('rating', rating),
      qList ('filter', filter),
    ]),

  // MEDIA
  /** Get media info  `GET /api/v1/album/{album}/media/{media}` */
  mediaInfo: (albumHash: string, mediaHash: string) =>
    `${API_PATH}/v1/album/${albumHash}/media/${mediaHash}`,

  /** Set|Remove media reaction  `POST|DELETE /api/v1/album/{album}/media/{media}/reaction` */
  mediaReaction : (albumHash: string, mediaHash: string, reaction: string): string =>
    `${API_PATH}/v1/album/${albumHash}/media/${mediaHash}/reaction?value=${encodeURIComponent(reaction)}`,

  /** Set|Remove media tag  `POST|DELETE /api/v1/album/{album}/media/{media}/tag` */
  mediaTag : (albumHash: string, mediaHash: string, tag: string): string =>
    `${API_PATH}/v1/album/${albumHash}/media/${mediaHash}/tag?tag=${encodeURIComponent(tag)}`,

  albumTag : (albumHash: string, tag: string, scope: 'album'|'subtree' = 'album'): string =>
    `${API_PATH}/v1/album/${albumHash}/tag?tag=${encodeURIComponent(tag)}&scope=${scope}`,

  mediaTags : (albumHash: string, mediaHash: string): string =>
    `${API_PATH}/v1/album/${albumHash}/media/${mediaHash}/tags`,

  albumTags : (albumHash: string): string =>
    `${API_PATH}/v1/album/${albumHash}/tags`,

  // MEDIA FILES
  /** Original media file  `GET /file/v1/{album}/{media}` */
  mediaOrig     : (albumHash: string, media: MediaItem): string =>
    `${FILE_PATH}/v1/${albumHash}/${media.hash}${mediaSecureLinkPart(media)}`,

  /** Generate and get media preview of a certain size  `GET /thumb/v1/{album}/{media}/{direction}{size}` */
  mediaThumb    : (albumHash: string, media: MediaItem, dimension: PreviewDimension = 'h', size: number = 480): string =>
    `${THUMB_PATH}/v1/${albumHash}/${media.hash}/${dimension}${size}${mediaSecureLinkPart(media)}`,

  /** Generate and get video preview of media of a certain size  `GET /transc/v1/{album}/{media}/{direction}{size}` */
  mediaTranscode: (albumHash: string, media: MediaItem, dimension: PreviewDimension = 'h', size: number = 480): string =>
    `${TRANSC_PATH}/v1/${albumHash}/${media.hash}/${dimension}${size}${mediaSecureLinkPart(media)}`,

}

export default urls
