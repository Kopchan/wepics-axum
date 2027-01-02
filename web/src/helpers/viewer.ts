import type { MediaType } from '@/api'
import type { Media } from '@/types'

export const routeNameViewer = (
  hasUser: boolean,
  media: Media | null | undefined,
  nestedAlbum: string | null = null,
): string =>
  (hasUser ? 'user' : 'open')
  + 'Album'
  + ((media?.album?.alias ?? media?.album?.hash ?? nestedAlbum) ? 'Nested' : '')
  + 'Media'

export const routeViewerType = (type: MediaType|undefined): string => {
  switch (type) {
  case 'video' : return 'v'
  case 'audio' : return 'a'
  case 'vector': return 'e'
  default:       return 'i'
  }
}
