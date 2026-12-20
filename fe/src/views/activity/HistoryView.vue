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
  <div class="history-view">
    <div class="page-header">
      <h1>
        <PhClockCounterClockwise />
        History
      </h1>
      <button type="button" class="btn btn-secondary" :disabled="loading" @click="load">
        <PhArrowClockwise :class="{ 'ph-spin': loading }" />
        Refresh
      </button>
    </div>

    <div class="history-filters" role="search" aria-label="Filter history">
      <label>
        Show
        <select v-model="filter" data-testid="history-filter">
          <option v-for="option in HISTORY_FILTERS" :key="option.value" :value="option.value">
            {{ option.label }}
          </option>
        </select>
      </label>
      <label>
        Indexer
        <select v-model="indexer" data-testid="history-indexer">
          <option value="">All indexers</option>
          <option v-for="name in indexers" :key="name" :value="name">{{ name }}</option>
        </select>
      </label>
      <label class="history-search">
        Book or release
        <input v-model="search" type="search" placeholder="Title or author" />
      </label>
    </div>

    <p v-if="error" class="history-error" role="alert">{{ error }}</p>
    <p class="sr-only" role="status">{{ loading ? 'Loading history.' : summary }}</p>

    <p v-if="!loading && !error && entries.length === 0" class="history-empty">
      Nothing in the history matches.
    </p>

    <table v-if="entries.length > 0" class="history-table">
      <caption class="sr-only">
        History
      </caption>
      <thead>
        <tr>
          <th scope="col" :aria-sort="ariaSort('eventtype')">
            <button type="button" class="sort-btn" @click="sortOn('eventtype')">
              Event
              <component :is="sortIcon('eventtype')" v-if="sortBy === 'eventtype'" />
            </button>
          </th>
          <th scope="col">Book</th>
          <th scope="col">Release</th>
          <th scope="col">Indexer</th>
          <th scope="col">Quality</th>
          <th scope="col">Size</th>
          <th scope="col" :aria-sort="ariaSort('timestamp')">
            <button type="button" class="sort-btn" @click="sortOn('timestamp')">
              Date
              <component :is="sortIcon('timestamp')" v-if="sortBy === 'timestamp'" />
            </button>
          </th>
          <th scope="col"><span class="sr-only">Details</span></th>
        </tr>
      </thead>
      <tbody>
        <template v-for="entry in entries" :key="entry.id">
          <tr :class="['history-row', `kind-${eventKind(entry)}`]">
            <td data-label="Event">
              <span class="event-badge">
                <component :is="EVENT_ICONS[eventKind(entry)] ?? PhInfo" class="event-icon" />
                {{ eventLabel(entry.eventType) }}
              </span>
            </td>
            <th scope="row" data-label="Book">
              <RouterLink v-if="bookId(entry)" :to="`/audiobooks/${bookId(entry)}`">
                {{ bookTitle(entry) }}
              </RouterLink>
              <span v-else>{{ bookTitle(entry) }}</span>
            </th>
            <td data-label="Release" class="release">{{ entry.sourceTitle || '' }}</td>
            <td data-label="Indexer">{{ facts(entry)?.indexer || '' }}</td>
            <td data-label="Quality">{{ facts(entry)?.quality || '' }}</td>
            <td data-label="Size">{{ formatSize(facts(entry)?.size) }}</td>
            <td data-label="Date">
              <time :datetime="entry.timestamp" :title="fullDate(entry.timestamp)">
                {{ shortDate(entry.timestamp) }}
              </time>
            </td>
            <td>
              <button
                type="button"
                class="details-btn"
                :aria-expanded="openId === entry.id"
                :aria-controls="`history-details-${entry.id}`"
                @click="openId = openId === entry.id ? null : entry.id"
              >
                Details<span class="sr-only">
                  of {{ eventLabel(entry.eventType) }}, {{ bookTitle(entry) }}</span
                >
              </button>
            </td>
          </tr>
          <tr v-if="openId === entry.id" :id="`history-details-${entry.id}`" class="details-row">
            <td colspan="8">
              <dl class="details">
                <template v-for="[name, value] in details(entry)" :key="name">
                  <dt>{{ name }}</dt>
                  <dd>{{ value }}</dd>
                </template>
              </dl>
            </td>
          </tr>
        </template>
      </tbody>
    </table>

    <nav v-if="total > PAGE_SIZE" class="history-pages" aria-label="History pages">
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
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import {
  PhArrowClockwise,
  PhCaretDown,
  PhCaretUp,
  PhCheckCircle,
  PhClockCounterClockwise,
  PhDownloadSimple,
  PhInfo,
  PhTrash,
  PhWarningCircle,
} from '@phosphor-icons/vue'
import { apiService } from '@/services/api'
import type { HistoryDownloadFacts, HistoryEntry } from '@/types'
import {
  HISTORY_FILTERS,
  eventKind,
  eventLabel,
  formatSize,
  type HistoryFilter,
} from '@/utils/historyEvents'
import { logger } from '@/utils/logger'

