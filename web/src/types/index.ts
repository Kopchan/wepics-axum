import type { AlbumItem, MediaItem, MediaSortValue, RatingItem, RatingPreset } from '@/api'
import type { Component } from 'vue'

export interface Navigator {
  readonly standalone?: boolean;
  readonly connection?: {
    readonly saveData?: boolean
    readonly effectiveType?: 'slow-2g' | '2g' | '3g' | '4g'
  }
}

// Item for BtnRadios/SelectorRadios/SelectorRadios2
export interface SelectorOption {
  name?: string
  value?: unknown
  icon?: Component
  color?: string
  disabled?: boolean
}

export interface Album extends AlbumItem {
  children?: Album[]
  media?: Media[]
  contentSortField?: MediaSortValue
  vueExpanded?: boolean
  vueLoading?: boolean
  vueLoadErr?: unknown
}

export interface Media extends MediaItem {
  album?: Album
  watchedTo?: number
  thumbURL?: string
  thumbSrcset?: string
  transcURL?: string
}

export interface Rating extends RatingItem {
  globalPreset?: RatingPreset
  devicePreset?: RatingPreset
  settedPreset?: RatingPreset | 'inherit'
}