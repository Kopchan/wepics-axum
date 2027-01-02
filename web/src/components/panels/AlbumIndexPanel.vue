<script setup lang="ts">
import { computed, ref } from 'vue'
import { storeToRefs } from 'pinia'
import { useIndexerStore, useRouterHandlerStore } from '@/stores'
import type { FetchErrorPayload } from '@/helpers'

// Current album and depth toggle (also an address bar parameter)
const { albumData, targetAlbum, nested } = storeToRefs(useRouterHandlerStore())
const indexer = useIndexerStore()

/** Canonical hash of the current album (events arrive only with it) */
const hash = computed(() => albumData.value?.hash ?? null)
/** Ancestors: a job started on a parent also affects this album */
const ancestors = computed(() => (albumData.value?.ancestors ?? []).map(a => a.hash))

const job = computed(() => indexer.jobFor(hash.value, ancestors.value))
const isRunning = computed(() => !!job.value && !job.value.done)
const isScanning = computed(() => job.value?.phase === 'scanning')
const isOwnAlbum = computed(() => !!job.value && job.value.albumHash === albumData.value?.hash)

// Tree discovery shows shared job counters, indexing shows album counters
const foundFiles = computed(() => job.value?.filesTotal ?? 0)
const foundDirs = computed(() => job.value?.dirsTotal ?? 0)

const filesDone = computed(() => !job.value ? 0
  : isOwnAlbum.value ? job.value.albumFilesDone : job.value.filesDone)
const filesTotal = computed(() => !job.value ? 0
  : isOwnAlbum.value ? job.value.albumFilesTotal : job.value.filesTotal)
const dirsDone = computed(() => !job.value ? 0
  : isOwnAlbum.value ? job.value.albumDirsDone : job.value.dirsDone)
const dirsTotal = computed(() => !job.value ? 0
  : isOwnAlbum.value ? job.value.albumDirsTotal : job.value.dirsTotal)

/** Current item number: next after the processed ones */
const position = computed(() => {
  if (!job.value) return 0
  if (job.value.done) return filesTotal.value
  return Math.min(filesDone.value + 1, Math.max(filesTotal.value, 1))
})

const percent = computed(() => {
  if (!job.value) return 0
  if (job.value.done) return 100
  if (isScanning.value || filesTotal.value === 0) return 0
  return Math.min(100, Math.round((filesDone.value / filesTotal.value) * 100))
})

const currentName = computed(() => {
  if (!job.value) return ''
  if (job.value.phase === 'error') return job.value.error ?? 'Indexing failed'
  if (job.value.done) return 'Indexed'
  return job.value.current ?? (isScanning.value ? 'Walking folders…' : 'Working…')
})

const phaseLabel = computed(() => {
  if (!job.value) return 'Not indexed yet'
  if (job.value.phase === 'error') return 'Error'
  if (job.value.done) return `${filesDone.value} files · ${dirsDone.value} folders`
  if (isScanning.value) return `Discovering · ${foundDirs.value} folders`
  return `${dirsDone.value}/${dirsTotal.value} folders · +${job.value.newMedia} media`
})

// Send indexing request
const isFetching = ref(false)
const error = ref<FetchErrorPayload | null>(null)
const reindex = async () => {
  const target = hash.value ?? targetAlbum.value
  if (!target || isRunning.value) return
  isFetching.value = true
  error.value = null
  try {
    await indexer.start(target, nested.value)
  } catch (err) {
    error.value = err as FetchErrorPayload
  } finally {
    isFetching.value = false
  }
}
</script>

<template>
  <div class="outer">
    <h4>Indexer</h4>

    <div v-if="job" class="progress">
      <div class="progress-head">
        <span class="position">{{ isScanning ? foundFiles : position }}</span>
        <span class="total">{{ isScanning ? '?' : filesTotal }}</span>
      </div>

      <div class="track" :class="{indeterminate: isScanning && !job.done, complete: job.done}">
        <div class="fill" :style="{width: percent + '%'}"/>
      </div>

      <div class="current" :title="currentName">
        {{ currentName }}
      </div>
      <div class="phase">
        <span v-if="!isOwnAlbum" class="in-album">{{ job.albumName }} · </span>
        {{ phaseLabel }}
      </div>
    </div>
    <p v-else class="empty">Indexing has not been run for this album yet.</p>

    <label class="depth">
      <input type="checkbox" v-model="nested"/>
      <span>Index whole depth</span>
    </label>

    <button class="btn" :disabled="isRunning || isFetching" @click="reindex">
      {{ isRunning ? 'Indexing…' : (isFetching ? 'Starting…' : 'Reindex') }}
    </button>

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
  &:disabled {
    cursor: default;
    opacity: .6;
  }
}
.progress {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.progress-head {
  display: flex;
  justify-content: space-between;
  font-variant-numeric: tabular-nums;
  font-size: 18px;
  .total {
    color: var(--c-t2);
  }
}
.track {
  height: 6px;
  border-radius: 999px;
  overflow: hidden;
  background-color: var(--c-b0a);
  position: relative;
  .fill {
    height: 100%;
    border-radius: inherit;
    background-color: var(--green);
    transition: width .3s;
  }
  &.complete .fill {
    background-color: var(--green);
  }
  &.indeterminate .fill {
    width: 35% !important;
    animation: slide 1.4s ease-in-out infinite;
  }
}
.current {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 13px;
  color: var(--c-t0);
}
.phase,
.empty {
  font-size: 12px;
  color: var(--c-t2);
}
.depth {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  input {
    accent-color: var(--green);
  }
}
.error {
  background-color: var(--red-bg);
  padding: 10px;
  border-radius: var(--border-r);
}
@keyframes slide {
  0%   { transform: translateX(-100%); }
  100% { transform: translateX(300%); }
}
</style>