const PAGE_SIZE = 50
const SEARCH_DELAY_MS = 350

const entries = ref<HistoryEntry[]>([])
const downloads = ref<Record<string, HistoryDownloadFacts>>({})
const total = ref(0)
const page = ref(0)
const loading = ref(false)
const error = ref('')
const filter = ref<HistoryFilter>('main')
const indexer = ref('')
const search = ref('')
const indexers = ref<string[]>([])
const clients = ref<Record<string, string>>({})
const openId = ref<number | null>(null)
type SortColumn = 'timestamp' | 'eventtype'
const sortBy = ref<SortColumn>('timestamp')
const sortDirection = ref<'asc' | 'desc'>('desc')

// Sonarr's coloured event icons.
const EVENT_ICONS: Record<string, typeof PhInfo> = {
  grabbed: PhDownloadSimple,
  imported: PhCheckCircle,
  failed: PhWarningCircle,
  deleted: PhTrash,
}

function sortOn(column: SortColumn) {
  if (sortBy.value === column) {
    sortDirection.value = sortDirection.value === 'asc' ? 'desc' : 'asc'
  } else {
    sortBy.value = column
    sortDirection.value = column === 'timestamp' ? 'desc' : 'asc'
  }
}

const sortIcon = (column: SortColumn) =>
  sortBy.value === column && sortDirection.value === 'asc' ? PhCaretUp : PhCaretDown
const ariaSort = (column: SortColumn) =>
  sortBy.value !== column ? 'none' : sortDirection.value === 'asc' ? 'ascending' : 'descending'

const pageCount = computed(() => Math.max(1, Math.ceil(total.value / PAGE_SIZE)))
const summary = computed(() =>
  total.value === 0
    ? 'No events.'
    : `${total.value} event${total.value === 1 ? '' : 's'}, page ${page.value + 1} of ${pageCount.value}.`,
)

const facts = (entry: HistoryEntry) =>
  entry.downloadId ? downloads.value[entry.downloadId.toUpperCase()] : undefined
const bookId = (entry: HistoryEntry) => entry.audiobookId ?? facts(entry)?.audiobookId ?? null
const bookTitle = (entry: HistoryEntry) =>
  entry.audiobookTitle || entry.sourceTitle || 'Unknown book'

// The server stores UTC times without saying so; read alone they would count as local time.
const asDate = (value: string) => new Date(/[zZ]|[+-]\d\d:?\d\d$/.test(value) ? value : `${value}Z`)
const shortDate = (value: string) =>
  asDate(value).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
const fullDate = (value: string) => asDate(value).toLocaleString()

function details(entry: HistoryEntry): [string, string][] {
  const download = facts(entry)
  const rows: [string, string | null | undefined][] = [
    ['Event', eventLabel(entry.eventType)],
    ['When', fullDate(entry.timestamp)],
    ['Release', entry.sourceTitle],
    ['Indexer', download?.indexer],
    ['Quality', download?.quality],
    ['Size', formatSize(download?.size)],
    ['Download type', download?.protocol],
    ['Download client', entry.downloadClientId ? clients.value[entry.downloadClientId] : null],
    ['Message', entry.message],
    ['Problem', entry.error && entry.error !== entry.message ? entry.error : null],
  ]
  return rows.filter((row): row is [string, string] => !!row[1])
}

let request = 0

async function load() {
  const current = ++request
  loading.value = true
  error.value = ''
  const chosen = HISTORY_FILTERS.find((option) => option.value === filter.value)
  try {
    const result = await apiService.getHistoryPage({
      limit: PAGE_SIZE,
      offset: page.value * PAGE_SIZE,
      eventTypes: chosen?.eventTypes,
      outcome: filter.value === 'failed' ? 'Failed' : undefined,
      indexer: indexer.value || undefined,
      search: search.value,
      sortBy: sortBy.value,
      sortDirection: sortDirection.value,
    })
    if (current !== request) return
    entries.value = result.history
    downloads.value = Object.fromEntries(
      Object.entries(result.downloads ?? {}).map(([id, value]) => [id.toUpperCase(), value]),
    )
    total.value = result.total
  } catch (caught) {
    if (current !== request) return
    error.value = `The history could not be loaded. ${caught instanceof Error ? caught.message : ''}`
  } finally {
    if (current === request) loading.value = false
  }
}

