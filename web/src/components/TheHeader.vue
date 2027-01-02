<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { storeToRefs } from 'pinia'
import { debouncedWatch } from '@vueuse/core'
import OverlayPanel from 'primevue/overlaypanel'
import { useRoute, useRouter } from 'vue-router'
import {
  MenuIcon, ChevronRightIcon, PaletteIcon, LogInIcon, UserIcon, PlusCircleIcon, PenIcon, Hourglass,
  ArrowDownAZIcon, ArrowUpAZIcon, Share2Icon, RefreshCcwIcon, ViewIcon, FoldersIcon, SaveIcon,
  ArrowDown10Icon, ArrowUp10Icon, ImageIcon, Music2Icon, VideoIcon,
} from '@lucide/vue'

import { fetchWrapper, humanFileSize, humanDuration, getSortCombo } from '@/helpers'
import { useRouterHandlerStore, useAuthStore, useSidebarStore, useSettingsStore, useIndexerStore } from '@/stores'
import { urls } from '@/api'
import {
  AuthPanel, UserPanel, SettingsPanel, AlbumEditPanel,
  SubAlbumsPanel, AlbumSharePanel, ObjCreatePanel, SetupsPanel,
} from '@/components/panels'
import AgeRatingLabel from './AgeRatingLabel.vue'
import SortFilterPanel from './panels/SortFilterPanel.vue'
import type { Album } from '@/types'
import AlbumIndexPanel from './panels/AlbumIndexPanel.vue'
import { deepToRaw } from '@/helpers/variablesData'

// Popups
const { isOpened } = storeToRefs(useSidebarStore())

// Data about current open album
const {
  targetAlbum, albumData, mSortType, types, isReverseAlbums,
  sort, sortAlbums, mSortCombo, aSortCombo, disrespect,
  tags, nested, limit, randomSeed, isReverse, mediaFilter,
} = storeToRefs(useRouterHandlerStore())

// Cosmetic
const { albumsLayout } = storeToRefs(useSettingsStore())

// Live indexing progress
const indexer = useIndexerStore()
const indexerHash = computed(() => albumData.value?.hash ?? null)
const indexerAncestors = computed(() => (albumData.value?.ancestors ?? []).map(a => a.hash))
const isIndexing = computed(() => indexer.isRunning(indexerHash.value, indexerAncestors.value))


// Data about current user
const { user } = storeToRefs(useAuthStore())

// Popups
const authCard        = ref()
const userCard        = ref()
const customizCard    = ref()
const subAlbumsCard   = ref()
const setupsCard      = ref()
const albumShareCard  = ref()
const sortFilterCard  = ref()
const objCreateCard   = ref()
const albumRenameCard = ref()
const albumIndexCard  = ref()

// Logic for toggling the popup with the child albums list
const albumChildren = ref<string>()
const albumChildSelect = ref<string>()
const toggleSubAlbumsCard = (
  e: Event,
  hash: string | undefined,
  selectedHash: string | undefined,
) => {
  albumChildren.value = hash
  albumChildSelect.value = selectedHash
  subAlbumsCard.value.toggle(e)
}

const isLoading = ref(false)
const isError = ref(false)


const router = useRouter()
const route = useRoute()

// Does the response match the album from the current address (hash, canonical or
// previous alias). Discard a stale response after navigating to another album.
const isCurrentAlbum = (album: Album): boolean => {
  const target = targetAlbum.value
  if (!target) return false
  const targetLower = target.toLowerCase()
  return target === album.hash
    || (!!album.alias && album.alias.toLowerCase() === targetLower)
    || !!album.oldAliases?.some(alias => alias.toLowerCase() === targetLower)
}

// After navigating to the canonical alias the data is already fetched — do not request it again.
let skipAlbumWatchFor: string | null = null

