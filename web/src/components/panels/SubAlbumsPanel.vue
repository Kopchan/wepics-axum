<script setup lang="ts">
import { toRefs, ref } from 'vue'
import { storeToRefs } from 'pinia'

import { fetchWrapper } from '@/helpers'
import { useRouterHandlerStore } from '@/stores'
import { urls, type AlbumChildrenRes } from '@/api'
import type { Album } from '@/types'
import { OverlayPanel } from 'primevue'

// Data given to the component
const props = defineProps<{
  hash?: string | null
  selectedAlbumHash?: string | null
  overlay?: InstanceType<typeof OverlayPanel> | null
}>()
// Hash of the clicked album
const { hash, overlay } = toRefs(props)

// Data for the current open album
const { targetAlbum, albumData } = storeToRefs(useRouterHandlerStore())

// FIXME: nextName prop does not exist, it is initially always undefined
const nextName = ref<string | number | undefined>(undefined)
const subAlbumData = ref<Partial<Album>>({}) // Data for the clicked album
const isErrored = ref(false)  // "Error occurred" status
const isLoading = ref(true)  // "Loading" status
if (hash.value === targetAlbum.value
 || hash.value === albumData.value?.hash) { // FIXME: check that it is empty
  // If the clicked album = current album, data already exists
  isLoading.value = false
  subAlbumData.value = albumData.value
}
else fetchWrapper.get<AlbumChildrenRes>(urls.albumChildren(hash.value as string))
  // Otherwise load by hash
  .then(data => {
    isLoading.value = false
    subAlbumData.value.children = data?.items
  }).catch(() => {
    isLoading.value = false
    isErrored.value = true
  })
</script>

<template>
  <div class="outer">
    <template v-if="subAlbumData?.children">
      <RouterLink
        v-for="(child, index) in subAlbumData?.children"
        :key="index"
        class="btn"
        :class="{'btn--inverse': selectedAlbumHash == child.hash}"
        @click="() => { overlay?.hide(); nextName = index } "
        :disabled="nextName == index"
        :to="{
          name: 'openAlbum',
          params: { album: child.alias ?? child.hash },
          query: $route.query
        }">
        {{ child.name }}
      </RouterLink>
    </template>
    <template v-else>
      <p v-if="isLoading">Loading...</p>
      <p v-else-if="isErrored">Error download</p>
      <p v-else-if="!subAlbumData?.children">No childs</p>
    </template>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  min-width: 100px;
  display: flex;
  flex-direction: column;
}
.btn {
  justify-content: start;
  &:not(.btn--inverse):hover {
    background-color: var(--c-b0a);
  }
  &:not(.btn--inverse):active {
    background-color: var(--c-b0);
  }
}
</style>
