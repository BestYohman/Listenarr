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
<!-- Asks whether to add only the book or the rest of its series too. -->
<template>
  <div v-if="seriesList.length > 0" class="option-group" data-testid="series-choice">
    <label :for="selectId" class="form-label">Series</label>
    <select :id="selectId" v-model="selected" class="form-select" data-testid="series-select">
      <option value="book">Only this book</option>
      <optgroup v-for="(series, index) in seriesList" :key="series.name" :label="series.name">
        <option :value="`series:${index}`" :disabled="monitoredNames.has(series.name)">
          The whole series
        </option>
        <option :value="`monitor:${index}`" :disabled="monitoredNames.has(series.name)">
          The whole series, and new books as they appear
        </option>
      </optgroup>
    </select>
    <small class="form-help" data-testid="series-help" aria-live="polite">{{ help }}</small>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import type { AudiobookSeriesMembership } from '@/types'
import { apiService } from '@/services/api'
import { useAddSeries, type SeriesChoice, type SeriesScope } from '@/composables/useAddSeries'
import { normalizeSearchResultLanguage } from '@/utils/languageMapping'
import { logger } from '@/utils/logger'

const props = defineProps<{
  memberships?: AudiobookSeriesMembership[]
}>()
const choice = defineModel<SeriesChoice>({ required: true })

const selectId = useId()
const { isMonitored, region, language } = useAddSeries()

const seriesList = computed(() => {
  const list: { name: string; number?: string; asin?: string }[] = []
  for (const membership of props.memberships ?? []) {
    const name = membership.seriesName?.trim()
    if (!name || list.some((series) => series.name === name)) continue
    list.push({
      name,
      number: membership.seriesNumber?.trim() || undefined,
      asin: membership.seriesAsin?.trim() || undefined,
    })
  }
  return list
})

const selected = computed({
  get: () => {
    const index = seriesList.value.findIndex((series) => series.name === choice.value.seriesName)
    return choice.value.scope === 'book' || index < 0 ? 'book' : `${choice.value.scope}:${index}`
  },
  set: (value: string) => {
    const [scope, index] = value.split(':')
    const series = seriesList.value[Number(index)]
    choice.value =
      scope === 'book' || !series
        ? { scope: 'book' }
        : { scope: scope as SeriesScope, seriesName: series.name, seriesAsin: series.asin }
  },
})

// The names only: typing in another field of the book must not ask again.
const names = computed(() => seriesList.value.map((series) => series.name).join('\n'))
const monitoredNames = ref(new Set<string>())
let statusRequest = 0

watch(
  names,
  async () => {
    const request = ++statusRequest
    // A renamed series can't stay chosen
    if (choice.value.scope !== 'book' && selected.value === 'book') choice.value = { scope: 'book' }
    const monitored = new Set<string>()
    for (const { name } of seriesList.value) {
      try {
        if (await isMonitored(name)) monitored.add(name)
      } catch (error) {
        logger.debug('Could not read whether the series is monitored:', error)
      }
      if (request !== statusRequest) return
    }
    monitoredNames.value = monitored
  },
  { immediate: true },
)

/** Books of the chosen series at Audible; null while unknown, 0 if the series can't be found. */
const bookCount = ref<number | null>(null)
let countRequest = 0

watch(
  () => (choice.value.scope === 'book' ? undefined : choice.value.seriesName),
  async (name) => {
    const request = ++countRequest
    bookCount.value = null
    if (!name) return
    let count = 0
    try {
      const catalog = await apiService.getSeriesCatalog(name, region())
      const wanted = language()
      count = (catalog?.books ?? []).filter(
        (book) => wanted === 'all' || normalizeSearchResultLanguage(book.language) === wanted,
      ).length
    } catch (error) {
      logger.debug('Could not load the books of the series:', error)
    }
    if (request === countRequest) bookCount.value = count
  },
)

const help = computed(() => {
  if (choice.value.scope === 'book') {
    const monitored = seriesList.value.find((series) => monitoredNames.value.has(series.name))
    if (monitored)
      return `"${monitored.name}" is already monitored. Its books are added by themselves.`
    return seriesList.value
      .map(({ name, number }) => (number ? `Book ${number} of "${name}".` : `Part of "${name}".`))
      .join(' ')
  }
  if (bookCount.value === null) return 'Looking up the books of the series…'
  if (bookCount.value === 0) {
    return 'Audible lists no books for this series in your region and language, so nothing else can be added.'
  }
  const size = `The series has ${bookCount.value} book${bookCount.value === 1 ? '' : 's'}.`
  const rest =
    'Those you don’t have are added as wanted with this quality profile, in your default folder, and searched for in the background.'
  return choice.value.scope === 'monitor'
    ? `${size} ${rest} New ones are checked for once a day.`
    : `${size} ${rest}`
})
</script>

<style scoped>
/* As the other fields of the add window, whose styles do not reach into this component */
.option-group {
  margin: 2rem 0;
}

.form-label {
  display: block;
  margin-bottom: 0.5rem;
  color: white;
  font-weight: 500;
}

.form-select {
  width: 100%;
  padding: 0.75rem;
  border: 1px solid #555;
  border-radius: 6px;
  background-color: #333;
  color: white;
  font-size: 1rem;
}

.form-select:focus {
  outline: none;
  border-color: var(--brand-focus);
  box-shadow: 0 0 0 2px rgba(var(--brand-rgb), 0.2);
}

.form-help {
  display: block;
  margin-top: 0.5rem;
  color: #ccc;
  font-size: 0.85rem;
}
</style>