// Request album data
const getAlbumData = async (newHash: string | null = null, oldHash: string | null = null, silent = false) => {
  if (!silent) {
    isLoading.value = true
    isError.value = false
    albumData.value.hash = null as unknown as string
  }
  //if (!silent) console.log({albumData, albumData_value: albumData.value, albumData_value_raw: toRaw(albumData.value)})

  const oldAlbData = (!silent && albumData.value
    ? structuredClone(deepToRaw(albumData.value))
    : {}) as Album | undefined

  //if (!silent) console.log({oldAlbData})

  //console.log(newHash, oldHash, albumData.value, albumData.value != null, !!albumData.value)

  // Move already known data (not needed on silent refresh)
  let canFind = !silent && (oldHash != null) && (
    newHash !== albumData.value?.alias || newHash !== oldHash
  )
  // If navigated to an ancestor
  if (canFind)
    albumData.value?.ancestors?.forEach((ancestor, index) => {
      //console.log(ancestor, index)
      if (ancestor.hash === newHash || ancestor?.alias === newHash) {
        canFind = false
        //console.log('ans', albumData.value.ancestors?.slice(0, index))
        albumData.value = {
          ...ancestor,
          ancestors: albumData.value.ancestors?.slice(0, index),
          children: (index + 1) in albumData.value.ancestors! ? [
            albumData.value.ancestors![index + 1],
          ] : undefined,
        }
      }
    })

  // If navigated to a child
  const tryPasteChild = (child: Album, ancestor: Album | undefined = undefined) => {
    if (child.hash === newHash || child?.alias === newHash) {
      canFind = false
      //console.log('chd', child)
      const ancestors = oldAlbData?.ancestors ?? []
      if (oldAlbData) ancestors.push(oldAlbData)
      if (ancestor)   ancestors.push(ancestor)
      //console.log({ ancestors, oldAlbData, ancestor, child })
      albumData.value = {
        ...child,
        ancestors,
      }
    }
  }
  if (canFind)
    albumData.value?.children?.forEach(child => {
      tryPasteChild(child)
      child?.children?.forEach(grandchild =>
        tryPasteChild(grandchild, child)
      )
    })


  // Main album info request
  const isGrandchildReq = (albumsLayout.value === 'lines')

  await fetchWrapper.get<Album>(
    urls.albumInfo(newHash ?? targetAlbum.value, {
      alimit: isGrandchildReq ?  ['*','*'] : ['*'],
      mlimit: isGrandchildReq ?  [0,limit.value,4] : [0,4],
      asort: [ disrespect.value ? undefined : getSortCombo('order', true), aSortCombo.value ],
      msort: [ mSortCombo.value ],
      ancests: true,
      mtype: types.value,
      mtag: tags.value,
      mfilter: mediaFilter.value,
      mnest: (isGrandchildReq) ? [nested.value,nested.value,true] : [nested.value,true],
    })
  ).catch(err => {
    if (!silent) {
      isError.value = true
      isLoading.value = false
    }
    console.error(err)
  }).then(data => {
    // Prevent data update if left the album
    if (!data || !isCurrentAlbum(data)) return

    // Navigate to the canonical alias if one exists
    if (data.alias && targetAlbum.value != data.alias) {
      skipAlbumWatchFor = data.alias
      router.replace({
        name: route.name ?? 'openAlbum',
        params: { ...route.params, album: data.alias },
        query: route.query,
      })
    }

    // Update data recording the sort field name
    // TODO: update when sort and other link params change
    albumData.value = {
      ...albumData.value,
      ...data,
      contentSortField: sortAlbums.value === 'content' ? sort.value : undefined,
    }
    //console.log({fin: albumData.value})
    if (!silent) {
      isError.value = false
      isLoading.value = false
    }
  }).catch(err => {
    if (!silent) {
      isError.value = true
      isLoading.value = false
    }
    console.error(err)
  })
}

// Fill album data when the opened album changes
onMounted(() => {
  getAlbumData(targetAlbum.value)
  debouncedWatch(
    [targetAlbum, limit, sort, sortAlbums, isReverse, isReverseAlbums, disrespect, tags, randomSeed, mediaFilter],
    (newValues, oldValues) => {
      console.log(oldValues[0], '→', newValues[0])
      const skipped = skipAlbumWatchFor
      skipAlbumWatchFor = null
      if (skipped && newValues[0] === skipped) return
      getAlbumData(newValues[0], oldValues[0])
    },
    { debounce: 250 }
  )
})

// Silent album refresh on indexing events (at most once per 1.5 s)
let albumRefreshTimer: ReturnType<typeof setTimeout> | null = null
let albumRefreshPending = false
const scheduleAlbumRefresh = () => {
  if (albumRefreshTimer) {
    albumRefreshPending = true
    return
  }
  albumRefreshTimer = setTimeout(async () => {
    albumRefreshTimer = null
    const target = albumData.value?.hash
    if (target)
      await getAlbumData(target, null, true)
    if (albumRefreshPending) {
      albumRefreshPending = false
      scheduleAlbumRefresh()
    }
  }, 1500)
}
watch(() => indexer.tickFor(indexerHash.value), scheduleAlbumRefresh)
</script>

