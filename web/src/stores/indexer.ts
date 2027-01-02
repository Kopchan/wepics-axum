import { ref } from 'vue'
import { defineStore } from 'pinia'
import { urls, type AlbumIndexRes, type IndexEvent } from '@/api'
import { fetchWrapper } from '@/helpers'

/** A job covers an album if it is the album itself, the job root, or the job root is an ancestor of the album */
const covers = (job: IndexEvent, hash: string, ancestors: readonly string[]): boolean =>
  job.albumHash === hash
  || job.rootHash === hash
  || ancestors.includes(job.rootHash)

/** Live indexing store hook */
export const useIndexerStore = defineStore('indexer', () => {
  // --------- STATE ---------
  /** Latest event of each job, keyed by the job's root album */
  const jobs = ref<Record<string, IndexEvent>>({})
  /** Change counters per album: incremented on every event affecting the album */
  const albumTicks = ref<Record<string, number>>({})
  /** Global change counter (any event) */
  const revision = ref(0)
  const connected = ref(false)

  let source: EventSource | null = null

  // --------- INTERNAL ---------
  const bump = (hash: string) => {
    albumTicks.value = {
      ...albumTicks.value,
      [hash]: (albumTicks.value[hash] ?? 0) + 1,
    }
  }

  const remember = (event: IndexEvent) => {
    jobs.value = { ...jobs.value, [event.rootHash]: event }

    // Finished jobs are needed by the panel, but there is no point in keeping them around.
    const entries = Object.entries(jobs.value)
    if (entries.length > 50) {
      const alive: Record<string, IndexEvent> = {}
      for (const [hash, job] of entries)
        if (!job.done || job.jobId === event.jobId) alive[hash] = job
      jobs.value = alive
    }
  }

  const handle = (event: IndexEvent) => {
    remember(event)
    revision.value++

    // Re-request the album and media only when the data actually
    // changed: a repeated pass over an unchanged folder must not hit the API.
    if (!event.changed) return

    bump(event.albumHash)
    // A nested job changes data inside the root — its previews are stale too.
    if (event.rootHash !== event.albumHash) bump(event.rootHash)
  }

  // --------- ACTIONS ---------
  /** Subscribe to the global progress stream. Repeated calls are safe. */
  const connect = () => {
    if (source || typeof EventSource === 'undefined') return
    source = new EventSource(urls.indexEvents())
    source.onopen = () => { connected.value = true }
    source.onerror = () => { connected.value = false }
    source.onmessage = (message) => {
      if (!message.data) return
      try {
        handle(JSON.parse(message.data) as IndexEvent)
      } catch (err) {
        console.error('index event parse error', err)
      }
    }
  }

  const disconnect = () => {
    source?.close()
    source = null
    connected.value = false
  }

  /** Start reindexing; progress will arrive via SSE */
  const start = (hash: string, nested = false): Promise<AlbumIndexRes> => {
    connect()
    return fetchWrapper.get<AlbumIndexRes>(urls.albumReindex(hash, { force: true, nested }))
  }

  // --------- SELECTORS ---------
  /** Latest job affecting the album (including a nested one from a parent) */
  const jobFor = (hash?: string | null, ancestors: readonly string[] = []): IndexEvent | undefined => {
    if (!hash) return undefined
    let latest: IndexEvent | undefined
    for (const job of Object.values(jobs.value)) {
      if (!covers(job, hash, ancestors)) continue
      if (!latest || job.jobId > latest.jobId) latest = job
    }
    return latest
  }

  /** Whether indexing affecting the album is currently running */
  const isRunning = (hash?: string | null, ancestors: readonly string[] = []): boolean => {
    const job = jobFor(hash, ancestors)
    return !!job && !job.done
  }

  /** Album change counter — for throttled reloading of its data */
  const tickFor = (hash?: string | null): number =>
    (hash && albumTicks.value[hash]) || 0

  return {
    jobs, albumTicks, revision, connected,
    connect, disconnect, start,
    jobFor, isRunning, tickFor,
  }
})
