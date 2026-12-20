<!--
  Listenarr - Audiobook Management System
  Copyright (C) 2024-2026 Listenarr Contributors

  This program is free software: you can redistribute it and/or modify
  it under the terms of the GNU Affero General Public License as published
  by the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  This program is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
  GNU Affero General Public License for more details.

  You should have received a copy of the GNU Affero General Public License
  along with this program. If not, see <https://www.gnu.org/licenses/>.
-->
<template>
  <div class="blocklist-view">
    <div class="page-header">
      <h1>
        <PhProhibit />
        Blocklist
      </h1>
      <div class="header-actions">
        <button
          type="button"
          class="btn btn-secondary"
          :disabled="selected.size === 0 || busy"
          data-testid="blocklist-remove-selected"
          @click="removeSelected"
        >
          <PhTrash />
          Remove Selected
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          :disabled="total === 0 || busy"
          data-testid="blocklist-clear"
          @click="confirmClear = true"
        >
          <PhBroom />
          Clear
        </button>
        <button type="button" class="btn btn-secondary" :disabled="loading" @click="load">
          <PhArrowClockwise :class="{ 'ph-spin': loading }" />
          Refresh
        </button>
      </div>
    </div>

    <p class="blocklist-intro">
      Releases that failed are blocked so Listenarr does not grab them again for that book. Remove
      one to let it be grabbed again.
    </p>

    <div class="blocklist-filters" role="search" aria-label="Filter blocklist">
      <label class="blocklist-search">
        Book or release
        <input v-model="search" type="search" placeholder="Title" />
      </label>
    </div>

    <p v-if="error" class="blocklist-error" role="alert">{{ error }}</p>
    <p class="sr-only" role="status">{{ loading ? 'Loading the blocklist.' : summary }}</p>
    <p v-if="!loading && !error && entries.length === 0" class="blocklist-empty">
      Nothing is blocked.
    </p>

    <table v-if="entries.length > 0" class="blocklist-table">
      <caption class="sr-only">
        Blocklist
      </caption>
      <thead>
        <tr>
          <th scope="col" class="select-col">
            <input
              type="checkbox"
              :checked="allSelected"
              aria-label="Select every release on this page"
              @change="toggleAll"
            />
          </th>
          <th scope="col">Book</th>
          <th scope="col">Release</th>
          <th scope="col">Reason</th>
          <th scope="col">Size</th>
          <th scope="col">Blocked</th>
          <th scope="col"><span class="sr-only">Remove</span></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="entry in entries" :key="entry.id">
          <td class="select-col">
            <input
              type="checkbox"
              :checked="selected.has(entry.id)"
              :aria-label="`Select ${entry.title}`"
              @change="toggle(entry.id)"
            />
          </td>
          <th scope="row" data-label="Book">
            <RouterLink v-if="entry.audiobookTitle" :to="`/audiobooks/${entry.audiobookId}`">
              {{ entry.audiobookTitle }}
            </RouterLink>
            <span v-else>Book no longer in the library</span>
          </th>
          <td data-label="Release" class="release">{{ entry.title }}</td>
          <td data-label="Reason" class="reason">{{ entry.reason }}</td>
          <td data-label="Size">{{ formatSize(entry.size) }}</td>
          <td data-label="Blocked">
            <time :datetime="entry.blockedAt" :title="fullDate(entry.blockedAt)">
              {{ shortDate(entry.blockedAt) }}
            </time>
          </td>
          <td>
            <button
              type="button"
              class="remove-btn"
              :disabled="busy"
              :aria-label="`Remove ${entry.title} from the blocklist`"
              @click="remove([entry.id])"
            >
              <PhX />
            </button>
          </td>
        </tr>
      </tbody>
    </table>

    <nav v-if="total > PAGE_SIZE" class="blocklist-pages" aria-label="Blocklist pages">
      <button
        type="button"
        class="btn btn-secondary"
        :disabled="page === 0 || loading"
        @click="page--"
      >
        Newer
      </button>
      <span>Page {{ page + 1 }} of {{ pageCount }}</span>
      <button
        type="button"
        class="btn btn-secondary"
        :disabled="page + 1 >= pageCount || loading"
        @click="page++"
      >
        Older
      </button>
    </nav>

    <ConfirmModal
      :visible="confirmClear"
      title="Clear the blocklist"
      :message="`Unblock all ${total} releases? Listenarr may grab any of them again.`"
      confirm-label="Clear"
      @cancel="confirmClear = false"
      @confirm="clearAll"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { PhArrowClockwise, PhBroom, PhProhibit, PhTrash, PhX } from '@phosphor-icons/vue'
import ConfirmModal from '@/components/feedback/ConfirmModal.vue'
import { apiService } from '@/services/api'
import { useToast } from '@/services/toastService'
import type { BlocklistEntry } from '@/types'
import { formatSize } from '@/utils/historyEvents'

const PAGE_SIZE = 50
const SEARCH_DELAY_MS = 350