<template>
  <header>
    <div class="header_inner">
      <div class="left">
        <!--    =  Menu button  =    -->
        <div class="menu-btn-place">
          <button
            class="btn btn--quad menu-btn"
            title="Toggle menu"
            @click="isOpened = !isOpened">
            <MenuIcon :size="20"/>
          </button>
        </div>
        <!--    =  Breadcrumb navigation  =    -->
        <div class="breadcrumb">
          <span class="section">
            <RouterLink class="btn" :to="{ path: '/', query: $route.query }">Home</RouterLink>
            <button
              class="btn btn--circle folder-select-btn"
              :class="{'btn--inverse': subAlbumsCard?.visible && 'root' === albumChildren }"
              title="Show subfolders"
              @click="toggleSubAlbumsCard($event, 'root', albumData?.ancestors?.[1]?.hash)">
              <ChevronRightIcon :size="20"/>
            </button>
          </span>
          <span class="section" v-if="targetAlbum !== 'root' && (
            albumData?.ancestors?.length &&
            albumData?.ancestors?.[0]?.hash !== 'root'
          )">
            <a class="btn" disabled>...</a>
            <button
              class="btn btn--circle folder-select-btn"
              title="Show subfolders"
              disabled>
              <ChevronRightIcon :size="20"/>
            </button>
          </span>
          <span
            v-for="(ancestor, index) in albumData?.ancestors?.slice(1)"
            :key="index"
            class="section">
            <template v-if="(index as unknown as string) !== '/'">
              <RouterLink class="btn" :to="{
                name: 'openAlbum',
                params: { album: ancestor?.alias ?? ancestor.hash },
                query: $route.query
              }">
                {{ ancestor.name }}
              </RouterLink>
              <button
                class="btn btn--circle folder-select-btn"
                :class="{'btn--inverse': subAlbumsCard?.visible && ancestor.hash === albumChildren }"
                title="Show subfolders"
                @click="toggleSubAlbumsCard(
                  $event,
                  ancestor.hash,
                  albumData?.ancestors?.[index + 2]?.hash ?? albumData?.hash
                )">
                <ChevronRightIcon :size="20"/>
              </button>
            </template>
          </span>
          <span class="section" v-if="targetAlbum !== 'root'">
            <RouterLink class="btn" :to="{
              name: 'openAlbum',
              params: { album: albumData?.alias ?? targetAlbum },
              query: $route.query
            }">
              {{ albumData?.name ?? '...' }}
            </RouterLink>
            <button v-if="user.isAdmin"
              class="btn btn--circle folder-select-btn"
              :class="{'btn--inverse': albumRenameCard?.visible }"
              title="Edit current album"
              @click="albumRenameCard.toggle">
              <PenIcon :size="20"/>
            </button>
            <button v-if="albumData?.children?.length"
              class="btn btn--circle folder-select-btn"
              :class="{'btn--inverse': subAlbumsCard?.visible && (albumData?.hash ?? targetAlbum) === albumChildren }"
              title="Show subfolders"
              @click="toggleSubAlbumsCard($event, albumData?.hash ?? targetAlbum, undefined)">
              <ChevronRightIcon :size="20"/>
            </button>
          </span>
        </div>
        <!--    =  Edit panel  =    -->
        <OverlayPanel ref="albumRenameCard" class="popup popup--fixed">
          <AlbumEditPanel v-model="albumData" :overlay="albumRenameCard"/>
        </OverlayPanel>
        <!--    =  Child album selection panel  =    -->
        <OverlayPanel ref="subAlbumsCard" class="popup popup--fixed">
          <SubAlbumsPanel :hash="albumChildren" :selected-album-hash="albumChildSelect" :overlay="subAlbumsCard"/>
        </OverlayPanel>
      </div>

      <!--    =  Current album info  =    -->
      <div class="center">
        <AgeRatingLabel class="inline"
          :level="albumData?.ratingLevel"
          v-if="albumData?.ratingLevel"
        />
        <div class="inline" v-if="albumData?.stats?.direct?.audiosCount">
          <Music2Icon :size="18"/>
          <span>{{ albumData.stats.direct.audiosCount.toLocaleString() }}</span>
        </div>
        <div class="inline" v-if="albumData?.stats?.direct?.videosCount">
          <VideoIcon :size="18"/>
          <span>{{ albumData.stats.direct.videosCount.toLocaleString() }}</span>
        </div>
        <div class="inline" v-if="albumData?.stats?.direct?.imagesCount">
          <ImageIcon :size="18"/>
          <span>{{ albumData.stats.direct.imagesCount.toLocaleString() }}</span>
        </div>
        <!-- <div class="inline" v-if="nested && albumData?.stats?.nested?.mediasCount">
          <template v-if="!albumData?.stats?.direct?.mediasCount">
            <FilesIcon :size="18"/>
            <span title="nested media count">({{ (albumData.stats.nested.mediasCount).toLocaleString() }})</span>
          </template>
          <span v-else title="+ nested media">(+{{ (albumData.stats.nested.mediasCount).toLocaleString() }})</span>
        </div> -->
        <div class="inline" v-if="albumData?.stats?.direct?.albumsCount">
          <FoldersIcon :size="18"/>
          <span>{{ albumData.stats.direct.albumsCount }}</span>
        </div>
        <div class="inline" v-if="albumData?.stats?.direct?.duration">
          <Hourglass :size="18"/>
          <span>{{ humanDuration(albumData.stats.direct.duration) }}</span>
        </div>
        <div class="inline" v-if="albumData?.stats?.direct?.size">
          <SaveIcon :size="18"/>
          <span>{{ humanFileSize(albumData.stats.direct.size) }}</span>
        </div>
      </div>

      <div class="right">
        <!--    =  Reindex panel  =    -->
        <button
          class="btn btn--quad"
          title="Reindex this album"
          :class="{spin: isLoading || isIndexing, error: isError}"
          @click="albumIndexCard.toggle">
          <RefreshCcwIcon :size="20"/>
        </button>
        <OverlayPanel ref="albumIndexCard" class="popup popup--fixed">
          <AlbumIndexPanel/>
        </OverlayPanel>
        <!--    =  Creation panel  =    -->
        <button
          class="btn btn--quad"
          :class="{'btn--inverse': objCreateCard?.visible }"
          title="Open creation panel"
          v-if="user.isAdmin"
          @click="objCreateCard.toggle">
          <PlusCircleIcon :size="20"/>
        </button>
        <OverlayPanel ref="objCreateCard" class="popup popup--fixed">
          <ObjCreatePanel :hash="albumData?.hash ?? targetAlbum"/>
        </OverlayPanel>
        <!--    =  Setups panel  =    -->
        <button
          class="btn btn--quad"
          :class="{'btn--inverse': setupsCard?.visible }"
          title="Open setups panel"
          @click="setupsCard.toggle">
          <ViewIcon :size="20"/>
        </button>
        <OverlayPanel ref="setupsCard" class="popup popup--fixed">
          <SetupsPanel :hash="albumData?.hash ?? targetAlbum"/>
        </OverlayPanel>
        <!--    =  Share panel  =    -->
        <button
          class="btn btn--quad"
          :class="{'btn--inverse': albumShareCard?.visible }"
          title="Open share panel"
          v-if="user.isAdmin"
          @click="albumShareCard.toggle">
          <Share2Icon :size="20"/>
        </button>
        <OverlayPanel ref="albumShareCard" class="popup popup--fixed">
          <AlbumSharePanel :hash="albumData?.hash ?? targetAlbum"/>
        </OverlayPanel>
        <!--    =  Sort 2 =     -->
        <button
          class="btn btn--fixed"
          :class="{'btn--inverse': sortFilterCard?.visible }"
          title="Open sort and filter panel"
          @click="sortFilterCard.toggle">
          <component :is="mSortType?.icon" :size="20"/>
          {{ mSortType?.name ?? sort }}
          <template v-if="sort == 'name'">
            <ArrowUpAZIcon :size="20" v-if="isReverse"/>
            <ArrowDownAZIcon :size="20" v-else/>
          </template>
          <template v-else>
            <ArrowUp10Icon :size="20" v-if="isReverse"/>
            <ArrowDown10Icon :size="20" v-else/>
          </template>
        </button>
        <OverlayPanel ref="sortFilterCard" class="popup popup--fixed">
          <SortFilterPanel/>
        </OverlayPanel>
        <!--    =  Customization panel =     -->
        <button
          class="btn btn--quad"
          :class="{'btn--inverse': customizCard?.visible }"
          title="Open customization panel"
          @click="customizCard.toggle">
          <PaletteIcon :size="20"/>
        </button>
        <OverlayPanel ref="customizCard" class="popup popup--fixed">
          <SettingsPanel/>
        </OverlayPanel>
        <!--    =  User panel  =    -->
        <button
          class="btn btn--quad"
          :class="{'btn--inverse': userCard?.visible }"
          title="Open user panel"
          v-if="user.nickname"
          @click="userCard.toggle">
          <UserIcon :size="20"/>
        </button>
        <OverlayPanel ref="userCard" class="popup popup--fixed" v-if="user.nickname">
          <UserPanel/>
        </OverlayPanel>
        <!--    =  Authorization  =    -->
        <button
          class="btn btn--quad"
          title="Open authorization form"
          v-else
          @click="authCard.toggle">
          <LogInIcon :size="20"/>
        </button>
        <OverlayPanel ref="authCard" class="popup popup--fixed" v-if="!user.nickname">
          <AuthPanel/>
        </OverlayPanel>
      </div>
    </div>
  </header>
