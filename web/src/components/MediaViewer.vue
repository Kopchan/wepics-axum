<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { useDevicePixelRatio, useEventListener } from '@vueuse/core'
import { XIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { useRouterHandlerStore, useSettingsStore } from '@/stores'
import { urls } from '@/api'
import { useRouter, useRoute } from 'vue-router'
import { fetchWrapper, humanFileSize } from '@/helpers'
import type { Media } from '@/types'

// Parameters in the route
const {
  targetUser: userName,
  targetAlbum: albumHash,
  targetMedia: mediaHash,
  targetTrueAlbum: trueAlbumHash,
  mediaData: media,
  targetMediaType: type,
  openedPreviewSrc,
} = storeToRefs(useRouterHandlerStore())

// HTML elements and states
const imageRef = ref<HTMLImageElement>()
const videoPlayer = ref<HTMLVideoElement>()
const isLoading = ref(true)
const isScope = ref(false)
const isFill = ref(false)
const { pixelRatio } = useDevicePixelRatio()

// Determine which mode the browser is currently in
const fullscreenMedia = window.matchMedia('(display-mode: fullscreen)').matches
const wasFullscreenBeforeMount = !!document.fullscreenElement || fullscreenMedia
const isBrowserFullscreen = ref(wasFullscreenBeforeMount)

// Router and route
const router = useRouter()
const route = useRoute()

/** Action to close viewer/fullscreen without animation */
const closeAnimateless = async () => {
  // If in fullscreen and weren't before, exit fullscreen
  if (document.fullscreenElement && !wasFullscreenBeforeMount) {
    try { await document.exitFullscreen() }
    catch (e) { console.warn('Exit fullscreen error:', e) }
  }
  // Save how far we watched
  if (media.value)
    media.value.watchedTo = videoPlayer.value?.currentTime

  // Reset all data about the opened media
  media.value = {}

  // Navigate back if there is somewhere to go
  const hasPreviousRoute = window.history.state && window.history.state.back
  if (hasPreviousRoute)
    router.back()

  // Otherwise navigate via route
  else router.push({
    name: userName.value
      ? 'userAlbum'
      : albumHash.value === 'root'
        ? 'home'
        : 'openAlbum',
    query: route.query,
    params: {
      album: albumHash.value,
      user: userName.value,
    },
  })
}
/** Action to close viewer/fullscreen with an attempt to animate */
const close = async () => {
  closeAnimateless()
}

// Intercept Esc key as close
useEventListener(window, 'keydown', (event: KeyboardEvent) => {
  if (event.key === 'Escape' && !document.fullscreenElement)
    close()
})

/** When the image loads, remove the message */
const onImageLoaded = () =>
  isLoading.value = false

/** When the video loads, remove the message and seek to where we stopped (in session) */
const onVideoLoaded = () => {
  isLoading.value = false

  if (videoPlayer.value
    && media.value?.watchedTo
    && media.value.watchedTo > 10
  ) videoPlayer.value.currentTime = media.value.watchedTo
}


// Media container
const place = ref<HTMLElement>()

/** Toggle fullscreen */
const toggleBrowserFullscreen = async () => {
  try {
    if (!document.fullscreenElement)
      await place.value?.requestFullscreen()
    else
      await document.exitFullscreen()
  }
  catch (e) { console.warn('Fullscreen error:', e) }
}

// Track fullscreen state
useEventListener(document, 'fullscreenchange', () => {
  isBrowserFullscreen.value = !!document.fullscreenElement
})


let tapTimer: ReturnType<typeof setTimeout> | null = null
const DOUBLE_TAP_DELAY = 300

/** Handle taps for entering fullscreen */
const handleContentTap = () => {
  if (tapTimer) {
    // Second tap — cancel single action and enter fullscreen
    clearTimeout(tapTimer)
    tapTimer = null
    toggleBrowserFullscreen()
  } else {
    // First tap — defer single action
    tapTimer = setTimeout(() => {
      tapTimer = null
      if (type.value === 'i') isScope.value = !isScope.value
    }, DOUBLE_TAP_DELAY)
  }
}

// TODO: move to computed routeHandle parameters
const currentAlbumHash = ref(media.value?.album?.alias ?? media.value?.album?.hash ?? trueAlbumHash.value ?? albumHash.value)
//const currentMediaHash = ref(media.value?.hash ?? mediaHash.value

const { openPreviewTo } = storeToRefs(useSettingsStore())

onMounted(async () => {
  // If settings specify opening in fullscreen and the browser is not currently in it, do it immediately
  if (openPreviewTo.value === 'screen' && !isBrowserFullscreen.value)
    toggleBrowserFullscreen()

  if (!media.value?.sign && !media.value?.exp) {
    fetchWrapper.get<Media>(
      urls.mediaInfo(currentAlbumHash.value, mediaHash.value)
    ).then(data => {
      media.value = data
    })
  }

  // Handle image (not video) loading
  //if (imageRef.value) {
  //  // Wait until the browser fully downloads and decodes the image
  //  try { await imageRef.value.decode() }
  //  catch (e) { console.error("Img decode error", e) }
  //  // Hide the loading message
  //  finally { isLoading.value = false }
  //}
})

// Clear image data when leaving the route
onUnmounted(() => {
  media.value = {}
})

</script>

<template>
  <figure
    class="place"
    ref="place"
    @click="close()"
    :class="{'scoped': isScope, 'fill': isFill, 'fullscreen': isBrowserFullscreen}">
    <video class="content" v-if="type === 'v'"
      @click.stop="handleContentTap"
      @loadedmetadata="onVideoLoaded"
      ref="videoPlayer"
      controls
      alt=""
      loop
      autoplay
      :height="media?.height ? (media.height / pixelRatio) : undefined"
      :width=" media?.width  ? (media.width  / pixelRatio) : undefined"
      :src="urls.mediaOrig(currentAlbumHash, {...media, hash: mediaHash})"
      :poster="openedPreviewSrc ?? urls.mediaThumb(currentAlbumHash,  {...media, hash: mediaHash}, 'h', 1080)"
    />
    <img class="content" v-else
      @click.stop="handleContentTap"
      @load="onImageLoaded"
      ref="imageRef"
      alt=""
      :height="media?.height ? (media.height / pixelRatio) : undefined"
      :width=" media?.width  ? (media.width  / pixelRatio) : undefined"
      :src="urls.mediaOrig(currentAlbumHash, {...media, hash: mediaHash})"
      :style="{ backgroundImage: (isLoading && openedPreviewSrc) ? `url(${openedPreviewSrc})` : undefined, }"
    />
    <button class="btn close" @click.stop="close()">
      <XIcon :size="32"/>
    </button>
  </figure>
  <div class="message message--download" v-if="isLoading">
    <p>Loading...</p>
    <span v-if="media?.size && type !== 'v'">
      ({{ humanFileSize(media?.size) }})
    </span>
  </div>
</template>

<style lang="scss" scoped>
.place {
  z-index: 1000;
  display: flex;
  overflow: auto;
  position: fixed;
  backdrop-filter: blur(12px);
  background: #000;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  .content {
    transition: border-radius .5s;
    // FIXME: wide images are tapped top and bottom (instead of closing), no rounding
    margin: auto;
    object-fit: contain;
    filter: drop-shadow(0 0 calc(4px * var(--ext-gap)) black);
    // prevent selection/zoom on double tap on mobile
    user-select: none;
    -webkit-user-select: none;
    touch-action: manipulation;

    background-repeat: no-repeat;
    background-position: center;
    background-size: contain;

    contain-intrinsic-size: none;
    content-visibility: auto;
  }
  &:not(.scoped):not(.fill):not(.fullscreen) {
    background-color: var(--c-b0aa);
    .content {
      border-radius: calc(var(--radius) * var(--ext-gap));
      max-width:  calc(100% - var(--gap-doule) * var(--ext-gap));
      max-height: calc(100% - var(--gap-doule) * var(--ext-gap));
      object-fit: contain;
      height: auto;
      width: auto;
    }
  }
  &.fill {
    .content {
      width: 100%;
      object-fit: cover;
    }
  }
  &:not(.scoped):not(.fill).fullscreen {
    background: #000;
    .content {
      border-radius: 0;
      max-width: 100%;
      max-height: 100%;
      filter: none;
      object-fit: contain;
      height: auto;
      width: auto;
    }
  }
  &.scoped,
  &.fullscreen {
    .btn {
      display: none;
    }
  }
  .btn.close {
    position: fixed;
    right: 8px;
    top: calc(env(titlebar-area-height, 0px) + 8px);
    height: 64px;
    width: 64px;
    color: var(--white0);
    //transition: ;
    &:not(:hover) {
      filter: drop-shadow(0 0 3px black);
    }
  }
}

.message {
  width: 200px;
  z-index: 2000;
  background-color: var(--c-b2);
  border-radius: var(--border-r);
  text-align: center;
  padding: 10px 20px;
  display: flex;
  justify-content: center;
  align-items: center;
  &:has(> :nth-child(2)) {
    justify-content: space-between;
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
    span {
      font-size: 14px;
      color: var(--c-t4);
    }
  }
}
</style>