const toast = useToast()
const entries = ref<BlocklistEntry[]>([])
const total = ref(0)
const page = ref(0)
const search = ref('')
const loading = ref(false)
const busy = ref(false)
const error = ref('')
const selected = ref(new Set<number>())
const confirmClear = ref(false)

const pageCount = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const allSelected = computed(
  () => entries.value.length > 0 && entries.value.every((entry) => selected.value.has(entry.id)),
)
const summary = computed(() =>
  total.value === 0
    ? 'Nothing is blocked.'
    : `${total.value} blocked release${total.value === 1 ? '' : 's'}, page ${page.value + 1} of ${pageCount.value}.`,
)

// The server stores UTC times without saying so; read alone they would count as local time.
const asDate = (value: string) => new Date(/[zZ]|[+-]\d\d:?\d\d$/.test(value) ? value : `${value}Z`)
const shortDate = (value: string) =>
  asDate(value).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
const fullDate = (value: string) => asDate(value).toLocaleString()

let request = 0

async function load() {
  const current = ++request
  loading.value = true
  error.value = ''
  try {
    const result = await apiService.getBlocklistPage(
      page.value * PAGE_SIZE,
      PAGE_SIZE,
      search.value,
    )
    if (current !== request) return
    entries.value = result.records
    total.value = result.total
    selected.value = new Set(
      [...selected.value].filter((id) => result.records.some((r) => r.id === id)),
    )
  } catch (caught) {
    if (current !== request) return
    error.value = `The blocklist could not be loaded. ${caught instanceof Error ? caught.message : ''}`
  } finally {
    if (current === request) loading.value = false
  }
}

function toggle(id: number) {
  const next = new Set(selected.value)
  if (!next.delete(id)) next.add(id)
  selected.value = next
}

function toggleAll() {
  selected.value = allSelected.value ? new Set() : new Set(entries.value.map((entry) => entry.id))
}

async function remove(ids: number[]) {
  busy.value = true
  try {
    const { removed } = await apiService.removeBlocklistEntries(ids)
    toast.success('Blocklist', `Unblocked ${removed} release${removed === 1 ? '' : 's'}.`)
    selected.value = new Set([...selected.value].filter((id) => !ids.includes(id)))
    await load()
  } catch (caught) {
    toast.error('Blocklist', `Could not unblock. ${caught instanceof Error ? caught.message : ''}`)
  } finally {
    busy.value = false
  }
}

const removeSelected = () => remove([...selected.value])

async function clearAll() {
  confirmClear.value = false
  busy.value = true
  try {
    const { removed } = await apiService.clearBlocklist()
    toast.success('Blocklist', `Unblocked ${removed} release${removed === 1 ? '' : 's'}.`)
    selected.value = new Set()
    page.value = 0
    await load()
  } catch (caught) {
    toast.error(
      'Blocklist',
      `Could not clear the blocklist. ${caught instanceof Error ? caught.message : ''}`,
    )
  } finally {
    busy.value = false
  }
}

watch(page, () => void load())
let searchTimer: ReturnType<typeof setTimeout> | undefined
watch(search, () => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    if (page.value !== 0) page.value = 0
    else void load()
  }, SEARCH_DELAY_MS)
})

onMounted(() => void load())
</script>

<style scoped>
.blocklist-view {
  padding: 1em;
  color: #e6eef8;
}

.page-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1rem;
  margin-bottom: 1rem;
}

.page-header h1 {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0;
  font-size: 2rem;
  font-weight: 500;
}

.header-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.blocklist-intro {
  margin: 0 0 1rem;
  color: #aaa;
}

.blocklist-filters {
  display: flex;
  gap: 12px;
  margin-bottom: 1rem;
}

.blocklist-search {
  display: flex;
  flex: 1 1 260px;
  flex-direction: column;
  gap: 4px;
  max-width: 420px;
  font-size: 0.85rem;
}

.blocklist-search input {
  min-height: 36px;
  padding: 6px 10px;
}

.blocklist-error {
  color: #ffb74d;
}

.blocklist-empty {
  color: #ccc;
}

.blocklist-table {
  width: 100%;
  font-size: 0.9rem;
}

.blocklist-table tbody th {
  font-weight: 500;
  text-align: left;
}

.select-col {
  width: 32px;
}

.release,
.reason {
  max-width: 360px;
  overflow-wrap: anywhere;
  color: #ccc;
}

.remove-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border: 0;
  background: transparent;
  color: #ccc;
  cursor: pointer;
}

.remove-btn:hover:not(:disabled) {
  color: #f05050;
}

.blocklist-pages {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 1rem;
  margin-top: 1rem;
}

@media (max-width: 768px) {
  .blocklist-table thead {
    display: none;
  }

  .blocklist-table tr {
    display: block;
    padding: 8px 0;
    border-bottom: 1px solid #333;
  }

  .blocklist-table td,
  .blocklist-table th {
    display: block;
    border: 0;
    padding: 2px 0;
  }
}
</style>