</template>

<style lang="scss" scoped>
@property --gradient-top { syntax: '<color>'; inherits: true; initial-value: transparent }
@property --gradient-bot { syntax: '<color>'; inherits: true; initial-value: transparent }
:global(body.zen.scrolled header),
:global(body.zen.viewer header) {
  backdrop-filter: none;
  --header-opacity: 0;
  --gradient-top: transparent;
  --gradient-bot: transparent;
}
:global(body.zen.scrolled header:hover),
:global(body.scrolled header) {
  backdrop-filter: blur(var(--div-blur));
  --gradient-top: var(--c-b0);
  --gradient-bot: var(--c-b0a);
}
header {
  --gradient-top: transparent;
  --gradient-bot: transparent;
  --header-opacity: 1;
  opacity: var(--header-opacity);
  transition: --gradient-top .2s ease, --gradient-bot .2s ease, opacity .2s ease; // !important;
  background: linear-gradient(180deg, var(--gradient-top), var(--gradient-bot)); //!important;
  position: fixed;
  width: 100%;
  z-index: 100;
  height: var(--header-height);
  -webkit-app-region: drag;
  overflow-x: auto;
  &:hover {
    opacity: 1;
  }
  .header_inner {
    display: flex;
    align-items: center;
    justify-content: center;
    //height: 32px;
    position: relative;
    left: env(titlebar-area-x, 0);
    top: env(titlebar-area-y, 0);
    width: env(titlebar-area-width, 100%);
    min-width: max-content;
    gap: 8px;
    padding: 8px;
  }
  .left, .right {
    display: flex;
    gap: 8px;
    flex: 1;
  }
  .right {
    justify-content: flex-end;
  }
  .center {
    flex: 0 0 auto;
    display: flex;
    gap: 8px;
    .inline {
      display: flex;
      justify-items: center;
      align-items: center;
      gap: 2px;
      text-align: center;
      color: var(--c-t2a);
    }
  }
  // Breadcrumb path
  .breadcrumb {
    display: flex;
    height: 32px;
    align-items: center;
    //overflow: hidden;
    .section {
      display: flex;
      align-items: center;
    }
    a {
      height: 24px;
      padding: 0 6px;
      border-radius: var(--border-r);
      overflow: hidden;
      text-overflow: ellipsis;
      text-wrap: nowrap;
    }
    .folder-select-btn {
      color: var(--c-t7);
      margin: 0 2px;
      &:hover {
        color: var(--c-t0);
      }
      &.btn--inverse {
        color: var(--c-b0);
        &:hover {
          background-color: var(--c-t2);
        }
        &:active {
          background-color: var(--c-t2a);
        }
      }
    }
  }
  .spin > *:first-child {
    animation: spin 4s linear infinite;
  }
  @keyframes spin {
    100% {
      transform:rotate(360deg);
    }
  }
  .error > *:first-child {
    color: red;
  }
  .btn,
  .droplist  {
    -webkit-app-region: none;
  }
}
.btn--fixed {
  width: 150px;
  justify-content: flex-start;
  justify-content: space-between;
  & > *:last-child {
    justify-self: flex-end;
  }
}
</style>


<!--
<button
  class="btn btn--quad"
  :class="{'btn--inverse': nested}"
  title="Switch visibility images of nested albums"
  @click="nested = !nested">
  <WorkflowIcon size="20"/>
</button>

<button
  class="btn btn--quad change-direction-btn"
  title="Change sort direction"
  @click="isReverse = !isReverse">
  <template v-if="sort == 'name'">
    <ArrowUpAZIcon size="20" v-if="isReverse"/>
    <ArrowDownAZIcon size="20" v-else/>
  </template>
  <template v-else>
    <ArrowUp10Icon size="20" v-if="isReverse"/>
    <ArrowDown10Icon size="20" v-else/>
  </template>
</button>
<select class="droplist sort-droplist" title="Sort type" v-model="sort">
  <option
    v-for="sortOption, index in imagesSort"
    :key="index"
    :value="sortOption.value"
  >
    {{ sortOption.name }}
  </option>
</select>
-->
