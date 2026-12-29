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
  <div class="form-section">
    <h3><PhFolderOpen aria-hidden="true" /> Watched Folder</h3>
    <div class="form-body">
      <p class="section-help">
        For books you download yourself. Listenarr checks this folder every 2 minutes. A finished
        book that matches one you are missing is imported like any other download. Everything else
        is left alone.
      </p>

      <FormRow
        label="Folder to watch"
        label-for="watched-folder"
        help="The folder as this computer sees it, such as H:\Downloads. Leave it empty to turn this off."
      >
        <input
          id="watched-folder"
          v-model="folder"
          :disabled="!loaded"
          type="text"
          autocomplete="off"
          spellcheck="false"
        />
      </FormRow>

      <FormRow
        label="Delete downloads after import"
        label-for="watched-folder-delete"
        help="Deletes a book from this folder once every audio file in it is in your library. Leave this off if torrents you added yourself seed from here."
      >
        <input
          id="watched-folder-delete"
          v-model="deleteImported"
          :disabled="!loaded"
          type="checkbox"
        />
      </FormRow>

      <div class="save-row">
        <button
          type="button"
          class="btn btn-primary"
          data-testid="save-watched-folder"
          :disabled="!loaded"
          :aria-disabled="saving"
          @click="save"
        >
          {{ saving ? 'Saving...' : 'Save watched folder' }}
        </button>
        <span role="status" aria-live="polite" :class="['save-message', { error: failed }]">{{
          message
        }}</span>
      </div>

      <template v-if="watching">
        <h4>Last check</h4>
        <p class="section-help" data-testid="watched-folder-summary">{{ summary }}</p>
        <ul v-if="found?.items.length" class="found">
          <li v-for="(item, index) in found.items" :key="index">
            {{ item.name }} <span class="found-message">{{ item.message }}</span>
          </li>
        </ul>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { PhFolderOpen } from '@phosphor-icons/vue'
import FormRow from '@/components/settings/FormRow.vue'
import { apiService } from '@/services/api'
import type { UpgradeSettings, WatchedFolderReport } from '@/types'

const folder = ref('')
const deleteImported = ref(false)
const watching = ref(false)
const found = ref<WatchedFolderReport | null>(null)
const loaded = ref(false)
const saving = ref(false)
const failed = ref(false)
const message = ref('')

const summary = computed(() => {
  if (!found.value?.checkedAt) return 'Not checked yet. The first check is within 2 minutes.'
  if (found.value.problem) return found.value.problem
  const time = new Date(found.value.checkedAt).toLocaleTimeString([], { timeStyle: 'short' })
  const count = found.value.items.length
  if (count === 0) return `Checked at ${time}. No audiobooks there.`
  return `Checked at ${time}. ${count} audiobook${count === 1 ? '' : 's'} listed below.`
})

const report = (text: string, isError = false) => {
  message.value = text
  failed.value = isError
}

const show = (settings: UpgradeSettings) => {
  folder.value = settings.watchedFolder ?? ''
  deleteImported.value = settings.deleteImportedFromWatchedFolder ?? false
  watching.value = folder.value !== ''
}

const loadFound = async () => {
  try {
    found.value = await apiService.getWatchedFolderReport()
  } catch {
    found.value = null
  }
}

onMounted(async () => {
  try {
    show(await apiService.getUpgradeSettings())
    loaded.value = true
  } catch {
    report('This setting could not be loaded. Refresh the page to try again.', true)
    return
  }
  if (watching.value) await loadFound()
})

const errorText = (error: unknown): string => {
  const body = (error as { body?: unknown })?.body
  try {
    const parsed = JSON.parse(typeof body === 'string' ? body : '') as { message?: string }
    if (parsed.message) return parsed.message
  } catch {
    // Not JSON, so fall through to the general message.
  }
  return 'The folder could not be saved. Check that it exists and is outside your library.'
}

const save = async () => {
  if (saving.value) return
  saving.value = true
  report('')
  try {
    // The same file holds other settings, so start from what is saved now
    const latest = await apiService.getUpgradeSettings()
    const saved = await apiService.saveUpgradeSettings({
      ...latest,
      watchedFolder: folder.value.trim(),
      deleteImportedFromWatchedFolder: deleteImported.value,
    })
    if (saved.watchedFolder !== latest.watchedFolder) found.value = null
    show(saved)
    report('Saved.')
  } catch (error) {
    report(errorText(error), true)
  } finally {
    saving.value = false
  }
}
</script>

<style scoped>
h3 {
  margin: 0 0 1.5rem 0;
  padding: 0.5rem 0;
  font-size: 1.2rem;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 0.625rem;
  color: #fff;
}

h4 {
  margin: 1.5rem 0 0.5rem;
  color: #fff;
}

h3 svg {
  color: var(--brand-500);
}

.form-body {
  padding: 1.25rem;
  border-radius: 6px;
  border: 1px solid #333;
  box-shadow: 0 4px 14px rgba(0, 0, 0, 0.6);
  background-color: #232323;
}

.section-help {
  margin: 0 0 1.25rem;
  color: #adb5bd;
}

input[type='checkbox'] {
  width: 1.25rem;
  height: 1.25rem;
  accent-color: var(--brand-500);
}

input[type='text'] {
  width: 100%;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
  font-family: inherit;
}

input[type='text']:focus {
  outline: none;
  border-color: var(--brand-500);
  box-shadow: 0 0 0 3px rgba(77, 171, 247, 0.1);
}

.save-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 1rem;
  margin-top: 1.25rem;
}

.save-message {
  color: #8ce99a;
}

.save-message.error {
  color: #ff8787;
}

.found {
  margin: 0;
  padding: 0;
  list-style: none;
}

.found li {
  padding: 0.6rem 0;
  border-top: 1px solid #333;
  overflow-wrap: anywhere;
}

.found-message {
  display: block;
  color: #adb5bd;
}
</style>
