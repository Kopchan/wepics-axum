<script setup lang="ts">
import { computed, onMounted, ref, toRefs } from 'vue'
import { fetchWrapper, sleep, type FetchErrorPayload } from '@/helpers'
import { storeToRefs } from 'pinia'
import { useServerSetupsStore } from '@/stores'
import { urls } from '@/api'
import { InputFormItem, SelectFormItem } from '@/components/form'
import type { Album } from '@/types'
import { OverlayPanel } from 'primevue'
import { BracesIcon, LinkIcon, ListOrderedIcon, MonitorIcon, MouthIcon } from '@lucide/vue'

const props = defineProps<{
  overlay?: InstanceType<typeof OverlayPanel> | null;
}>()

const { overlay } = toRefs(props)
const album = defineModel<Partial<Album>>({ required: true })

type AlbumAccess = 'inherit' | 'private' | 'members' | 'public'

type AlbumEditForm = {
  pathName?: string
  title?: string
  alias?: string
  oldAliases?: string
  description?: string
  ratingLvl?: number | null
  orderLevel?: number | null
  access?: AlbumAccess
  hidden?: boolean
}

const isFetching = ref(false)
const error = ref<FetchErrorPayload | null>(null)
const form = ref<AlbumEditForm>({})
const inputBox = ref<HTMLInputElement | null>(null)

form.value.pathName  = album.value?.pathName ?? album.value?.name ?? ''
form.value.title     = album.value?.title ?? ''
form.value.alias     = album.value?.alias ?? ''
form.value.oldAliases = album.value?.oldAliases?.join(',') ?? ''
form.value.description = album.value?.description ?? ''
form.value.ratingLvl = album.value?.ratingLevel ?? null
form.value.orderLevel = album.value?.orderLevel ?? 0
form.value.access    = album.value?.access ?? 'inherit'
form.value.hidden    = album.value?.hidden ?? false

const { ageRatings } = storeToRefs(useServerSetupsStore())

const ratingOptions = computed(() => {
  const options: Record<string, string | number | null> = {}
  options['None'] = null
  if (ageRatings.value?.length)
    for (const rating of ageRatings.value)
      options[`${rating.code} - ${rating.name}`] = rating.level
  return options
})

const accessOptions: Record<string, AlbumAccess> = {
  Inherit: 'inherit',
  Private: 'private',
  Members: 'members',
  Public: 'public',
}

const editAlbum = () => {
  isFetching.value = true
  error.value = null

  if (!album.value?.hash) {
    isFetching.value = false
    error.value = { status: 600, message: "Cannot edit without hash ID" }
    return
  }

  const payload = {
    pathName: form.value.pathName?.trim() || undefined,
    title: form.value.title?.trim() || null,
    alias: form.value.alias?.trim() || null,
    oldAliases: form.value.oldAliases
      ?.split(',')
      .map(value => value.trim())
      .filter(Boolean) ?? [],
    description: form.value.description?.trim() || null,
    ratingLvl: form.value.ratingLvl,
    orderLevel: form.value.orderLevel,
    access: form.value.access,
    hidden: form.value.hidden,
  }

  fetchWrapper.patch<Partial<Album>>(urls.album(album.value.hash), payload)
    .then(data => {
      Object.assign(album.value, data)
      isFetching.value = false
      error.value = null
      overlay.value?.hide()
    })
    .catch(err => {
      isFetching.value = false
      error.value = err
      console.error(err)
    })
}

onMounted(async () => {
  await sleep(10)
  if (inputBox.value)
    inputBox.value.focus()
})
</script>

<template>
  <div class="outer">
    <h4>Edit</h4>
    <form @submit.prevent="editAlbum">
      <InputFormItem v-model="form" :error="error" name="title"     :icon="MonitorIcon"     label="Title"              placeholder="Display title"/>
      <InputFormItem v-model="form" :error="error" name="pathName"  :icon="BracesIcon"      label="Breadcrumb name"    placeholder="Name shown in the album path"/>
      <InputFormItem v-model="form" :error="error" name="alias"     :icon="LinkIcon"        label="URL alias"          placeholder="Short URL name"/>
      <InputFormItem v-model="form" :error="error" name="oldAliases" :icon="LinkIcon"       label="Old aliases"        placeholder="Comma-separated former aliases"/>
      <textarea v-model="form.description" class="text-box description" placeholder="Description (Markdown)"/>
      <InputFormItem v-model="form" :error="error" name="orderLevel" :icon="ListOrderedIcon" label="Order level"       placeholder="Ignore sort" type="number" :step="1"/>
      <SelectFormItem v-model="form" :error="error" name="ratingLvl" :icon="MouthIcon"      label="Age rating" :options="ratingOptions"/>
      <SelectFormItem v-model="form" :error="error" name="access"    label="Access" :options="accessOptions"/>
      <label class="check">
        <input v-model="form.hidden" type="checkbox"/>
        Hidden from lists
      </label>

      <button class="btn" :disable="isFetching">
        {{ isFetching ? 'Saving...' : 'Save' }}
      </button>
    </form>
    <div v-if="error" class="error">
      <p v-if="error?.message">{{ error.message }}</p>
      <p v-else>Something going wrong</p>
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
.btn {
  background-color: var(--c-b0a);
  width: 100%;
}
.error {
  background-color: var(--red-bg);
  padding: 10px;
  border-radius: var(--border-r);
}
.description {
  min-height: 70px;
  resize: vertical;
}
.check {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>