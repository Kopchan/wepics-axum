<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { storeToRefs } from 'pinia'
import { vInfiniteScroll } from '@vueuse/components'
import OverlayPanel from 'primevue/overlaypanel'
import { SmilePlusIcon, DownloadIcon } from '@lucide/vue'

import { urls, type AlbumMediaRes, type MediaItem } from '@/api'
import { useRouterHandlerStore, useSettingsStore, useAuthStore, useServerSetupsStore, useIndexerStore } from '@/stores'
import { AuthPanel, AlbumEditPanel, ReactionPanel } from '@/components/panels'
import AlbumsLines from '@/components/AlbumsLines.vue'
import AlbumsSquares from '@/components/AlbumsSquares.vue'
import AgeRatingLabel  from '@/components/AgeRatingLabel.vue'
import { vIntersectVideo } from '@/directives'
import {
  fetchWrapper, sleep, debounceImmediate, toggleReaction,
  humanFileSize, humanDate, humanSI, humanDuration,
} from '@/helpers'
import type { Album, Media } from '@/types'
import { useMediaRetry } from '@/hooks'

// Parameters in the address bar
const routerHandler = useRouterHandlerStore()
const { openViewer } = routerHandler
const {
  limit, sort, mSortCombo, nested, types, isReverse, tags, mediaFilter,
  targetAlbum, albumData, randomSeed,
} = storeToRefs(routerHandler)

// Hook for media to retry loading on error
const { onErrorMediaLoad, resetMediaRetries } = useMediaRetry()

// Live indexing: update only the current album's wall
const indexer = useIndexerStore()
const wallHash = computed(() => albumData.value?.hash ?? null)

// Function to clear all media
const cleanUpWall = () => {
  //console.log('clean')
  wallGeneration++
  canLoadMore.value = false
  isLoading  .value = false
  images     .value = []
  retries = 0
  resetMediaRetries()
  currentPage = 1
  canLoadMore.value = true
}

// Watch parameters in the address bar, re-request media on change
watch(
  [targetAlbum, limit, sort, isReverse, nested, randomSeed, tags, types, mediaFilter],
  () => {
    //console.log(val1, val2)
    debounceImmediate(() => {
      //console.log('imgs', route, isLoading.value)
      cleanUpWall()
      loadMore()
    }, 500)()
  }
)

// Cosmetic parameters and preview URLs
const {
  size, orientation, wallLayout, albumsLayout, imagePreviewSize, isStrictSize,
} = storeToRefs(useSettingsStore())

/** Converting values for UI */
const mapMediaToUI = (item: MediaItem, fallbackAlbum: string): Media => {
  const albHash = item?.album?.alias ?? item?.album?.hash ?? fallbackAlbum
  const isLikeVideo = item?.type === 'video' || item?.type === 'animated'
  
  const origURL = urls.mediaOrig(albHash, item)
  const isHeavyVideo = (item.bitrate ?? 0) > 8_000_000 || (item.width ?? 0) > 1920 || (item.height ?? 0) > 1920

  return {
    ...item, // Copy all fields from API (MediaItem)
    ratio: item.width! / item.height!,
    thumbURL: urls.mediaThumb(albHash, item, orientation.value, imagePreviewSize.value),
    thumbSrcset: item.type === 'image' ? getThumbMultiURL(albHash, item) : undefined,
    transcURL: !isLikeVideo 
      ? undefined 
      : (isHeavyVideo || item?.type !== 'video')
        ? urls.mediaTranscode(albHash, item, orientation.value, imagePreviewSize.value)
        : origURL,
  }
}

