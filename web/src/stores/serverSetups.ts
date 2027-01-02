import { urls, type RatingPreset, type ServerSetupsRes } from '@/api'
import { fetchWrapper, storageWrapper } from '@/helpers'
import type { Rating } from '@/types'
import { defineStore } from 'pinia'
import { ref } from 'vue'

/** Server presets store hook */
export const useServerSetupsStore = defineStore('serverSetups', () => {
  // --------- LOCAL PERSISTENT STORES ---------
  const ratingsStorage = storageWrapper<Record<string, RatingPreset>>('ratings')

  // --------- SERVER PRESETS ---------
  const allowedReactions    = ref<string[]>([])
  const ageRatings          = ref<Rating[]>([])
  const allowedExtensions   = ref<string[]>(['jpg', 'png'])
  const allowedPreviewSizes = ref<number[]>([144, 240, 360, 480, 720, 1080])
  const isUploadDisabled    = ref(false)

  // --------- ACTIONS ---------
  /** Pre-request server presets (cached http response) and set them */
  const preLoad = () => fetchWrapper.get<ServerSetupsRes>(urls.setups()).then(data => {

    if (data.setups.reactions           != null) allowedReactions   .value = data.setups.reactions
    if (data.setups.ageRatings          != null) ageRatings         .value = data.setups.ageRatings
    if (data.setups.allowedExtensions   != null) allowedExtensions  .value = data.setups.allowedExtensions
    if (data.setups.allowedPreviewSizes != null) allowedPreviewSizes.value = data.setups.allowedPreviewSizes
    if (data.setups.isUploadDisabled    != null) isUploadDisabled   .value = data.setups.isUploadDisabled

    ageRatings.value.forEach(rat => {
      const device = ratingsStorage?.[rat.code]
      rat.globalPreset = rat.preset
      rat.devicePreset = device
      if (device) rat.preset = device
    })
  })

  // --------- EXTERNAL FUNCTIONS ---------
  /** Get the nearest allowed preview size for the given one */
  const getAllowedSize = (size: number): number =>
    allowedPreviewSizes.value.find(s => size <= s)
    ?? allowedPreviewSizes.value.at(-1)
    ?? size

  /** Get the style preset (nothing/blur/hide) for the age rating */
  const getRatingPreset = (
    albumRating: number | undefined,
    mediaRating: number | undefined
  ): RatingPreset | undefined => {
    if (!albumRating && !mediaRating)
      return

    const targetLevel = mediaRating ?? albumRating
    const rating = ageRatings.value.find(r => r.level === targetLevel)
    return rating?.preset
  }

  // TODO: also fetch the account

  return {
    preLoad,
    allowedReactions,
    allowedImageExtensions: allowedExtensions,
    allowedPreviewSizes, getAllowedSize,
    isUploadDisabled,
    ageRatings, ratingsStorage, getRatingPreset,
  }
})
