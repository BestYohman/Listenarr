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
  <div class="book-list-view">
    <RouterLink class="back-link" to="/library-import">Back to Library Import</RouterLink>
    <h1>Import a List of Books</h1>
    <p class="intro">
      Adds the books named in a CSV file. Save a spreadsheet as CSV, with a Title and an Author column.
      Series, Number and ASIN are used when they are there. No files are copied or moved.
    </p>

    <section class="panel" aria-labelledby="list-file-heading">
      <h2 id="list-file-heading">1. Choose the list</h2>
      <input
        id="book-list-file"
        ref="fileInput"
        type="file"
        accept=".csv,.tsv,.txt,text/csv,text/plain"
        aria-label="CSV file with your books"
        :disabled="isBusy"
        @change="onFile"
      />
      <p v-if="fileError" class="problem" role="alert">{{ fileError }}</p>
      <p v-else-if="store.rows.length > 0">
        {{ store.fileName }}: {{ plural(store.rows.length, 'book') }}.
        <template v-if="store.duplicates > 0">
          {{ plural(store.duplicates, 'repeated line') }} left out.
        </template>
        <template v-if="store.untitled > 0">
          {{ plural(store.untitled, 'line') }} without a title left out.
        </template>
      </p>
      <button
        v-if="store.rows.length > 0"
        type="button"
        class="btn btn-secondary"
        :disabled="isBusy"
        @click="store.clear()"
      >
        Remove this list
      </button>
    </section>

    <template v-if="store.rows.length > 0">
      <section class="panel" aria-labelledby="list-find-heading">
        <h2 id="list-find-heading">2. Find the books</h2>
        <p>
          Looks each book up at Audible. Nothing is added yet. Keep this browser tab open; you can use
          the other pages of Listenarr meanwhile, and stop and go on whenever you like.
        </p>
        <button
          v-if="store.activity === 'finding'"
          type="button"
          class="btn btn-secondary"
          @click="store.stop()"
        >
          Stop
        </button>
        <button
          v-else
          type="button"
          class="btn btn-primary"
          :disabled="isBusy || store.counts.waiting === 0"
          data-testid="book-list-find"
          @click="store.find()"
        >
          {{
            store.counts.waiting === store.rows.length
              ? 'Find the books'
              : `Go on (${store.counts.waiting} left)`
          }}
        </button>
        <progress
          v-if="store.activity === 'finding'"
          :max="store.rows.length"
          :value="store.rows.length - store.counts.waiting"
          aria-label="Books looked up"
        ></progress>
      </section>

      <section class="panel" aria-labelledby="list-add-heading">
        <h2 id="list-add-heading">3. Add them</h2>
        <div class="add-options">
          <label>
            Folder
            <select v-model="rootFolderId" :disabled="isBusy">
              <option v-for="folder in rootFolders.folders" :key="folder.id" :value="folder.id">
                {{ folder.name || folder.path }}
              </option>
            </select>
          </label>
          <label>
            Quality profile
            <select v-model="qualityProfileId" :disabled="isBusy" data-testid="book-list-profile">
              <option :value="null" disabled>Select a quality profile</option>
              <option
                v-for="profile in configStore.qualityProfiles"
                :key="profile.id"
                :value="profile.id"
              >
                {{ profile.name }}{{ profile.isDefault ? ' (Default)' : '' }}
              </option>
            </select>
          </label>
          <label>
            Monitor
            <select v-model="monitored" :disabled="isBusy" data-testid="book-list-monitor">
              <option :value="false">No, only list them</option>
              <option :value="true">Yes, search for all of them</option>
            </select>
          </label>
        </div>
        <p>
          {{
            monitored
              ? 'Listenarr looks for every book added here and downloads what it finds. Settings, General limits how many at once.'
              : 'Nothing is downloaded. Turn on monitoring later for the books you want.'
          }}
        </p>
        <button
          v-if="store.activity === 'adding'"
          type="button"
          class="btn btn-secondary"
          @click="store.stop()"
        >
          Stop after this book
        </button>
        <button
          v-else
          type="button"
          class="btn btn-primary"
          :disabled="isBusy || store.counts.ready === 0 || qualityProfileId === null"
          data-testid="book-list-add"
          @click="add"
        >
          Add {{ plural(store.counts.ready, 'book') }}
        </button>
        <button
          v-if="store.counts.failed > 0"
          type="button"
          class="btn btn-secondary"
          :disabled="isBusy"
          @click="store.retryFailed()"
        >
          Try the failed ones again
        </button>
        <progress
          v-if="store.activity === 'adding'"
          :max="store.counts.added + store.counts.ready"
          :value="store.counts.added"
          aria-label="Books added"
        ></progress>
      </section>

      <p v-if="store.problem" class="problem" role="alert">{{ store.problem }}</p>
      <!-- Read out when the work starts and ends, not for every book -->
      <p class="sr-only" role="status">{{ announcement }}</p>

      <section aria-labelledby="list-books-heading">
        <h2 id="list-books-heading">Books</h2>
        <div class="filters" role="group" aria-label="Show books that are">
          <button
            v-for="filter in filters"
            :key="filter.status"
            type="button"
            class="filter"
            :aria-pressed="shown === filter.status"
            @click="show(filter.status)"
          >
            {{ filter.label }} ({{ store.counts[filter.status] }})
          </button>
        </div>
        <p v-if="searchError" class="problem" role="alert">{{ searchError }}</p>
        <p v-if="visibleRows.length === 0">No books here.</p>
        <ul class="rows">
          <BookListRow
            v-for="row in visibleRows"
            :key="row.id"
            :row="row"
            :busy="isBusy || searchingId !== null"
            @pick="store.pick(row, $event)"
            @reconsider="store.reconsider(row)"
            @skip="store.skip(row)"
            @search="(title, author) => searchAgain(row, title, author)"
          />
        </ul>
        <button
          v-if="rowsShown.length > visibleRows.length"
          type="button"
          class="btn btn-secondary"
          @click="limit += PAGE_SIZE"
        >
          Show more ({{ rowsShown.length - visibleRows.length }} left)
        </button>
      </section>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import BookListRow from '@/components/domain/audiobook/BookListRow.vue'
