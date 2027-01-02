<script setup lang="ts">
import { ref, toRefs } from 'vue'
import { storeToRefs } from 'pinia'
import {
  FoldersIcon, ArrowRightIcon, ChevronDownIcon, SaveIcon, PenIcon, EyeIcon,
  EyeOffIcon, VideoIcon, ImageIcon, Music2Icon, Hourglass,
} from '@lucide/vue'

import { urls, type AlbumChildrenRes } from '@/api'
import {
  fetchWrapper, humanDate, humanCount, humanFileSize,
  humanSI, humanDuration,
  getSortCombo,
} from '@/helpers'
import { useRouterHandlerStore, useSettingsStore, useServerSetupsStore, useAuthStore } from '@/stores'
import AlbumsLines from '@/components/AlbumsLines.vue'
import AgeRatingLabel from './AgeRatingLabel.vue'
import { vIntersectVideo } from '@/directives'
import type { Album } from '@/types'
import { useMediaRetry } from '@/hooks'
import AlbumsSquares from './AlbumsSquares.vue'

// Component parameters
const props = defineProps<{
  album: Partial<Album>
  loading?: boolean
}>()

// Component parameters to variables
const { album } = toRefs(props)

// Emit event
const emit = defineEmits(['edit-album'])

// Data about current user
const { user } = storeToRefs(useAuthStore())

// Parameters in the link
const routerHandler = useRouterHandlerStore()
const { openViewer } = routerHandler
const {
  limit, sort, aSortCombo, mSortCombo, tags, nested, sortAlbums, types, disrespect,
} = storeToRefs(routerHandler)

// Cosmetic parameters
const { albumPreviewSize } = storeToRefs(useSettingsStore())

// Preset parameters
const { getRatingPreset } = useServerSetupsStore()

// Hook for media to retry loading on error
const { onErrorMediaLoad } = useMediaRetry()

// Handle expanding a child
const handleChildExpand = async (child: Album) => {
  child.vueExpanded = !child?.vueExpanded
  if (child.vueExpanded) {
    child.vueLoading = true
    await fetchWrapper.get<AlbumChildrenRes>(
      urls.albumChildren(child.hash, {
        page: undefined,
        alimit: ['*','*'],
        mlimit: [limit.value, 4],
        asort: [ disrespect.value ? undefined : getSortCombo('order'), aSortCombo.value ],
        msort: [                                                       mSortCombo.value ],
        mtype: types.value,
        mtag: tags.value,
        mnest: [nested?.value, true],
      }),
    ).then(data => {
      child.vueLoading = false
      child.children = data.items as Album[]
      child.contentSortField = sortAlbums.value === 'content' ? sort.value : undefined
    }).catch(err => {
      child.vueLoading = false
      child.vueLoadErr = err
      console.error(err)
    })
  }
}

/** Format badge with info about the last sorted media inside the album */
const formatContentSort = (value: string | number) => {
  switch (album.value?.contentSortField) {
  case 'date':      return humanDate(value)
  case 'size':      return humanFileSize(Number(value))
  case 'duration':  return humanDuration(Number(value) / 1000)
  case 'bitrate':   return humanSI(Math.floor(Number(value))) + 'bps'
  case 'framerate': return Math.floor(Number(value)) + ' fps'
  default:          return value
  }
}

const mediaRefs = ref<Record<string, HTMLVideoElement | HTMLImageElement | null>>({})

</script>