// Paginated image request
let currentPage = 1
let retries = 0
let wallGeneration = 0
const isLoading   = ref(false)
const canLoadMore = ref(true)
const images      = ref<Media[]>([])
const loadMore = async () => {
  if (!canLoadMore.value || isLoading.value) return
  const requestedAlbum = targetAlbum.value
  const generation = wallGeneration
  isLoading.value = true

  await fetchWrapper.get<AlbumMediaRes>(
    urls.albumMedia(requestedAlbum, {
      page: currentPage,
      limit: limit.value,
      sort: [ mSortCombo.value ],
      type: types.value,
      tag: tags.value,
      filter: mediaFilter.value,
      nest: nested.value,
    })
  ).then((data) => {
    // Do not mix the response for a left album/old parameters into the wall
    if (generation !== wallGeneration || requestedAlbum !== targetAlbum.value) return
    //albumData.value.stats = nested.value ? data.total : null
    if (!canLoadMore.value) return
    canLoadMore.value = !(data.total < currentPage * limit.value)

    const newImages: Media[] = data.items.map(item => mapMediaToUI(item, requestedAlbum))

    // FIXME: Consumes performance like a monster, but needed for @yeger/vue-masonry-wall
    //images.value = images.value.concat(data.pictures)

    images.value.push(...newImages)

    currentPage++
    isLoading.value = false
  }).catch(async (error) => {
    if (generation !== wallGeneration || requestedAlbum !== targetAlbum.value) return
    isLoading.value = false
    switch (error.status) {
    case 500:
    case 504:
      retries++
      if (retries > 5) canLoadMore.value = false
      await sleep(1000)
      return
    case 429: // TODO: Show a notification about too frequent requests
      alert(error.message)
      return
    case 403: // TODO: Show the login window (with info about the blocked album)
    case 404: // TODO: Make a nice page
      canLoadMore.value = false
      alert(error.message || 'Not Found')
      return
    default:
      retries++
      if (retries > 5) canLoadMore.value = false
      await sleep(1000)
      return
    }
  })
}

// The first page loads immediately without waiting for the sentinel: the sentinel
// appears only together with the wall (see template), otherwise on an empty page
// it lands in the viewport and endlessly loads the following pages.
onMounted(loadMore)

/** Silent reload of already shown wall pages during indexing */
let isWallRefreshing = false
const refreshWall = async () => {
  if (isWallRefreshing || !wallHash.value) return
  const refreshAlbum = targetAlbum.value
  const generation = wallGeneration
  isWallRefreshing = true
  const pages = Math.max(1, currentPage - 1)
  const collected: Media[] = []
  let canMore = true
  try {
    for (let page = 1; page <= pages; page++) {
      const data = await fetchWrapper.get<AlbumMediaRes>(
        urls.albumMedia(refreshAlbum, {
          page,
          limit: limit.value,
          sort: [ mSortCombo.value ],
          type: types.value,
          tag: tags.value,
          filter: mediaFilter.value,
          nest: nested.value,
        })
      )
      if (generation !== wallGeneration || refreshAlbum !== targetAlbum.value) return
      collected.push(...data.items.map(item => mapMediaToUI(item, refreshAlbum)))
      canMore = !(data.total < page * limit.value)
      if (data.items.length === 0) break
    }
    if (generation !== wallGeneration || refreshAlbum !== targetAlbum.value) return
    images.value = collected
    currentPage = pages + 1
    canLoadMore.value = canMore
  } catch (error) {
    // A silent refresh should not break the already shown wall
    console.error('wall refresh failed', error)
  } finally {
    isWallRefreshing = false
  }
}

// Throttling: no more than once per 1.5 s, but guaranteed to catch up with the last event
let wallRefreshTimer: ReturnType<typeof setTimeout> | null = null
let wallRefreshPending = false
const scheduleWallRefresh = () => {
  if (wallRefreshTimer) {
    wallRefreshPending = true
    return
  }
  wallRefreshTimer = setTimeout(async () => {
    wallRefreshTimer = null
    if (!isLoading.value)
      await refreshWall()
    if (wallRefreshPending) {
      wallRefreshPending = false
      scheduleWallRefresh()
    }
  }, 1500)
}
watch(() => indexer.tickFor(wallHash.value), scheduleWallRefresh)

