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
    <h3><PhRecycle /> Upgrades and Replaced Copies</h3>
    <div class="form-body">
      <FormRow
        label="Recycle bin folders"
        label-for="recycle-bin-paths"
        help="When a better copy replaces a book, the old one is moved to a Listenarr folder inside one of these. Enter one folder per line. With several, the one on the same drive as the book is used. Leave empty to keep old copies hidden beside each book."
      >
        <textarea
          id="recycle-bin-paths"
          v-model="paths"
          :disabled="!loaded"
          rows="3"
          spellcheck="false"
          placeholder="F:\_Deleted"
        />
      </FormRow>

      <FormRow
        label="Days to keep replaced copies"
        label-for="recycle-bin-days"
        help="Older ones are deleted for good. 0 keeps them forever. Only copies Listenarr put there are ever deleted."
      >
        <input
          id="recycle-bin-days"
          v-model.number="days"
          :disabled="!loaded"
          type="number"
          min="0"
          max="3650"
          step="1"
        />
      </FormRow>

      <FormRow
        label="Pause upgrades at this many active downloads"
        label-for="max-active-downloads"
        help="Scheduled searches stop looking for better copies while this many downloads are active, so a large library is not fetched all at once. 0 means no limit."
      >
        <input
          id="max-active-downloads"
          v-model.number="maxActive"
          :disabled="!loaded"
          type="number"
          min="0"
          max="100"
          step="1"
        />
      </FormRow>

      <FormRow
        label="Pause new books at this many active downloads"
        label-for="max-active-missing"
        help="The same for monitored books you do not have yet, such as a whole series or an imported list. The rest wait for the next scheduled search. 0 means no limit."
      >
        <input
          id="max-active-missing"
          v-model.number="maxMissing"
          :disabled="!loaded"
          type="number"
          min="0"
          max="100"
          step="1"
        />
      </FormRow>

      <div class="save-row">
        <button
          type="button"
          class="btn btn-primary"
          :disabled="!loaded"
          :aria-disabled="saving"
          @click="save()"
        >
          {{ saving ? 'Saving...' : 'Save upgrade settings' }}
        </button>
        <span role="status" aria-live="polite" :class="['save-message', { error: failed }]">{{
          message
        }}</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { PhRecycle } from '@phosphor-icons/vue'
import FormRow from '@/components/settings/FormRow.vue'
import { apiService } from '@/services/api'
import type { UpgradeSettings } from '@/types'

const paths = ref('')
const days = ref<number | ''>(0)
const maxActive = ref<number | ''>(5)
const maxMissing = ref<number | ''>(10)
const stored = ref({ days: 0, maxActive: 5, maxMissing: 10 })
// Settings kept in the same file but edited elsewhere (stalled torrents, on the Clients tab) go back unchanged
const others = ref<Pick<UpgradeSettings, 'stalledGiveUpHours' | 'stalledPartialGiveUpHours'>>({
  stalledGiveUpHours: 6,
  stalledPartialGiveUpHours: 24,
})
const saved = ref('')
const loaded = ref(false)
const saving = ref(false)
const failed = ref(false)
const message = ref('')

const entered = computed<UpgradeSettings>(() => ({
  ...others.value,
  recycleBinPaths: paths.value
    .split(/\r?\n/)
    .map((path) => path.trim())
    .filter(Boolean),
  // An emptied box is not a 0, which would mean forever and no limit.
  recycleBinCleanupDays: days.value === '' ? stored.value.days : Number(days.value) || 0,
  maxActiveDownloads:
    maxActive.value === '' ? stored.value.maxActive : Number(maxActive.value) || 0,
  maxActiveMissingDownloads:
    maxMissing.value === '' ? stored.value.maxMissing : Number(maxMissing.value) || 0,
}))

const isChanged = computed(() => loaded.value && JSON.stringify(entered.value) !== saved.value)

const show = (settings: UpgradeSettings) => {
  others.value = {
    stalledGiveUpHours: settings.stalledGiveUpHours,
    stalledPartialGiveUpHours: settings.stalledPartialGiveUpHours,
  }
  paths.value = settings.recycleBinPaths.join('\n')
  days.value = settings.recycleBinCleanupDays
  maxActive.value = settings.maxActiveDownloads
  maxMissing.value = settings.maxActiveMissingDownloads
  stored.value = {
    days: settings.recycleBinCleanupDays,
    maxActive: settings.maxActiveDownloads,
    maxMissing: settings.maxActiveMissingDownloads,
  }
  saved.value = JSON.stringify(entered.value)
}

const report = (text: string, isError = false) => {
  message.value = text
  failed.value = isError
}

const errorText = (error: unknown): string => {
  const body = (error as { body?: unknown })?.body
  if (typeof body === 'string') {
    try {
      const parsed = JSON.parse(body) as { message?: string; errors?: unknown }
      if (parsed.message) return parsed.message
      if (parsed.errors) return 'Enter whole numbers for the days and the number of downloads.'
    } catch {
      // Not JSON, so fall through to the general message.
    }
  }
  return 'The settings could not be saved. Check that each folder exists and is outside your library.'
}

onMounted(async () => {
  try {
    show(await apiService.getUpgradeSettings())
    loaded.value = true
  } catch {
    report('These settings could not be loaded. Refresh the page to try again.', true)
  }
})

const save = async (announce = true): Promise<string | null> => {
  if (saving.value) return null
  saving.value = true
  report('')
  try {
    // The Clients tab may have saved the stalled torrent limits since this page loaded
    const latest = await apiService.getUpgradeSettings()
    others.value = {
      stalledGiveUpHours: latest.stalledGiveUpHours,
      stalledPartialGiveUpHours: latest.stalledPartialGiveUpHours,
    }
    show(await apiService.saveUpgradeSettings(entered.value))
    if (announce) report('Saved.')
    return null
  } catch (error) {
    const problem = errorText(error)
    report(problem, true)
    return problem
  } finally {
    saving.value = false
  }
}

/**
 * Save only when something was changed, for the page's own Save. Returns what went wrong, or null. The
 * page says when it worked, so that is not announced here as well.
 */
const saveChanges = async () => (isChanged.value ? save(false) : null)

defineExpose({ saveChanges })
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

textarea,
input {
  width: 100%;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
  font-family: inherit;
}

textarea {
  resize: vertical;
}

textarea:focus,
input:focus {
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
</style>
