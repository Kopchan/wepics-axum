<script setup lang="ts">
import { ref, toRefs } from 'vue'
import { BtnRadios } from '@/components/ui'
import { fetchWrapper } from '@/helpers'
import { urls } from '@/api'
import { useRouterHandlerStore } from '@/stores'
import { storeToRefs } from 'pinia'
import type { Album } from '@/types'

// Component parameters
const props = defineProps<{
  hash?: string
}>()
// Component parameters to variables
const { hash } = toRefs(props)

const isFetching = ref(false) // "Data being sent" status
const isErrored = ref(false) // "Error occurred" status
const mode = ref('album')   // Add mode
const form = ref<{ name?: string }>({})       // Data to send

// Data for the current open album
const { albumData } = storeToRefs(useRouterHandlerStore())

// Create album
const createAlbum = () => {
  fetchWrapper.post<Album>(urls.album(hash as unknown as string), form.value)
    .catch(err => {
      isErrored.value = true
      console.error(err)
    })
    .then(data => {
      isErrored.value = false
      // FIXME: children is an array, not a map by name
      ;(albumData.value.children as unknown as Record<string, unknown>)[form.value.name as string] = { hash: data?.hash }
    })
}
// Send images
const sendImages = () => {
  fetchWrapper.post(urls.album(hash as unknown as string), form.value)
    .catch(err => {
      isErrored.value = true
      console.error(err)
    })
}
</script>

<template>
  <div class="outer">
    <h4>Add</h4>
    <BtnRadios name="mode" v-model="mode" :options="{album: 'Album', images: 'Images'}"/>
    <form @submit.prevent="createAlbum" v-if="mode === 'album'">
      <input class="text-box" required v-model="form.name" placeholder="Album name"/>
      <button class="btn" :disable="isFetching">Create</button>
    </form>
    <form @submit.prevent="sendImages" v-else @drop.prevent="sendImages">
      <input type="file" required ref="images" multiple
        accept=".png,.jpg,.jpeg,.apng,.gif,.webp,.avif,.bmp"
      />
      <button class="btn" :disable="isFetching">Upload</button>
    </form>
    <div v-if="isErrored">
      <p>Something going wrong</p>
    </div>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  width: 250px;
  display: flex;
  flex-direction: column;
  gap: 12px
}
h4 {
  text-align: center;
}
button {
  background-color: var(--c-b0a);
}
form {
  display: flex;
  flex-direction: column;
  gap: 12px
}
.error {
  background-color: #a004;
  padding: 10px;
  border-radius: var(--border-r);
}
</style>