function reload() {
  openId.value = null
  if (page.value !== 0) page.value = 0
  else void load()
}

watch([filter, indexer, sortBy, sortDirection], reload)
watch(page, () => {
  openId.value = null
  void load()
})
let searchTimer: ReturnType<typeof setTimeout> | undefined
watch(search, () => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(reload, SEARCH_DELAY_MS)
})

onMounted(async () => {
  void load()
  try {
    const [names, configured] = await Promise.all([
      apiService.getHistoryIndexers(),
      apiService.getDownloadClientConfigurations(),
    ])
    indexers.value = names
    clients.value = Object.fromEntries(configured.map((client) => [client.id, client.name]))
  } catch (caught) {
    logger.debug('History filters could not be filled', caught)
  }
})
</script>

<style scoped>
.history-view {
  padding: 1em;
  color: #e6eef8;
}

.page-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1rem;
  margin-bottom: 1.5rem;
}

.page-header h1 {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0;
  color: white;
  font-size: 2rem;
  font-weight: 500;
}

.page-header h1 svg {
  width: 32px;
  height: 32px;
  color: #90caf9;
}

.history-filters {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-bottom: 1rem;
}

.history-filters label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: #ccc;
  font-size: 0.85rem;
}

.history-search {
  flex: 1 1 220px;
}

.history-filters select,
.history-filters input {
  min-height: 40px;
  padding: 8px 10px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: #333;
  color: #fff;
  font-size: 0.95rem;
}

.history-filters select:focus-visible,
.history-filters input:focus-visible,
.details-btn:focus-visible {
  outline: 2px solid #90caf9;
  outline-offset: 2px;
}

.history-error {
  color: #ffb74d;
}

.history-empty {
  color: #ccc;
}

.history-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.9rem;
}

.history-table th,
.history-table td {
  padding: 10px 8px;
  border-bottom: 1px solid #333;
  text-align: left;
  vertical-align: top;
}

.history-table thead th {
  color: #aaa;
  font-weight: 500;
}

.history-table tbody th {
  font-weight: 500;
}

.history-table a {
  color: #90caf9;
}

.release {
  max-width: 340px;
  overflow-wrap: anywhere;
  color: #ccc;
}

.event-badge {
  display: inline-block;
  padding: 2px 8px;
  border-left: 4px solid #777;
  border-radius: 4px;
  background-color: rgba(255, 255, 255, 0.06);
  white-space: nowrap;
}

.kind-grabbed .event-badge {
  border-left-color: #64b5f6;
}

.kind-imported .event-badge {
  border-left-color: #66bb6a;
}

.kind-failed .event-badge {
  border-left-color: #ef5350;
}

.kind-deleted .event-badge {
  border-left-color: #ffb74d;
}

.sort-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.event-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.event-icon {
  width: 16px;
  height: 16px;
}

.kind-grabbed .event-icon {
  color: #5d9cec;
}

.kind-imported .event-icon {
  color: #27c24c;
}

.kind-failed .event-icon {
  color: #f05050;
}

.kind-deleted .event-icon {
  color: #ffa500;
}

.details-btn {
  min-height: 36px;
  padding: 6px 12px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: transparent;
  color: #e6eef8;
  cursor: pointer;
}

.details-row td {
  background-color: #1f1f1f;
}

.details {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 6px 16px;
  margin: 0;
}

.details dt {
  color: #aaa;
}

.details dd {
  margin: 0;
  overflow-wrap: anywhere;
}

.history-pages {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  margin-top: 1rem;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
}

/* A row becomes a card on a phone, each value with its column's name */
@media (max-width: 768px) {
  .history-table thead {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
  }

  .history-table,
  .history-table tbody,
  .history-table tr,
  .history-table th,
  .history-table td {
    display: block;
    width: 100%;
  }

  .history-row {
    padding: 8px 0;
    border-bottom: 1px solid #333;
  }

  .history-table th,
  .history-table td {
    padding: 3px 0;
    border: none;
  }

  .history-table td[data-label]:not(:empty)::before {
    content: attr(data-label) ': ';
    color: #aaa;
  }

  .history-table td[data-label]:empty {
    display: none;
  }

  .release {
    max-width: none;
  }
}
</style>
