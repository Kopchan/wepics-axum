import { computed, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import { storageWrapper } from '@/helpers'
import { useDevicePixelRatio } from '@vueuse/core'
import { useServerSetupsStore } from './serverSetups'
import type { PreviewDimension } from '@/api'

interface SettingsData {
  size?: number
  isStrictSize?: number
  isRealSize?: number
  lines?: number
  gap?: number
  extGap?: boolean
  radius?: number
  orientation?: string
  theme?: string
  ambient?: boolean
  albumsLayout?: string
  lineWidth?: number
  [key: string]: unknown
}

/** Application settings store hook */
export const useSettingsStore = defineStore('settings', () => {
  // --------- HOOKS and LOCAL PERSISTENT STORES ---------
  const { getAllowedSize } = useServerSetupsStore()
  const { pixelRatio } = useDevicePixelRatio()
  const settings = storageWrapper<SettingsData>('settings') // Saved localStorage settings

  // --------- INTERNAL FUNCTIONS ---------
  /** Create a parameter in localStorage with a default value */
  const createProp = <T>(name: string, defaultValue: T) => {
    return computed<T>({
      get: ()      => (settings[name] as T) ?? defaultValue,
      set: (value) => { settings[name] = value },
    })
  }

  // Document DOM body for applying style variables and classes
  const body = document.body

  /** Convert a string to kebab-case (e.g. extGap to ext-gap) */
  const toKebab = (str: string) => str.replace(/[A-Z]/g, letter => ('-'+letter.toLowerCase()))

  /** Create a parameter in localStorage with a default value and bind it to a var on body in the DOM */
  const createPropSyncVar = <T>(name: string, defaultValue: T, unit: string = '') => {
    const prop = computed<T>({
      get: ()      => (settings[name] as T) ?? defaultValue,
      set: (value) => { settings[name] = value },
    })
    const varName = '--'+toKebab(name)

    watch(prop, (newVal) => {
      if (typeof newVal === 'boolean') {
        body.style.setProperty(varName, newVal ? '1' : '0')
      } else {
        body.style.setProperty(varName, `${newVal}${unit ?? ''}`)
      }
    }, { immediate: true })

    return prop
  }

  /** Create a parameter in localStorage with a default value and toggle a class on body in the DOM */
  const createPropSyncClass = (name: string, defaultValue: boolean) => {
    const prop = computed({
      get: ()       => (settings[name] ?? defaultValue),
      set: (value) => { settings[name] = value },
    })

    watch(prop, (newVal) => {
      const body = document.body
      const className = toKebab(name)

      if (newVal) body.classList.add(className)
      else body.classList.remove(className)
    }, { immediate: true })

    return prop
  }

  /** Create a parameter in localStorage with a default value and apply the value as a class on body in the DOM */
  const createPropSyncClassOptions = <T>(
    name: string,
    defaultValue: T,
    usePrefix: boolean|string = false
  ) => {
    const prop = computed({
      get: () => (settings[name] ?? defaultValue) as T,
      set: (value) => { settings[name] = value },
    })

    watch(prop, (newVal, oldVal) => {
      const body = document.body

      const classPrefix = usePrefix ? `${(usePrefix === true) ? usePrefix : name}--` : ''

      if (oldVal) body.classList.remove(`${classPrefix}${oldVal}`)

      body.classList.add(`${classPrefix}${newVal}`)
    }, { immediate: true })

    return prop
  }

  // --------- SAVED PARAMETERS ---------
  const size          = createPropSyncVar<number> ('size', 480, 'px')
  const isStrictSize  = createProp<boolean>       ('isStrictSize', false)
  const isRealSize    = createProp<boolean>       ('isRealSize', false)
  const lines         = createProp<number>        ('lines', 0)
  const lineWidth     = createPropSyncVar<number> ('lineWidth', 720, 'px')
  const gap           = createPropSyncVar<number> ('gap', 8, 'px')
  const extGap        = createPropSyncVar<boolean>('extGap', true)
  const radius        = createPropSyncVar<number> ('radius', 12, 'px')

  // --------- SAVED STATES ---------
  const theme         = createProp<'auto'|'dark'|'light'>  ('theme', 'auto')
  const ambient       = createPropSyncClass                ('ambient', true)
  const zen           = createPropSyncClass                ('zen', false)
  const openPreviewTo = createProp<'fit'|'screen'|'window'>('viewerOpenMode', 'fit')
  const wallLayout    = createPropSyncClassOptions<'justified'|'masonry'|'grid'|'squares'>('layout', 'justified')
  const albumsLayout  = createProp<'hide'|'grid'|'lines'>  ('albumsLayout', 'lines')
  const position      = createProp<object>('position', { width: 1024, height: 768, x: 100, y: 100 })

  // --------- TOGGLES ---------
  const scroll = ref(true)

  // --------- COMPUTED PARAMETERS ---------
  const orientation = computed<PreviewDimension>(() => {
    if (wallLayout.value === 'justified') return 'h'
    if (wallLayout.value === 'squares') return 'q'
    return 'w'
  })
  const pixelSize        = computed(() => size.value * pixelRatio.value)
  const imagePreviewSize = computed(() => getAllowedSize(pixelSize.value * (isStrictSize.value ? 1 : 1.2)))
  const albumPreviewSize = computed(() => getAllowedSize(pixelSize.value / 2))

  // --------- ACTIONS ---------
  /** Reset settings */
  const reset = (): void => {
    for (const key in settings) {
      delete settings[key]
    }
  }

  return {
    settings,
    size, isStrictSize, isRealSize, lines, gap, extGap, radius, lineWidth,
    orientation, theme, ambient, zen, albumsLayout, openPreviewTo, wallLayout,
    position,
    scroll,
    pixelRatio, pixelSize, albumPreviewSize, imagePreviewSize,
    reset,
  }
})

/*
type CSSVariableName = `--${string}`;
const syncVar = (prop: ComputedRef<number | boolean>, varName: CSSVariableName, unit: string = '') => {
  watch(prop, (newVal) => {

    if (typeof newVal === 'boolean') {
      body.style.setProperty(varName, newVal ? '1' : '0')
    } else {
      body.style.setProperty(varName, `${newVal}${unit ?? ''}`)
    }
  }, { immediate: true })
}
*/
