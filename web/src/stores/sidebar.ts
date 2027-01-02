import { fetchWrapper, storageWrapper } from '@/helpers'
import { defineStore, storeToRefs } from 'pinia'
import { computed, ref } from 'vue'
import { useAuthStore } from './auth'
import { urls, type ServerSpace, type ServerSpaceRes } from '@/api'

interface SidebarData {
  isOpened?: boolean
  isPinned?: boolean
}

export const useSidebarStore = defineStore('sidebar', () => {
  const storage = storageWrapper<SidebarData>('sidebar')
  const { user } = storeToRefs(useAuthStore())

  const createProp = <T extends boolean>(name: keyof SidebarData, defaultValue: T) => {
    return computed<T>({
      get: ()      => (storage[name] as T) ?? defaultValue,
      set: (value) => { storage[name] = value },
    })
  }

  const isOpened = createProp<boolean>('isOpened', false)
  const isPinned = createProp<boolean>('isPinned', false)

  const serverSpace = ref<Partial<ServerSpace>>({})

  if (user.value?.isAdmin)
    fetchWrapper.get<ServerSpaceRes>(urls.space()).then(data =>
      serverSpace.value = data.space
    )

  if (!isPinned.value && isOpened.value) isOpened.value = false

  return { isOpened, isPinned, serverSpace }
})