<template>
  <div class="lines">
    <div class="line"
      v-for="(child, index) in album?.children"
      :key="index"
      :class="{expanded: child?.vueExpanded}">
      <RouterLink class="hidden-link"
        :aria-label="`Open album ${child.name}`"
        :to="{
          name: 'openAlbum',
          params: { album: child?.alias ?? child.hash },
          query: $route.query
        }"
      />

      <div class="title">
        <div class="left">
          <div v-if="child.orderLevel" class="level">
            <p>{{ child.orderLevel }}</p>
          </div>
          <div v-if="child.access != null" class="visibility" :title="child.hidden ? 'Hidden from lists' : child.access">
            <EyeIcon :size="24" v-if="child.access === 'public' && !child.hidden"/>
            <EyeOffIcon :size="24" v-else/>
          </div>
          <p class="name">{{ child.name }}</p>
          <button v-if="user.isAdmin"
            class="btn btn--circle edit-btn interactive"
            title="Edit this album"
            @click.stop="emit('edit-album', $event, child)">
            <PenIcon :size="20"/>
          </button>
        </div>
        <div class="right">
          <div class="inline" v-if="child?.contentSort">
            <span class="badge" :title="String(child.contentSort)">
              {{ formatContentSort(child.contentSort) }}
            </span>
          </div>
          <AgeRatingLabel class="inline"
            :level="child?.ratingLevel"
            v-if="child?.ratingLevel"
          />
          <div class="inline" v-if="child?.stats?.direct?.audiosCount">
            <Music2Icon :size="18"/>
            <span>{{ humanCount(child.stats.direct.audiosCount) }}</span>
          </div>
          <div class="inline" v-if="child?.stats?.direct?.videosCount">
            <VideoIcon :size="18"/>
            <span>{{ humanCount(child.stats.direct.videosCount) }}</span>
          </div>
          <div class="inline" v-if="child?.stats?.direct?.imagesCount">
            <ImageIcon :size="18"/>
            <span>{{ humanCount(child.stats.direct.imagesCount) }}</span>
          </div>
          <div class="inline" v-if="child?.stats?.direct?.albumsCount">
            <FoldersIcon :size="18"/>
            <span>{{ humanCount(child.stats.direct.albumsCount) }}</span>
          </div>
          <div class="inline" v-if="child?.stats?.direct?.duration">
            <Hourglass :size="18"/>
            <span>{{ humanDuration(child.stats.direct.duration) }}</span>
          </div>
          <div class="inline" v-if="child?.stats?.direct?.size">
            <SaveIcon :size="18"/>
            <span>{{ humanFileSize(child.stats.direct.size) }}</span>
          </div>

          <button class="btn btn--quad expand-btn interactive"
            v-if="child?.stats?.direct?.albumsCount || child?.stats?.direct?.mediasCount || !child?.indexedAt"
            :title="`${child.vueExpanded ? 'Collapse' : 'Expand'} album items`"
            :class="{'btn--inverse': child.vueExpanded}"
            @click.stop="handleChildExpand(child)">
            <ChevronDownIcon :size="24"/>
          </button>
        </div>
      </div>

      <AlbumsLines class="internal interactive"
        :album="child"
        v-if="child?.vueExpanded && child?.stats?.direct?.albumsCount"
        @edit-album="(event: Event, album: Album) => emit('edit-album', event, album)"
      />

      <div class="loading" v-if="child?.vueLoading">
        <p class="text">Loading...</p>
      </div>

      <div class="previews" v-if="child?.media?.length || (child?.children?.length && !child.vueExpanded)">
        <template v-if="child?.children?.length && !child.vueExpanded">
          <AlbumsSquares
            :album="child"
            class="interactive"
          />
          <div class="gapper interactive"/>
          <div class="gapper interactive"/>
        </template>
        <template v-for="(img, key) in child.media" :key="key">
          <div class="img-wrapper interactive"
            :class="getRatingPreset(img?.album?.ratingLevel ?? child?.ratingLevel, img?.ratingLevel)"
            @click.stop="() => {
              img.album ??= child
              openViewer(img, mediaRefs)
            }">
            <img
              :src="urls.mediaThumb(img?.album?.alias ?? img?.album?.hash ?? child.hash, img, 'h', albumPreviewSize)"
              :width="img.width"
              :height="img.height"
              :alt="img.name"
              loading="lazy"
              :ref="(el) => {
                if (img?.type !== 'video' && img?.type !== 'animated')
                  mediaRefs[img.hash] = el as HTMLImageElement
              }"
              @error="onErrorMediaLoad"
            />
            <video v-if="img?.type === 'video' || img?.type === 'animated'"
              :src="urls.mediaTranscode(img?.album?.alias ?? img?.album?.hash ?? child.hash, img, 'h', albumPreviewSize)"
              loading="lazy"
              muted
              playsinline
              loop
              preload="none"
              v-intersect-video
              :ref="(el) => { mediaRefs[img.hash] = el as HTMLVideoElement }"
              @error="onErrorMediaLoad"
            />
            <div class="overlay">
              <div class="top"/>
              <div class="center">
                <AgeRatingLabel class="rating"
                  :level="img?.ratingLevel"
                  v-if="img?.ratingLevel"
                />
              </div>
              <div class="bottom"/>
            </div>
          </div>

          <div class="gapper interactive"/>
        </template>

        <RouterLink class="more"
          v-if="(child?.stats?.direct?.mediasCount ?? 0) > (child?.media?.length ?? 0)"
          :to="{
            name: 'openAlbum',
            params: { album: child?.alias ?? child.hash },
            query: $route.query
          }">
          <p>Explore {{ (child?.stats?.direct?.mediasCount ?? 0) - (child?.media?.length ?? 0) }} remaining images</p>
          <ArrowRightIcon/>
        </RouterLink>
      </div>

      <div class="messages" v-else-if="!child.vueExpanded">
        <span class="text" v-if="!child?.stats?.direct?.albumsCount && !child?.stats?.direct?.mediasCount && child.indexedAt">
          Empty as of {{ child.indexedAt }}
        </span>
        <span class="text" v-if="!child.indexedAt">
          Not indexed, maybe has media
        </span>
        <span class="text" v-if="!child?.stats?.direct?.mediasCount && child?.stats?.direct?.albumsCount && !child.vueExpanded">
          Open or expand to see sub-albums
        </span>
      </div>
    </div>
  </div>
