<script setup lang="ts">
import { toRefs, ref } from 'vue'
import { fetchWrapper } from '@/helpers'
import { BanIcon, CircleMinusIcon, PlusIcon } from '@lucide/vue'
import { urls } from '@/api'

interface AccessRule {
  user_id: string | number | null
  nickname: string
}

interface SystemUser {
  id: string | number | null
  nickname: string
}

interface AlbumAccessesResponse {
  isGuestAllowed?: boolean | null
  listAllowed?: AccessRule[]
  listDisallowed?: AccessRule[]
}

// Component parameters
const props = defineProps<{
  hash: string
}>()
// Component parameters to variables
const { hash } = toRefs(props)

const isErrored = ref(false) // "Error occurred" status
const isLoading = ref(true) // "Loading" status

const disallowedRights = ref<AccessRule[]>([]) // List of disallowed users
const allowedRights = ref<AccessRule[]>([])   // List of allowed users
const isForGuest = ref<boolean | null>(null)   // "Access open for guests" status
const guestObj: AccessRule = {
  user_id: null,
  nickname: 'guest',
}

// Request the list of rights on the selected album
fetchWrapper.get<AlbumAccessesResponse>(
  urls.albumAccess(hash.value)
).then(data => {
  isLoading.value = false
  isForGuest      .value = data.isGuestAllowed ?? null
  allowedRights   .value = data.listAllowed    ?? []
  disallowedRights.value = data.listDisallowed ?? []

  if (isForGuest.value === true )
    allowedRights.value.push(guestObj)
  if (isForGuest.value === false)
    disallowedRights.value.push(guestObj)
}).catch(() => {
  isLoading.value = false
  isErrored.value = true
})

// Remove rule
const removeAccess = (user_id: string | number | null = null) => {
  fetchWrapper.delete(
    urls.albumAccess(hash.value), {user_id}
  )
  if (user_id) {
    allowedRights.value = allowedRights.value
      .filter(el => !(el.user_id === user_id))

    disallowedRights.value = disallowedRights.value
      .filter(el => !(el.user_id === user_id))
  }
}

const mode = ref('show') // Display mode
const users = ref<SystemUser[]>([]) // List of system users
// Switch to the user selection page to create a rule
const toUserSelect = () => {
  mode.value = 'addRule'
  isLoading.value = true

  // Fetch all users
  fetchWrapper.get<SystemUser[]>(urls.users()).then(gettedUsers => {
    // All rules on the selected album
    const rules = [
      ...(   allowedRights.value),
      ...(disallowedRights.value),
    ]
    // Add guest to the users list
    gettedUsers.push({id: null, nickname: 'guest'})

    // Record allowed users for rule creation selection
    // i.e. users not listed in the selected album rules
    users.value = gettedUsers.filter(user => {
      for (const rule of rules) {
        if (rule.user_id === user.id)
          return false
      }
      return true
    })
    isLoading.value = false
  }).catch(() => {
    isLoading.value = false
    isErrored.value = true
  })
}

// Create rule
const addAccess = (user: SystemUser | null = null, isAllow = true) => {
  fetchWrapper.post(
    urls.albumAccess(hash.value), {user_id: user!.id, allow: isAllow}
  ).then(() => {
    if (isAllow) allowedRights.value.push({user_id: user!.id, nickname: user!.nickname})
    else      disallowedRights.value.push({user_id: user!.id, nickname: user!.nickname})
    mode.value = 'show'
  }).catch(() => {
    isLoading.value = false
    isErrored.value = true
  })
}
</script>

<template>
  <div class="outer">
    <h4>{{ mode === 'show' ? 'Access management' : 'Adding rule' }}</h4>

    <template v-if="isLoading">
      <p>Loading...</p>
    </template>

    <template v-else-if="isErrored">
      <p>Something going wrong</p>
    </template>

    <template v-else-if="mode === 'show'">
      <template v-if="allowedRights?.length">
        <p>Allowed users</p>
        <div class="users">
          <div v-for="access in allowedRights"
            :key="access.user_id ?? access.nickname"
            class="user-line">
            <span :class="{guest: access.user_id === null}">
              {{ access.nickname }}
            </span>
            <div style="margin-left: auto"/>
            <button 
              class="btn btn--danger btn--quad"
              @click="removeAccess(access.user_id)">
              <CircleMinusIcon :size="20"/>
            </button>
          </div>
        </div>
      </template>

      <template v-if="disallowedRights?.length">
        <p>Disallowed users</p>
        <div class="users">
          <div
            v-for="access in disallowedRights"
            :key="access.user_id ?? access.nickname"
            class="user-line">
            <span :class="{guest: access.user_id === null}">
              {{ access.nickname }}
            </span>
            <div style="margin-left: auto"/>
            <button 
              class="btn btn--danger btn--quad"
              @click="removeAccess(access.user_id)">
              <CircleMinusIcon :size="20"/>
            </button>
          </div>
        </div>
      </template>

      <p v-if="!disallowedRights?.length && !allowedRights?.length">
        There are no rules
      </p>

      <button class="btn btn--main" @click="toUserSelect">Add rule</button>
    </template>

    <template v-else>
      <div class="users">
        <div 
          v-for="user in users"
          :key="user.id ?? user.nickname"
          class="user-line">
          <span :class="{guest: user.id === null}">{{ user.nickname }}</span>
          <div style="margin-left: auto"/>
          <button 
            class="btn btn--danger btn--quad"
            @click="addAccess(user, true)">
            <PlusIcon :size="20"/>
          </button>
          <button 
            class="btn btn--danger btn--quad"
            @click="addAccess(user, false)">
            <BanIcon :size="20"/>
          </button>
        </div>
      </div>
      <button class="btn btn--main" @click="mode = 'show'">Cancel</button>
    </template>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  width: 200px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
h4 {
  text-align: center;
}
p {
  text-align: center;
  margin-top: 12px;
}
.users {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.user-line {
  display: flex;
  align-items: center;
  gap: 6px;
  span {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    &.guest {
      padding: 2px 6px;
      background-color: var(--c-t0);
      color: var(--c-b0);
      border-radius: var(--border-r);
    }
  }
}
.btn--main {
  background-color: var(--c-b0a);
  &:hover {
    background-color: var(--c-b4a);
  }
  &:active {
    background-color: var(--c-b4);
  }
}
</style>
