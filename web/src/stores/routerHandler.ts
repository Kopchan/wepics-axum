import { computed, ref, watch, watchEffect, type WritableComputedRef } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { defineStore } from 'pinia'
import { SITE_NAME, SITE_TITLE } from '@/config'
import { albumSortTypes, mediaSortTypes } from '@/api'
import type { Album, Media, Navigator } from '@/types'
import type { AlbumSort, AlbumSortCombo, AlbumSortValue, MediaSort, MediaSortCombo, MediaSortValue, MediaTypeShort } from '@/api'
import { routeNameViewer, routeViewerType, FILTER_LIMITS, RATIO_PRESETS, RESOLUTION_PRESETS } from '@/helpers'
import { useMediaQuery } from '@vueuse/core'

type QueryPropValue = string | number | boolean | string[] | null

/** Route handler store hook */
export const useRouterHandlerStore = defineStore('routerHandler', () => {
  // --------- HOOKS ---------
  const route = useRoute() // Current route
  const router = useRouter() // Router for navigation
  const isPwaDisplayMode = useMediaQuery(
    '(display-mode: standalone) or ' +
    '(display-mode: fullscreen) or ' +
    '(display-mode: minimal-ui) or ' +
    '(display-mode: window-controls-overlay)'
  )

  // --------- INTERNAL FUNCTIONS ---------
  /** Function to create a get-set variable for a parameter (path or query) in the address bar */
  const createProp = <T extends QueryPropValue = string>(
    name: string,
    defaultValue: T | null = null,
    isPathParam = false
  ): WritableComputedRef<T> => {
    // Ref variable for the value
    const cached = ref<string | string[] | null>(null)

    // Write to the ref variable when route changes
    watchEffect(() => {
      const raw = route[isPathParam ? 'params' : 'query'][name]
      cached.value = raw as string | string[] | null
    })

    return computed<T>({
      get: (): T => {
        // Get the value from the ref variable
        const prop = cached.value

        // If the parameter is initially an array, return an array
        if (Array.isArray(defaultValue)) {
          // Return an empty array if there is no value
          if (!prop) return [] as unknown as T

          // Return the array. Try to split a string by comma
          return (Array.isArray(prop) ? prop : prop.split(',')).map(decodeURIComponent) as T
        }

        // Return an empty parameter as true
        if (prop === null) return true as T

        // Return the value or the default value
        return (prop ?? defaultValue) as T
      },
      set: (value: T) => {
        // Take old query parameters for new values
        const newQuery = { ...route.query }

        if (
          value === undefined ||
          value === false ||
          (Array.isArray(value) && value.length === 0) ||
          value === defaultValue
        ) // Remove the parameter from the address bar if set to undefined, false, empty array or default value
          delete newQuery[name]
        else if (value === true)
          // Create an empty query parameter if set to true
          newQuery[name] = null
        else if (Array.isArray(value))
          // Create/replace the parameter with comma-separated strings if an array is set
          newQuery[name] = value.map(encodeURIComponent).join(',')
        else
          // Create/replace a simple parameter with a value (number, string)
          newQuery[name] = value as string

        // Replace query parameters in the address bar with the new array
        router.replace({ query: newQuery })
      },
    })
  }

  // --------- STORES, STATES AND VARIABLES ---------
  /** Numeric range query parameter (`2..3`, `..50`, `50`, `2..`). */
  interface RangeOptions {
    low: number
    high: number
    min: number
    max: number
    precision?: number
  }

  const createRangeProp = (name: string, options: RangeOptions) => {
    const raw = createProp<string>(name, '')

    const normalize = (value: number) => {
      const clamped = Math.min(options.max, Math.max(options.min, value))
      return options.precision == null ? clamped : Number(clamped.toFixed(options.precision))
    }

    const parseNumber = (text: string) => {
      const value = Number(text)
      return Number.isFinite(value) ? normalize(value) : null
    }

    const read = (): { low: number, high: number } => {
      const text = raw.value
      if (!text) return { low: options.low, high: options.high }
      if (text.includes('..')) {
        const [left, right] = text.split('..')
        let low = left ? (parseNumber(left) ?? options.low) : options.low
        let high = right ? (parseNumber(right) ?? options.high) : options.high
        if (low > high) [low, high] = [high, low]
        return { low, high }
      }
      const value = parseNumber(text)
      return value == null
        ? { low: options.low, high: options.high }
        : { low: value, high: value }
    }

    const format = (value: number) => String(normalize(value))
    const write = (low: number, high: number) => {
      const [lo, hi] = low > high ? [high, low] : [low, high]
      const text = lo === options.low && hi === options.high
        ? ''
        : lo === hi
          ? format(lo)
          : lo === options.low
            ? `..${format(hi)}`
            : hi === options.high
              ? `${format(lo)}..`
              : `${format(lo)}..${format(hi)}`
      raw.value = text
    }

    const low = computed<number>({
      get: () => read().low,
      set: (value) => write(value, read().high),
    })
    const high = computed<number>({
      get: () => read().high,
      set: (value) => write(read().low, value),
    })

    // Keep the raw ref in the returned object so callers can tell whether the
    // URL explicitly contains this range.
    return { low, high, raw }
  }

  const replaceFilterQuery = (updates: Record<string, string | undefined>) => {
    const newQuery = { ...route.query }
    for (const [key, value] of Object.entries(updates)) {
      if (value == null || value === '') delete newQuery[key]
      else newQuery[key] = value
    }
    router.replace({ query: newQuery })
  }

  const albumData = ref<Partial<Album>>({})
  const mediaData = ref<Partial<Media>>({})
  const viewerOpened = ref(false)
  const openedPreviewSrc = ref<string>()

  // --------- PATH PARAMETERS ---------
  const targetUser      = createProp<string>('user'     ,  null , true)
  const targetAlbum     = createProp<string>('album'    , 'root', true)
  const targetTrueAlbum = createProp<string>('trueAlbum',  null , true)
  const targetMedia     = createProp<string>('media'    ,  null , true)
  const targetMediaType = createProp<string>('type'     ,  null , true)

  // --------- QUERY PARAMETERS ---------
  const sort            = createProp<MediaSortValue>('sort'   , 'date')
  const sortAlbums      = createProp<AlbumSortValue>('asort'  , 'content')
  const limit           = createProp<number>        ('limit'  , 30)
  const isReverse       = createProp<boolean>       ('r'      , false)
  const isReverseAlbums = createProp<boolean>       ('ar'     , false)
  const nested          = createProp<boolean>       ('nested' , false)
  const disrespect      = createProp<boolean>       ('disord' , false)
  const randomSeed      = createProp<number|null>   ('seed'   , null)
  const types           = createProp<MediaTypeShort[]>   ('type'   , [])
  const ratings         = createProp<string[]>      ('ratings', [])
  const tags            = createProp<string[]>      ('tags'   , [])

  // --------- Basic media filters ---------
  const sizeRange = createRangeProp('fs', {
    low: 0, high: FILTER_LIMITS.sizeMb,
    min: 0, max: FILTER_LIMITS.sizeMb, precision: 1,
  })
  const megapixelsRange = createRangeProp('mp', {
    low: 0, high: FILTER_LIMITS.megapixels,
    min: 0, max: FILTER_LIMITS.megapixels, precision: 2,
  })
  const widthRange = createRangeProp('w', {
    low: 0, high: FILTER_LIMITS.pixels,
    min: 0, max: FILTER_LIMITS.pixels, precision: 0,
  })
  const heightRange = createRangeProp('h', {
    low: 0, high: FILTER_LIMITS.pixels,
    min: 0, max: FILTER_LIMITS.pixels, precision: 0,
  })

  const sizeMin = sizeRange.low
  const sizeMax = sizeRange.high
  const megapixelsMin = megapixelsRange.low
  const megapixelsMax = megapixelsRange.high
  const widthMin = widthRange.low
  const widthMax = widthRange.high
  const heightMin = heightRange.low
  const heightMax = heightRange.high

  const resRaw = createProp<string>('res', '')
  const resolutionStrict = createProp<boolean>('rstrict', false)
  const resolutionOrientation = createProp<string>('rorient', 'sides')

  const axisMax = FILTER_LIMITS.pixels
  const parseAxisPart = (text: string) => {
    if (!text || text === '..') return { low: 0, high: axisMax }
    if (text.includes('..')) {
      const [left, right] = text.split('..')
      const low = left ? Math.max(0, Math.min(axisMax, Math.round(Number(left)))) : 0
      const high = right ? Math.max(0, Math.min(axisMax, Math.round(Number(right)))) : axisMax
      return low > high ? { low: high, high: low } : { low, high }
    }
    const value = Math.max(0, Math.min(axisMax, Math.round(Number(text))))
    return { low: value, high: value }
  }
  const formatAxisPart = (part: { low: number, high: number }) => {
    if (part.low === 0 && part.high === axisMax) return '..'
    if (part.low === part.high) return String(part.low)
    if (part.low === 0) return `..${part.high}`
    if (part.high === axisMax) return `${part.low}..`
    return `${part.low}..${part.high}`
  }

  const axes = computed(() => {
    const raw = resRaw.value
    if (!raw || raw === 'any' || RESOLUTION_PRESETS.some((preset) =>
      preset.width && preset.value.toLowerCase() === raw.toLowerCase()))
      return { long: { low: 0, high: axisMax }, short: { low: 0, high: axisMax } }
    const [longRaw, shortRaw = ''] = raw.includes(':') ? raw.split(':') : [raw, '']
    return { long: parseAxisPart(longRaw), short: parseAxisPart(shortRaw) }
  })

  const resolutionPreset = computed<string>({
    get: () => {
      if (widthRange.raw.value || heightRange.raw.value) return 'custom-sides'
      const raw = resRaw.value
      if (!raw || raw === 'any') return 'any'
      const preset = RESOLUTION_PRESETS.find((item) =>
        !!item.width && item.value.toLowerCase() === raw.toLowerCase()
      )
      return preset?.value ?? 'custom-axes'
    },
    set: (value) => {
      if (value === 'any') {
        replaceFilterQuery({ res: undefined, w: undefined, h: undefined })
      }
      else if (value === 'custom-sides') {
        replaceFilterQuery({
          res: undefined,
          w: widthRange.raw.value || '..',
          h: heightRange.raw.value || '..',
        })
      }
      else if (value === 'custom-axes') {
        const current = axes.value
        replaceFilterQuery({
          w: undefined,
          h: undefined,
          res: `${formatAxisPart(current.long)}:${formatAxisPart(current.short)}`,
        })
      }
      else {
        replaceFilterQuery({ res: value, w: undefined, h: undefined })
      }
    },
  })

  const makeAxis = (side: 'long' | 'short', edge: 'low' | 'high') => computed<number>({
    get: () => axes.value[side][edge],
    set: (value) => {
      const current = axes.value
      const next = {
        ...current,
        [side]: { ...current[side], [edge]: Math.max(0, Math.min(axisMax, Math.round(value))) },
      }
      if (next[side].low > next[side].high) {
        if (edge === 'low') next[side].high = next[side].low
        else next[side].low = next[side].high
      }
      resRaw.value = `${formatAxisPart(next.long)}:${formatAxisPart(next.short)}`
    },
  })
  const resolutionMin = makeAxis('long', 'low')
  const resolutionMax = makeAxis('long', 'high')
  const shortSideMin = makeAxis('short', 'low')
  const shortSideMax = makeAxis('short', 'high')

  const ratioRaw = createProp<string>('ratio', '')
  const ratioMaxLimit = FILTER_LIMITS.ratio
  const parseRatioRange = (text: string) => {
    if (!text || text === 'any') return { low: 0, high: ratioMaxLimit }
    if (text.includes('..')) {
      const [left, right] = text.split('..')
      const low = left ? Math.max(0, Number(left)) : 0
      const high = right ? Math.min(ratioMaxLimit, Number(right)) : ratioMaxLimit
      return low > high ? { low: high, high: low } : { low, high }
    }
    const value = Number(text)
    return Number.isFinite(value) ? { low: value, high: value } : { low: 0, high: ratioMaxLimit }
  }
  const parseRatioSide = (text: string, fallback: number) => {
    if (!text) return { low: fallback, high: fallback }
    if (text.includes('..')) {
      const [left, right] = text.split('..')
      return {
        low: left ? Number(left) : 0,
        high: right ? Number(right) : 1e9,
      }
    }
    const value = Number(text)
    return Number.isFinite(value) ? { low: value, high: value } : { low: fallback, high: fallback }
  }
  const ratioRange = computed(() => {
    const raw = ratioRaw.value
    if (!raw || raw === 'any' || RATIO_PRESETS.some((preset) => preset.value === raw))
      return { low: 0, high: ratioMaxLimit }
    if (raw.includes(':')) {
      const [numeratorRaw, denominatorRaw = ''] = raw.split(':')
      const numerator = parseRatioSide(numeratorRaw, 1)
      const denominator = parseRatioSide(denominatorRaw, 1)
      const low = numerator.low / denominator.high
      const high = numerator.high / denominator.low
      return {
        low: Math.max(0, Math.min(ratioMaxLimit, low)),
        high: Math.max(0, Math.min(ratioMaxLimit, high)),
      }
    }
    return parseRatioRange(raw)
  })
  const formatRatioRange = (low: number, high: number) => {
    if (low === 0 && high === ratioMaxLimit) return '..'
    if (low === high) return String(Number(low.toFixed(4)))
    if (low === 0) return `..${Number(high.toFixed(4))}`
    if (high === ratioMaxLimit) return `${Number(low.toFixed(4))}..`
    return `${Number(low.toFixed(4))}..${Number(high.toFixed(4))}`
  }
  const ratioPreset = computed<string>({
    get: () => {
      const raw = ratioRaw.value
      if (!raw || raw === 'any') return 'any'
      if (RATIO_PRESETS.some((preset) => preset.value === raw)) return raw
      if (raw.includes(':')) {
        const [numerator, denominator = ''] = raw.split(':')
        return numerator.includes('..') || denominator.includes('..') ? 'custom' : 'proportions'
      }
      return 'custom'
    },
    set: (value) => {
      if (value === 'any') ratioRaw.value = ''
      else if (value === 'custom') ratioRaw.value = formatRatioRange(ratioRange.value.low, ratioRange.value.high)
      else if (value === 'proportions')
        ratioRaw.value = `${Number(proportionWidth.value.toFixed(1))}:${Number(proportionHeight.value.toFixed(1))}`
      else ratioRaw.value = value
    },
  })
  const ratioMin = computed<number>({
    get: () => ratioRange.value.low,
    set: (value) => ratioRaw.value = formatRatioRange(value, ratioRange.value.high),
  })
  const ratioMax = computed<number>({
    get: () => ratioRange.value.high,
    set: (value) => ratioRaw.value = formatRatioRange(ratioRange.value.low, value),
  })
  const proportionPair = computed(() => {
    const raw = ratioRaw.value
    if (!raw.includes(':') || RATIO_PRESETS.some((preset) => preset.value === raw))
      return { width: 16, height: 9 }
    const [widthRaw, heightRaw = ''] = raw.split(':')
    const width = parseRatioSide(widthRaw, 16).low
    const height = parseRatioSide(heightRaw, 9).low
    return {
      width: Math.max(1, Math.min(64, Number.isFinite(width) ? width : 16)),
      height: Math.max(1, Math.min(64, Number.isFinite(height) ? height : 9)),
    }
  })
  const proportionWidth = computed<number>({
    get: () => proportionPair.value.width,
    set: (value) => {
      const width = Math.max(1, Math.min(64, Number(value.toFixed(1))))
      ratioRaw.value = `${width}:${proportionPair.value.height}`
    },
  })
  const proportionHeight = computed<number>({
    get: () => proportionPair.value.height,
    set: (value) => {
      const height = Math.max(1, Math.min(64, Number(value.toFixed(1))))
      ratioRaw.value = `${proportionPair.value.width}:${height}`
    },
  })

  // --------- COMPUTED PARAMETERS ---------
  const mSortType  = computed((): MediaSort|undefined => mediaSortTypes.find(s => s.value === sort.value))
  const aSortType  = computed((): AlbumSort|undefined => albumSortTypes.find(s => s.value === sortAlbums.value))
  const mSortCombo = computed((): MediaSortCombo => ({
    name: sort.value ?? 'name',
    reverse: (mSortType.value?.reverse ?? false) !== isReverse.value,
    special: (sort.value !== 'random') ? '' : randomSeed.value?.toString(),
  }))
  const aSortCombo = computed((): AlbumSortCombo => ({
    name: sortAlbums.value ?? 'name',
    reverse: (aSortType.value?.reverse ?? false) !== isReverseAlbums.value,
    special: (sortAlbums.value === 'content') ? sort.value : 
      (sortAlbums.value === 'random' ) ? randomSeed.value?.toString() : 
        undefined,
  }))

  const filterRange = (
    field: string,
    low: number,
    high: number,
    limit: number,
    format: (value: number) => string,
  ): string | null => {
    const lo = low > 0 ? format(low) : ''
    const hi = high < limit ? format(high) : ''
    if (!lo && !hi) return null
    if (lo && hi && lo === hi) return `${field}:${lo}`
    return `${field}:${lo}..${hi}`
  }

  /** Media filters sent to `/media` and album preview requests. */
  const mediaFilter = computed<string[]>(() => {
    const terms: (string | null)[] = []
    const size = (value: number) => `${Number(value.toFixed(2))}M`
    const pixels = (value: number) => `${Math.round(value)}`
    const megapixels = (value: number) => `${Number(value.toFixed(2))}`
    const ratio = (value: number) => value.toFixed(2)

    terms.push(filterRange('size', sizeMin.value, sizeMax.value, FILTER_LIMITS.sizeMb, size))
    terms.push(filterRange('mpixels', megapixelsMin.value, megapixelsMax.value, FILTER_LIMITS.megapixels, megapixels))

    const resolution = RESOLUTION_PRESETS.find((preset) => preset.value === resolutionPreset.value)
    if (resolution?.width && resolution.height) {
      const long = Math.max(resolution.width, resolution.height)
      const short = Math.min(resolution.width, resolution.height)
      if (resolutionStrict.value) {
        terms.push(`resolution:${long}`)
        terms.push(`shortside:${short}`)
      }
      else {
        terms.push(`resolution:>=${long}`)
        terms.push(`shortside:>=${short}`)
      }
      if (resolutionOrientation.value === 'wide') terms.push('ratio:>=1')
      else if (resolutionOrientation.value === 'tall') terms.push('ratio:<=1')
    }
    else if (resolutionPreset.value === 'custom-sides') {
      terms.push(filterRange('width', widthMin.value, widthMax.value, FILTER_LIMITS.pixels, pixels))
      terms.push(filterRange('height', heightMin.value, heightMax.value, FILTER_LIMITS.pixels, pixels))
    }
    else if (resolutionPreset.value === 'custom-axes') {
      terms.push(filterRange('resolution', resolutionMin.value, resolutionMax.value, FILTER_LIMITS.pixels, pixels))
      terms.push(filterRange('shortside', shortSideMin.value, shortSideMax.value, FILTER_LIMITS.pixels, pixels))
    }

    if (ratioPreset.value === 'custom')
      terms.push(filterRange('ratio', ratioMin.value, ratioMax.value, FILTER_LIMITS.ratio, ratio))
    else if (ratioPreset.value === 'proportions') {
      const proportion = (value: number) => `${Number(value.toFixed(1))}`
      terms.push(`ratio:${proportion(proportionWidth.value)}:${proportion(proportionHeight.value)}`)
    }
    else if (ratioPreset.value !== 'any')
      terms.push(RATIO_PRESETS.find((preset) => preset.value === ratioPreset.value)?.term ?? null)

    return terms.filter((term): term is string => !!term)
  })

  // --------- WATCHERS ---------
  // If the album name changed or an image opened, change the tab title
  watch(
    () => [albumData.value?.name, mediaData.value?.name, targetAlbum, isPwaDisplayMode],
    () => {
      const imgName = mediaData.value?.name?.replace(/\.[^.]+$/, '')
      const albName = mediaData.value?.album?.name ?? (targetAlbum.value !== 'root') ? albumData.value?.name : undefined
      const titleParts = [...[imgName, albName].filter(Boolean)]

      const isPWA = isPwaDisplayMode.value
        || (window.navigator as Navigator)?.standalone
        || document.referrer.includes('android-app://')
        || false

      if (!isPWA && titleParts.length > 0)
        titleParts.push(SITE_NAME)

      document.title = titleParts.length > 0
        ? titleParts.join(' • ')
        : SITE_TITLE
    }
  )

  // If sorting switched to random, generate a seed if it doesn't exist yet
  watch([
    sort,
    sortAlbums,
  ], () => {
    if (sort.value === 'random' || sortAlbums.value === 'random')
      randomSeed.value ??= Math.floor(100000 + Math.random() * 900000)
    else
      randomSeed.value = null
  })

  // --------- ACTIONS ---------
  /** Simple viewer opening */
  const openViewerAnimateless = (
    media: Media,
    mediaRefs: Record<string, HTMLVideoElement | HTMLImageElement | null> = {}
  ) => {
    // Store all image data in the store
    mediaData.value = media

    const mediaRef = mediaRefs?.[media.hash]

    if (mediaRef instanceof HTMLVideoElement) {
      // Record the video timeline
      const watchedToNow = mediaRef.currentTime
      if (!media?.watchedTo || (watchedToNow != null && media.watchedTo < watchedToNow))
        media.watchedTo = watchedToNow

      // Use the preview from the video that was already loaded
      if (mediaRef.poster)
        openedPreviewSrc.value = mediaRef.poster
    }
    else if (mediaRef instanceof HTMLImageElement) {
      // Use the preview image that was already loaded
      openedPreviewSrc.value = mediaRef.currentSrc
    }
    console.log('openViewer', { mediaRef, media, mhash: media.hash, openedPreviewSrc: openedPreviewSrc.value })

    router.push({
      name: routeNameViewer(!!targetUser.value, media),
      query: route.query,
      params: {
        user: targetUser.value,
        type: routeViewerType(media?.type),
        album: albumData.value?.alias ?? targetAlbum.value,
        trueAlbum: media?.album?.alias ?? media?.album?.hash,
        media: media?.hash,
      },
    })
  }
  /** Opening the viewer with an attempt to animate */
  const openViewer = (
    media: Media,
    mediaRefs: Record<string, HTMLVideoElement | HTMLImageElement | null> = {}
  ) => {
    openViewerAnimateless(media, mediaRefs)
  }

  return {
    viewerOpened, openedPreviewSrc,
    albumData, mediaData,

    targetAlbum, targetUser, targetMedia, targetTrueAlbum, targetMediaType,

    limit, sort, isReverse, tags, nested, sortAlbums,
    isReverseAlbums, disrespect, randomSeed, types, ratings,

    sizeMin, sizeMax, megapixelsMin, megapixelsMax,
    resolutionMin, resolutionMax, shortSideMin, shortSideMax,
    widthMin, widthMax, heightMin, heightMax,
    resolutionPreset, resolutionStrict, resolutionOrientation,
    ratioPreset, ratioMin, ratioMax, proportionWidth, proportionHeight, mediaFilter,

    mSortType, aSortType,
    mSortCombo, aSortCombo,

    openViewer,
  }
})
