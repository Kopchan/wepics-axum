/** Basic media-filter limits shared by the URL state and the panel UI. */
export const FILTER_LIMITS = {
  sizeMb: 2048,
  megapixels: 100,
  pixels: 10000,
  ratio: 8,
} as const

export interface RatioBadgeParts {
  /** Outside marker on the left: approximate or unbounded numerator. */
  prefix?: string
  numerator: string
  denominator: string
  /** Outside marker on the right: approximate or unbounded denominator. */
  suffix?: string
}

export interface RatioPresetOption {
  value: string
  name: string
  /** Backend filter term; custom ranges are built by the panel. */
  term?: string
  /** Right-aligned ratio badge markup. */
  badge?: RatioBadgeParts
}

/**
 * Ratio presets expressed in the backend's Danbooru-style filter syntax.
 * Ratios are `width / height`, rounded to two decimals by the API.
 */
export const RATIO_PRESETS: readonly RatioPresetOption[] = [
  { value: 'any',         name: 'Any ratio' },
  { value: 'custom',      name: 'Custom range' },
  { value: 'proportions', name: 'Custom proportions' },
  { value: 'portrait',    name: 'Portrait',                  term: 'ratio:=<3:4',      badge: {              numerator: '3',  denominator: '4', suffix: '+' } },
  { value: 'tall',        name: 'Tall strict',               term: 'ratio:9:16',       badge: {              numerator: '9',  denominator: '16' } },
  { value: 'tall+',       name: 'Tall or taller',            term: 'ratio:=<9:16',     badge: {              numerator: '9',  denominator: '16', suffix: '+' } },
  { value: 'mobile',      name: 'Mobile',                    term: 'ratio:=<9:20',     badge: { prefix: '+', numerator: '20', denominator: '9' } },
  { value: 'square',      name: 'Square',                    term: 'ratio:1:1',        badge: {              numerator: '1',  denominator: '1' } },
  { value: 'squarenear',  name: 'Square near',               term: 'ratio:0.95..1.05', badge: { prefix: '~', numerator: '1',  denominator: '1', suffix: '~' } },
  { value: 'landscape',   name: 'Landscape',                 term: 'ratio:=>4:3',      badge: { prefix: '+', numerator: '4',  denominator: '3' } },
  { value: 'wide',        name: 'Wide strict',               term: 'ratio:16:9',       badge: {              numerator: '16', denominator: '9' } },
  { value: 'wide+',       name: 'Wide or wider',             term: 'ratio:=>16:9',     badge: { prefix: '+', numerator: '16', denominator: '9' } },
  { value: 'ultra',       name: 'UltraWide',                 term: 'ratio:21:9',       badge: {              numerator: '21', denominator: '9' } },
  { value: 'ultra+',      name: 'UltraWide or wider',        term: 'ratio:=>21:9',     badge: { prefix: '+', numerator: '21', denominator: '9' } },
  { value: 'super',       name: 'Super UltraWide',           term: 'ratio:32:9',       badge: {              numerator: '32', denominator: '9' } },
  { value: 'super+',      name: 'Super UltraWide or wider',  term: 'ratio:=>32:9',     badge: { prefix: '+', numerator: '32', denominator: '9' } },
]

export interface ResolutionPresetOption {
  value: string
  name: string
  badge?: string
  width?: number
  height?: number
}

/** Orientation-independent resolution presets. */
export const RESOLUTION_PRESETS: readonly ResolutionPresetOption[] = [
  { value: 'any',          name: 'Any' },
  { value: 'custom-sides', name: 'Custom by axes' },
  { value: 'custom-axes',  name: 'Custom orientation-free' },
  { value: 'HD',    name: 'High Definition',      badge: 'HD',    width: 1280, height: 720 },
  { value: 'FHD',   name: 'Full HD',              badge: 'FHD',   width: 1920, height: 1080 },
  { value: 'QHD',   name: 'Quad HD',              badge: 'QHD',   width: 2560, height: 1440 },
  { value: '4K',    name: '4K Ultra HD',          badge: '4K',    width: 3840, height: 2160 },
  { value: '8K',    name: '8K Ultra HD',          badge: '8K',    width: 7680, height: 4320 },
  { value: 'UWFHD', name: 'UltraWide Full HD',    badge: 'UWFHD', width: 2560, height: 1080 },
  { value: 'UWQHD', name: 'UltraWide Quad HD',    badge: 'UWQHD', width: 3440, height: 1440 },
  { value: 'UW5K',  name: 'UltraWide Ultra HD',   badge: 'UWUHD', width: 5120, height: 2160 },
  { value: 'DFHD',  name: 'Dual Full HD',         badge: 'DFHD',  width: 3840, height: 1080 },
  { value: 'DQHD',  name: 'Dual Quad HD',         badge: 'DQHD',  width: 5120, height: 1440 },
  { value: 'DUHD',  name: 'Dual Ultra HD',        badge: 'DUHD',  width: 7680, height: 2160 },
]