</template>

<style lang="scss" scoped>
.lines {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--line-width)), 1fr));
  gap: var(--gap);
  width: 100%;
  .hidden-link {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 3;
  }
}
.line {
  max-width: 100%;
  background-color: var(--c-b2a);
  border-radius: var(--radius);
  text-decoration: none;
  cursor: pointer;
  position: relative;
  z-index: 2;
  &.expanded {
    grid-column: 1 / -1;
  }
  .title {
    display: flex;
    min-height: 40px;
    gap: 10px;
    padding: var(--gap-half);
    padding-bottom: 0;
    align-items: center;
    justify-content: space-between;
    position: relative;
    z-index: 6;
    pointer-events: none;
    .left {
      min-width: 0;
      display: flex;
      align-items: center;
    }
    .level {
      color: var(--c-t7);
      max-height: 24px;
      min-width: 24px;
      margin: 8px;
      margin-right: 0;
      height: 32px;
      font-size: 12px;
      font-weight: bold;
      border: 2px solid var(--c-t7);
      border-radius: 50%;
      display: flex;
      justify-content: center;
      align-items: center;
    }
    .visibility {
      margin: 8px;
      margin-right: 0;
      color: var(--c-t7);
      display: flex;
      justify-content: center;
      align-items: center;
    }
    .edit-btn {
      color: var(--c-t7);
      margin: 0 2px;
      &:hover {
        color: var(--c-t0);
      }
    }
    .name {
      color: var(--c-t0);
      font-size: 24px;
      padding: 0;
      min-width:0;
      margin: 0;
      //align-self: flex-start;
      font-weight: 200;
      padding-left: 10px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .right {
      display: flex;
      gap: 10px;
      align-content: center;
      .inline:last-child {
        margin-right: 10px;
      }
    }
    .rating {
      z-index: 11;
    }
    .inline {
      display: flex;
      justify-items: center;
      align-items: center;
      gap: 2px;
      text-align: center;
      color: var(--c-t2a);
    }
    .btn {
      height: 40px;
      width: 40px;
      z-index: 10;
      &.btn--inverse > * {
        rotate: 180deg;
      }
    }
  }
  &:hover:not(:has(.interactive:hover)) {
    background-color: var(--c-b4a);
  }
  &:active:not(:has(.interactive:hover)) {
    background-color: var(--c-b4);
  }
  .internal {
    padding: var(--gap-half);
    width: unset;
    position: relative;
    z-index: 4;
  }
  .loading {
    height: 40px;
    text-align: center;
    position: absolute;
    top: var(--gap-half);
    left: 0;
    right: 0;
    padding: calc(var(--gap-half) + 10px);
  }
  .previews {
    cursor: default;
    display: flex;
    overflow-x: auto;
    justify-items: center;
    align-items: center;
    pointer-events: none;
    overflow-y: hidden;
    box-sizing: content-box;
    //gap:     var(--gap-half);
    padding: var(--gap-half);
    height:  var(--size-half);
    margin-top: calc(-40px - var(--gap-half));
    padding-top: calc(40px + var(--gap-half) * 2);
    border-radius: var(--radius);
    position: relative;
    z-index: 5;
    .gapper {
      pointer-events: auto;
      min-width: var(--gap-half);
      height: 100%;
      position: relative;
      z-index: 6;
    }
    /* If all .child except the last one are hidden, hide the parent */
    .img-wrapper {
      pointer-events: auto;
      height: 100%;
      width: auto;
      position: relative;
      &.blur .overlay {
        backdrop-filter: var(--censure-filter-medium);
        .rating {
          display: unset;
        }
        &:active {
          backdrop-filter: unset;
          .rating {
            display: none;
          }
        }
      }
      &.hide {
        display: none;
      }
      &:hover {
        .overlay {
          border: 1px solid var(--c-t0a);
        }
      }
      .overlay {
        position: absolute;
        content: '';
        top: 0;
        left: 0;
        right: 0;
        bottom: 0;
        display: flex;
        justify-content: space-between;
        flex-direction: column;
        overflow: hidden;
        border-radius: var(--radius-half);
        z-index: 20;
        border: 1px solid transparent;
        .center {
          display: flex;
          justify-content: center;
        }
      }
      .rating {
        display: none;
      }
    }
    img {
      height: 100%;
      width: auto;
      object-fit: cover;
      border-radius: var(--radius-half);
      position: relative;
      z-index: 1;
    }
    video {
      left: 0;
      top: 0;
      height: 100%;
      width: 100%;
      object-fit: cover;
      border-radius: var(--radius-half);
      position: absolute;
      z-index: 2;
    }
    .more {
      border-radius: var(--radius-half);
      height: 100%;
      aspect-ratio: 1;
      display: flex;
      justify-content: center;
      flex-direction: column;
      align-items: center;
      text-decoration: none;
      color: var(--c-t0);
      background: var(--c-b2a);
      &:hover {
        background: var(--c-b2);
      }
      &:active {
        background: var(--c-b4a);
      }
    }
  }
  .messages {
    padding: calc(var(--gap-half) + 10px);
    .text {
      color: var(--c-t2a);
      //justify-self: end;
      //align-self: last baseline;
    }
  }
}
.badge {
  flex-grow: 0;
  font-size: 10px;
  max-width: 100px;
  overflow: hidden;
  text-overflow: ellipsis;
  padding: 2px 4px;
  background-color: #fffa;
  border-radius: var(--border-r);
  color: #000;
  display: flex;
  justify-items: center;
  align-items: center;
}

:deep(.grid) {
  display: flex;
  height: 100%;
  gap: var(--gap-half);
  .square {
    border-radius: min(var(--radius), max(6px, calc(var(--radius) - var(--gap-half))));
    .previews {
      border-radius: var(--radius-half);
      padding: var(--gap-half);
      img {
        border-radius: min(var(--radius), max(6px, calc(var(--radius) - var(--gap))));
      }
    }
    &:active .blur {
      filter: var(--censure-filter-small);
    }
  }
}

// Ambient highlight
:global(body.ambient .img-wrapper:hover) {
  filter: url(#ambient-light);
  z-index: -1;
}
:global(body.ambient .img-wrapper:hover .overlay) {
  border: 1px solid transparent !important;
}
:global(body.ambient .albums .line:hover:not(:has(.interactive:hover))) {
  filter: url(#ambient-light);
  z-index: 1;
}

.interactive {
  pointer-events: auto;
}
</style>