/** Download original by clicking a virtual link */
const downloadOriginal = async (media: Media) => {
  const albumHash = media.album?.alias ?? media.album?.hash ?? targetAlbum.value
  const url = urls.mediaOrig(albumHash, media)
  try {
    const response = await fetch(url, { cache: 'force-cache' })
    const blob = await response.blob()
    const link = document.createElement('a')
    const alias = media?.album?.hash ? media?.album?.alias : albumData.value?.alias
    link.href = URL.createObjectURL(blob)
    link.download = `wpx ${media?.name} [${alias ? alias +' ' : ''}${media?.hash}].${media?.ext}`
    document.body.appendChild(link)
    link.click()
    document.body.removeChild(link)
    URL.revokeObjectURL(link.href)
  } catch (error) {
    console.error('cannot download', error)
    window.location.href = url // fallback
  }
}

// Popups
const imageForReact   = ref()
const albumWhereReact = ref()
const editAlbum       = ref()
const authCard      = ref()
const reactionCard  = ref()
const editAlbumCard = ref()
const showAuthCard     = (e: Event) => authCard.value.toggle(e)
const showReactionCard = (e: Event, image: Media) => {
  imageForReact.value = image
  albumWhereReact.value = albumData.value?.hash ?? targetAlbum
  reactionCard.value.toggle(e)
}
const showAlbumEditCard = (e: Event, album: Album) => {
  editAlbum.value = album
  editAlbumCard.value.toggle(e)
}

// Current user
const { user } = storeToRefs(useAuthStore())

/** Toggle reaction on an image */
const toggleReactionWrap = (image: Media, reaction: string, e: Event) => {
  if (!user.value.token) {
    showAuthCard(e)
    return
  }
  toggleReaction(albumData.value?.hash ?? targetAlbum.value, image, reaction)
}

// Preset parameters
const serverSetups = useServerSetupsStore()
const { getRatingPreset } = serverSetups
const { allowedPreviewSizes } = storeToRefs(serverSetups)

/** Generate srcset links for several different resolutions */
const getThumbMultiURL = (
  albumHash: string,
  img: Media,
) => {
  const srcsetItems: string[] = []
  for (const allowSize of allowedPreviewSizes.value) {
    if (wallLayout.value === 'justified') {
      const urlH = urls.mediaThumb(albumHash, img, 'h', allowSize)
      srcsetItems.push(urlH +' '+ Math.round(allowSize * img.ratio!) +'w')
    }

    if (wallLayout.value === 'squares') {
      const urlQ = urls.mediaThumb(albumHash, img, 'q', allowSize)
      srcsetItems.push(urlQ +' ' + allowSize + 'w')
    }
    else {
      const urlW = urls.mediaThumb(albumHash, img, 'w', allowSize)
      srcsetItems.push(urlW + ' ' + allowSize + 'w')
    }
  }
  return srcsetItems.join(', ')
}

const mediaRefs = ref<Record<string, HTMLVideoElement | HTMLImageElement | null>>({})  // Ref variables for <img> and <video>

</script>