import { useBookListImportStore, type BookListStatus } from '@/stores/bookListImport'
import { useConfigurationStore } from '@/stores/configuration'
import { useRootFoldersStore } from '@/stores/rootFolders'

const PAGE_SIZE = 50

const store = useBookListImportStore()
const configStore = useConfigurationStore()
const rootFolders = useRootFoldersStore()

const fileInput = ref<HTMLInputElement | null>(null)
const fileError = ref('')
const searchError = ref('')
const searchingId = ref<number | null>(null)
const rootFolderId = ref<number | null>(null)
const qualityProfileId = ref<number | null>(null)
// A monitored book is downloaded, so a whole list never starts that by itself
const monitored = ref(false)
const shown = ref<BookListStatus>('choose')
const limit = ref(PAGE_SIZE)

const filters: { status: BookListStatus; label: string }[] = [
  { status: 'choose', label: 'Choose one' },
  { status: 'missing', label: 'Not found' },
  { status: 'ready', label: 'Found' },
  { status: 'added', label: 'Added' },
  { status: 'owned', label: 'Already in your library' },
  { status: 'failed', label: 'Not added' },
  { status: 'skipped', label: 'Left out' },
  { status: 'waiting', label: 'Waiting' },
]

const isBusy = computed(() => store.activity !== 'idle')
const rowsShown = computed(() => store.rows.filter((row) => row.status === shown.value))
const visibleRows = computed(() => rowsShown.value.slice(0, limit.value))
const announcement = computed(() => {
  if (store.activity === 'finding') return 'Looking the books up.'
  if (store.activity === 'adding') return 'Adding the books.'
  const { ready, choose, missing, added } = store.counts
  return `${ready} found, ${choose} to choose, ${missing} not found, ${added} added.`
})

const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`

function show(status: BookListStatus) {
  shown.value = status
  limit.value = PAGE_SIZE
}

async function onFile() {
  const file = fileInput.value?.files?.[0]
  if (!file) return
  fileError.value = ''
  try {
    store.load(await file.text(), file.name)
    show('waiting')
  } catch (error) {
    fileError.value = error instanceof Error ? error.message : 'The file could not be read.'
  } finally {
    // So that the same file can be chosen again after it was changed
    if (fileInput.value) fileInput.value.value = ''
  }
}

async function add() {
  if (qualityProfileId.value === null) return
  await store.add({
    qualityProfileId: qualityProfileId.value,
    rootFolderPath: rootFolders.folders.find((folder) => folder.id === rootFolderId.value)?.path,
    monitored: monitored.value,
  })
}

async function searchAgain(row: (typeof store.rows)[number], title: string, author: string) {
  searchError.value = ''
  searchingId.value = row.id
  try {
    await store.searchAgain(row, title, author)
    show(row.status)
  } catch (error) {
    searchError.value = `The search failed. ${error instanceof Error ? error.message : ''}`
  } finally {
    searchingId.value = null
  }
}

onMounted(async () => {
  store.restore()
  await Promise.all([rootFolders.load(), configStore.loadQualityProfiles()])
  rootFolderId.value =
    (rootFolders.folders.find((folder) => folder.isDefault) ?? rootFolders.folders[0])?.id ?? null
  qualityProfileId.value =
    configStore.qualityProfiles.find((profile) => profile.isDefault)?.id ?? null
})
</script>

<style scoped>
.book-list-view {
  display: flex;
  flex-direction: column;
  gap: 16px;
  max-width: 960px;
  padding: 1.5rem;
  color: #e6eef8;
}

.book-list-view h1,
.book-list-view h2,
.book-list-view p {
  margin: 0;
}

.book-list-view h2 {
  font-size: 1.1rem;
}

.back-link {
  color: #90caf9;
}

.intro,
.panel p {
  color: #ccc;
  line-height: 1.5;
}

.panel {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  padding: 16px;
  border: 1px solid #3a3a3a;
  border-radius: 8px;
  background-color: #222;
}

.panel progress {
  width: 100%;
  height: 10px;
}

.add-options {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
}

.add-options label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: #ccc;
  font-size: 0.85rem;
}

.add-options select {
  min-height: 40px;
  padding: 8px 10px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: #333;
  color: #fff;
  font-size: 0.95rem;
}

.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin: 12px 0;
}

.filter {
  min-height: 40px;
  padding: 8px 12px;
  border: 1px solid #555;
  border-radius: 20px;
  background-color: transparent;
  color: #e6eef8;
  cursor: pointer;
}

.filter[aria-pressed='true'] {
  border-color: #1976d2;
  background-color: #1976d2;
  color: #fff;
}

.filter:focus-visible,
.add-options select:focus-visible {
  outline: 2px solid #90caf9;
  outline-offset: 2px;
}

.rows {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 12px 0;
  padding: 0;
  list-style: none;
}

.problem {
  color: #ffb74d;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
}
</style>
