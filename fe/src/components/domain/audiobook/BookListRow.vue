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
  <li class="list-row" :data-status="row.status">
    <div class="row-head">
      <div class="row-book">
        <h3>{{ row.title }}</h3>
        <p>{{ row.author || 'No author' }}{{ seriesText }}</p>
      </div>
      <span class="row-status">{{ statusText }}</span>
    </div>

    <p v-if="row.note" class="row-note">{{ row.note }}</p>

    <p v-if="row.match && row.status !== 'choose'" class="row-match">
      {{ describe(row.match) }}
    </p>

    <ul v-if="row.status === 'choose'" class="candidates" :aria-label="`Choices for ${row.title}`">
      <li v-for="candidate in row.candidates" :key="candidate.asin">
        <button type="button" class="candidate" :disabled="busy" @click="emit('pick', candidate)">
          <strong>{{ candidate.title }}</strong>
          <span>{{ describe(candidate) }}</span>
        </button>
      </li>
    </ul>

    <form v-if="isOpen" class="row-search" @submit.prevent="emit('search', title, author)">
      <label>
        Title
        <input v-model="title" type="text" required />
      </label>
      <label>
        Author
        <input v-model="author" type="text" />
      </label>
      <button type="submit" class="row-btn" :disabled="busy || !title.trim()">Search again</button>
      <button type="button" class="row-btn" :disabled="busy" @click="emit('skip')">
        Leave out<span class="sr-only"> {{ row.title }}</span>
      </button>
    </form>

    <button
      v-else-if="row.status === 'ready'"
      type="button"
      class="row-btn"
      :disabled="busy"
      @click="emit('reconsider')"
    >
      Not this one<span class="sr-only">, {{ row.title }}</span>
    </button>
  </li>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import type { SearchResult } from '@/types'
import type { BookListRow, BookListStatus } from '@/stores/bookListImport'
import { catalogueDurationSeconds } from '@/utils/matching/confidence'
import { isAbridgedFormat } from '@/utils/textUtils'

const props = defineProps<{
  row: BookListRow
  /** The list is being looked up or added, so its rows can't be changed. */
  busy: boolean
}>()
const emit = defineEmits<{
  pick: [match: SearchResult]
  search: [title: string, author: string]
  reconsider: []
  skip: []
}>()

const title = ref(props.row.title)
const author = ref(props.row.author)
const isOpen = computed(() => ['choose', 'missing', 'skipped'].includes(props.row.status))

const STATUS_TEXT: Record<BookListStatus, string> = {
  waiting: 'Waiting',
  ready: 'Found',
  choose: 'Choose one',
  missing: 'Not found',
  owned: 'Already in your library',
  added: 'Added',
  failed: 'Not added',
  skipped: 'Left out',
}
const statusText = computed(() => STATUS_TEXT[props.row.status])
const seriesText = computed(() => {
  if (!props.row.series) return ''
  return `, ${props.row.series}${props.row.number ? ` ${props.row.number}` : ''}`
})

const namesOf = (people: { name?: string }[] | undefined) =>
  (people ?? [])
    .map(({ name }) => name)
    .filter(Boolean)
    .slice(0, 3)
    .join(', ')

function describe(result: SearchResult): string {
  const seconds = catalogueDurationSeconds(result)
  const narrators = namesOf(result.narrators)
  return [
    result.title === props.row.title ? result.subtitle : result.title,
    namesOf(result.authors),
    narrators && `read by ${narrators}`,
    seconds && `${Math.floor(seconds / 3600)}h ${Math.round((seconds % 3600) / 60)}m`,
    isAbridgedFormat((result as { bookFormat?: string }).bookFormat ?? '') && 'abridged',
    result.releaseDate?.slice(0, 4),
    result.asin,
  ]
    .filter(Boolean)
    .join(' · ')
}
</script>

<style scoped>
.list-row {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
  padding: 12px 14px;
  border: 1px solid #3a3a3a;
  border-radius: 6px;
  background-color: #252525;
}

.row-head {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
}

.row-book h3 {
  margin: 0;
  color: #fff;
  font-size: 1rem;
}

.row-book p,
.row-note,
.row-match {
  margin: 2px 0 0;
  color: #ccc;
  font-size: 0.875rem;
}

.row-note {
  color: #ffb74d;
}

.row-status {
  flex-shrink: 0;
  color: #90caf9;
  font-size: 0.875rem;
}

.candidates {
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: 100%;
  margin: 0;
  padding: 0;
  list-style: none;
}

.candidate {
  display: flex;
  flex-direction: column;
  gap: 2px;
  width: 100%;
  padding: 10px 12px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: #1f1f1f;
  color: #eee;
  font-size: 0.9rem;
  text-align: left;
  cursor: pointer;
}

.candidate span {
  color: #bbb;
  font-size: 0.85rem;
}

.row-search {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 8px;
  width: 100%;
}

.row-search label {
  display: flex;
  flex: 1 1 180px;
  flex-direction: column;
  gap: 4px;
  color: #ccc;
  font-size: 0.8rem;
}

.row-search input {
  min-height: 40px;
  padding: 8px 10px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: #333;
  color: #fff;
  font-size: 0.95rem;
}

.row-btn {
  min-height: 40px;
  padding: 8px 14px;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: transparent;
  color: #e6eef8;
  cursor: pointer;
}

.candidate:hover:not(:disabled),
.row-btn:hover:not(:disabled) {
  border-color: #90caf9;
}

.candidate:focus-visible,
.row-btn:focus-visible,
.row-search input:focus-visible {
  outline: 2px solid #90caf9;
  outline-offset: 2px;
}

.candidate:disabled,
.row-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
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