<template>
  <main class="page">
    <section class="albums" v-if="albumsLayout !== 'hide' && albumData?.children?.length">
      <AlbumsLines
        v-if="albumsLayout === 'lines'"
        :album="albumData"
        @edit-album="showAlbumEditCard"
      />
      <AlbumsSquares
        v-else-if="albumsLayout === 'grid'"
        :album="albumData"
      />
      <OverlayPanel ref="editAlbumCard" class="popup">
        <AlbumEditPanel v-model="editAlbum" :overlay="editAlbumCard"/>
      </OverlayPanel>
    </section>
    <section class="wall"
      :class="{'strict': isStrictSize}"
      :style="'--sizeSimple:'+ size">
      <div class="media"
        v-for="(img, index) in images"
        @click="openViewer(img, mediaRefs)"
        :class="getRatingPreset(img?.album?.ratingLevel ?? albumData?.ratingLevel, img?.ratingLevel)"
        :key="img.hash"
        :style="'--ratio:'+ img.ratio">
        <i/>
        <img
          v-if="img.type === 'image'"
          :src="img.thumbURL"
          :srcset="img?.thumbSrcset"
          alt=""
          loading="lazy"
          sizes="auto"
          :fetchpriority="index < 6 ? 'high' : undefined"
          :ref="(el) => { mediaRefs[img.hash] = el as HTMLImageElement | null }"
          @error="onErrorMediaLoad"
        />
        <video
          v-else
          :src="img.transcURL"
          :poster="img.thumbURL"
          loading="lazy"
          muted
          playsinline
          loop
          preload="none"
          v-intersect-video
          :ref="(el) => { mediaRefs[img.hash] = el as HTMLVideoElement | null }"
          @error="onErrorMediaLoad"
        />

        <div class="overlay">
          <div class="top-group">
            <span class="name">{{ img.name }}</span>
            <div class="badges">
              <span class="badge up">{{ img.ext }}</span>
              <span class="badge" :title="img.date">{{ humanDate(img.date!) }}</span>
              <span class="badge">{{ img.width }}×{{ img.height }}<template v-if="img?.framerate">/{{ Math.round(img.framerate) }}fps</template></span>
              <span class="badge" v-if="img.bitrate"  :title="img.bitrate .toLocaleString() + ' bit/sec'">{{ humanSI(img.bitrate) + 'bps' }}</span>
              <span class="badge" v-if="img.duration" :title="img.duration.toLocaleString() + ' seconds'">{{ humanDuration(img.duration)  }}</span>
              <RouterLink class="badge wide"
                v-if="img.album?.name
                  && !(img.album?.alias && img.album.alias === targetAlbum)
                  && !(img.album?.hash  && img.album.hash  === targetAlbum)"
                @click.stop
                :to="{
                  name: 'openAlbum',
                  params: { album: img.album?.alias ?? img.album?.hash },
                  query: $route.query
                }">
                {{ img.album.name }}
              </RouterLink>
            </div>
          </div>

          <div class="bottom-group">
            <div class="reactions-place">
              <button class="btn btn--reaction"
                v-if="user?.token"
                @click.stop="showReactionCard($event, img)">
                <SmilePlusIcon :size="20"/>
              </button>
              <div class="reactions">
                <template
                  v-for="(reactionParams, reaction) in img.reactions"
                  :key="reaction">
                  <div
                    v-if="reactionParams.count > 0"
                    class="reaction"
                    :class="{setted: reactionParams.isYouSet}"
                    @click.stop="toggleReactionWrap(img, reaction, $event)">
                    {{ reaction }}
                    {{ reactionParams.count }}
                  </div>
                </template>
              </div>
            </div>
            <button class="btn btn--download" @click.stop="downloadOriginal(img)">
              <span class="size">{{ humanFileSize(img.size ?? 0) }}</span>
              <DownloadIcon :size="20"/>
            </button>
          </div>
        </div>

        <AgeRatingLabel class="rating"
          :level="img?.ratingLevel ?? img?.album?.ratingLevel"
          v-if="img?.ratingLevel ?? img?.album?.ratingLevel ?? albumData?.ratingLevel"
        />
      </div>
    </section>

    <div class="message message--download"
      v-if="isLoading">
      <p>Loading...</p>
    </div>
    <div class="message message--end"
      v-else-if="!isLoading && !canLoadMore && images.length">
      <p>End</p>
    </div>
    <div class="inf-handler-position" v-if="canLoadMore && !isLoading">
      <!--
        // FIXME: If the user scrolls instantly to the very bottom and the screen height is less
                  3000px, then it will load only when they scroll to the very end
      -->
      <div style="height: 1px" v-infinite-scroll="[loadMore, {interval: 500}]"/>
      <div style="min-height: 0; height: 3000px;"/>
      <div style="height: 1px" v-infinite-scroll="[loadMore, {interval: 500}]"/>
    </div>
    <OverlayPanel ref="authCard" class="popup popup--fixed">
      <AuthPanel/>
    </OverlayPanel>
    <OverlayPanel ref="reactionCard" class="popup popup--nopad">
      <ReactionPanel :album-hash="albumWhereReact" :image="imageForReact"/>
    </OverlayPanel>
  </main>
</template>

<style lang="scss" scoped>
.page {
  padding: calc(var(--gap) * var(--ext-gap));
  padding-top: calc(var(--header-height) + 1px);
  padding-bottom: var(--gap);
  overflow-x: hidden;
  transition: 0.1s, opacity .2s;
  position: relative;
  //min-height: calc(100vh - var(--header-height) - var(--gap) - 1px);
  overflow: hidden;
  min-height: 100vh;
}


