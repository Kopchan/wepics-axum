import { urls } from '@/api'
import fetchWrapper from './fetchWrapper'
import type { Media } from '@/types'

export const toggleReaction = (albumHash: string | undefined, media: Media, reaction: string): void => {
  const isYouSetted = media.reactions?.[reaction]?.isYouSet || false

  fetchWrapper[isYouSetted ? 'delete' : 'post'](
    urls.mediaReaction(
      media?.album?.alias ?? media?.album?.hash ?? albumHash ?? '',
      media.hash,
      reaction
    )
  ).then(() => {
    if (!media.reactions)
      media.reactions = {}

    if (!media.reactions[reaction])
      media.reactions[reaction] = {
        isYouSet: !isYouSetted,
        count: isYouSetted ? -1 : 1,
      }
    else {
      media.reactions[reaction].isYouSet = !isYouSetted
      media.reactions[reaction].count += isYouSetted ? -1 : 1
    }
  })
}