:root:has(.sidebar.opened.pinned) .page {
  padding-left: calc(var(--sidebar-width));
}

.inf-handler-position {
  position: absolute;
  bottom: 0;
  height: 100%;
  display: flex;
  flex-direction: column-reverse;
}

.albums {
  padding-bottom: var(--gap-doule);
}

.wall {
  gap: var(--gap);
  position: relative;
  z-index: 1;
  // Aspect-safe grid
  display: grid;
  place-content: center;
  grid-template-columns: repeat(auto-fill, minmax(min(var(--size), 100%), 1fr));
  //align-items: start;
  &.strict {
    grid-template-columns: repeat(auto-fill,  min(var(--size), 100%));
  }
  .media {
    aspect-ratio: var(--ratio);
    // Aspect-safe grid END
    position: relative;
    img,
    video {
      position: absolute;
      top: 0;
      width:  100%;
      height: 100%;
      //object-fit: cover;
      vertical-align: bottom;
      border-radius: var(--radius);
    }
    //@supports (contain-intrinsic-size: auto none) {
    //  // Do not render cards outside the viewport
    //  content-visibility: auto;
    //  contain-intrinsic-size: auto none;
    //}
    &:hover {
      .btn--reaction {
        max-width: 32px !important;
        opacity: 1 !important;
      }
      .btn--download {
        max-width: 48px !important;
        opacity: 1 !important;
      }
      .overlay {
        --opacity: 1;
        border: 1px solid var(--c-t0a);
      }
    }
    .overlay {
      z-index: 20;
      border-radius: var(--radius);
      display: flex;
      transition: opacity .2s, --opacity .2s, border .2s;
      position: absolute;
      --opacity: 0;
      bottom: 0;
      right: 0;
      left: 0;
      top: 0;
      border: 1px solid transparent;
      padding: calc(var(--radius) / 4 + 6px);
      flex-direction: column;
      justify-content: space-between;
      .top-group {
        transition: opacity .2s;
        opacity: var(--opacity);
        display: flex;
        //justify-content: end;
        flex-wrap: wrap;
        justify-content: space-between;
        .name {
          justify-self: flex-start;
          text-overflow: ellipsis;
          white-space: nowrap;
          overflow: hidden;
          color: #fff;
          filter:
            drop-shadow(0 0 10px #000)
            drop-shadow(0 0 3px #000);
        }
        .badges {
          display: flex;
          //gap: 6px;
          align-items: flex-start;
          flex-wrap: wrap;
          filter:
            drop-shadow(0 0 5px #000d)
            drop-shadow(0 0 2px #000);
        }
        .badge {
          flex-grow: 0;
          font-size: 10px;
          padding: 2px 4px;
          //background-color: #fffa;
          //border-radius: var(--border-r);
          //color: #000;
          color: #fff;
          font-weight: 200;
          display: flex;
          justify-items: center;
          align-items: center;
          //mix-blend-mode: exclusion;
        }
        .up {
          text-transform: uppercase;
        }
        .wide {
          padding: 2px 8px;
        }
      }
      .bottom-group {
        display: flex;
        align-items: flex-end;
        gap: 6px;
        height: calc(100% - 32px);
        input[type='checkbox'] {
          position: absolute;
          z-index: -1;
          opacity: 0;
        }
        .reactions-place {
          display: flex;
          flex-wrap: wrap;
          gap: 4px;
          align-items: center;
          .btn--reaction {
            transition: max-width .2s, opacity .2s, background 0s, color 0s, filter 0s;
            backdrop-filter: none;
            max-width: 0;
            opacity: 0;
            width: 32px;
            height: 32px;
            padding: 0;
            color: #fff;
            filter:
              drop-shadow(0 0 10px #000)
              drop-shadow(0 0 3px #000);
            &:hover,
            &:active {
              transition: max-width .2s, opacity .2s, background, .2s, color .2s, filter 0s;
              background-color: var(--c-b0a);
              color: var(--c-t0);
              backdrop-filter: blur(var(--div-blur));
              filter: none;
              &:active {
                background-color: var(--c-b0);
              }
            }
          }
          .reactions {
            //transition: opacity .2s;
            display: flex;
            flex-wrap: wrap-reverse;
            gap: 6px;
            z-index: 1;
            .reaction {
              background-color: var(--c-b0a);
              backdrop-filter: blur(var(--div-blur));
              height: 24px;
              cursor: pointer;
              padding: 2px 8px;
              border-radius: 24px;
              &.setted {
                background-color: var(--c-t0);
                color: var(--c-b0);
              }
            }
          }
        }
        .btn--download {
          max-width: 0;
          opacity: var(--opacity);
          transition: max-width .2s, opacity .2s, background 0s, color 0s, filter 0s;
          margin-left: auto;
          font-size: 14px;
          backdrop-filter: none;
          gap: 6px;
          color: #fff;
          filter:
            drop-shadow(0 0 10px #000)
            drop-shadow(0 0 3px #000);
          .size {
            color: transparent;
            max-width: 0;
            opacity: 0;
            flex-grow: 0;
            overflow: hidden;
            text-wrap: nowrap;
          }
          &:hover,
          &:active {
            max-width: 100px !important;
            transition: max-width .2s, opacity .2s, background .2s, color .2s, filter 0s;
            background-color: var(--c-b0a);
            backdrop-filter: blur(var(--div-blur));
            color: var(--c-t0);
            filter: unset;
            &:active {
              background-color: var(--c-b0);
            }
            .size {
              transition: max-width .5s, color .5s;
              color: var(--c-t0);
              max-width: 150px;
              opacity: unset;
            }
          }
        }
      }
    }
    .rating {
      position: absolute;
      backdrop-filter: var(--censure-filter-medium);
      border-radius: var(--radius);
      position: absolute;
      bottom: 0;
      right: 0;
      left: 0;
      top: 0;
      justify-content: center;
      align-items: center;
      //display: flex;
      display: none;
      pointer-events: none;
      > * {
        pointer-events: unset;
      }
    }
    &.blur {
      .rating {
        display: flex;
      }
      &:active .rating {
        opacity: 0;
        transition: opacity .5s ease-in;
      }
    }
    &.hide {
      display: none;
    }
  }
}

// Justified grid
:global(body.justified .wall) {
  display: flex;
  flex-wrap: wrap;
}
:global(body.justified .wall:after) {
  content: '';
  flex-grow: 1e4;
  //min-width: 20%;
}
:global(body.justified .wall .media) {
  aspect-ratio: unset;
  width:     calc(var(--ratio) * var(--size));
  flex-grow: calc(var(--ratio) * var(--sizeSimple));
}
:global(body.justified .wall .media i) {
  display: block;
  padding-bottom: calc(1 / var(--ratio) * 100%)
}

// Masonry grid
@supports (grid-template-rows: masonry) {
  :global(body.masonry .wall) {
    grid-template-rows: masonry;
  }
}
@supports (display: grid-lanes) {
  :global(body.masonry .wall) {
    display: grid-lanes;
  }
}

// Crop-to-square grid
:global(body.squares .wall .media) {
  aspect-ratio: 1;
}
:global(body.squares .wall .media) {
  object-fit: cover;
}

// Ambient/Border cards
:global(body.ambient .media:hover img),
:global(body.ambient .media:hover video) {
  filter: url(#ambient-light);
  z-index: -1;
}
:global(body.ambient .media:hover .overlay) {
  border: 1px solid transparent !important;
}

.message {
  margin: 0 auto;
  width: 150px;
  z-index: 100;
  background-color: var(--c-b2);
  border-radius: var(--border-r);
  text-align: center;
  p {
    padding: 10px 0;
  }
  &--download {
    position: fixed;
    bottom: 32px;
    background-color: var(--c-b2a);
    backdrop-filter: blur(var(--div-blur));
    bottom: 16px;
    left: 0;
    right: 0;
    margin: 0 auto;
  }
  &--end {
    margin: 20px auto;
    background-color: var(--c-b2);
  }
}
</style>
