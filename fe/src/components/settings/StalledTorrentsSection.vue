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
    <h3><PhHourglassHigh aria-hidden="true" /> Stalled Torrents</h3>
    <div class="form-body">
      <p class="section-help">
        A stalled torrent that stays stuck this long is removed from the download client, its
        release is blocklisted and Listenarr looks for another. What it downloaded stays in the
        client's download folder.
      </p>

      <FormRow
        label="Give up on a torrent with nothing downloaded after (hours)"
        label-for="stalled-nothing-hours"
        help="For a torrent that has received nothing at all. 0 never gives up."
      >
        <input
          id="stalled-nothing-hours"
          v-model.number="nothingHours"
          :disabled="!loaded"
          type="number"
          min="0"
          max="720"
          step="1"
        />
      </FormRow>

      <FormRow
        label="Give up on a partly downloaded torrent after (hours)"
        label-for="stalled-partial-hours"
        help="For a torrent stuck partway with no seeders connected. The clock starts again whenever new data arrives. 0 never gives up."
      >
        <input
          id="stalled-partial-hours"
          v-model.number="partialHours"
          :disabled="!loaded"
          type="number"
          min="0"
          max="720"
          step="1"
        />
      </FormRow>

      <div class="save-row">
        <button
          type="button"
          class="btn btn-primary"
          data-testid="save-stalled"
          :disabled="!loaded"
          :aria-disabled="saving"
          @click="save"
        >
          {{ saving ? 'Saving...' : 'Save stalled torrent settings' }}
        </button>
        <span role="status" aria-live="polite" :class="['save-message', { error: failed }]">{{
          message
        }}</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { PhHourglassHigh } from '@phosphor-icons/vue'
import FormRow from '@/components/settings/FormRow.vue'
import { apiService } from '@/services/api'

const nothingHours = ref<number | ''>(6)
const partialHours = ref<number | ''>(24)
const stored = ref({ nothing: 6, partial: 24 })
const loaded = ref(false)
const saving = ref(false)
const failed = ref(false)
const message = ref('')

const report = (text: string, isError = false) => {
  message.value = text
  failed.value = isError
}

const show = (nothing: number, partial: number) => {
  nothingHours.value = nothing
  partialHours.value = partial
  stored.value = { nothing, partial }
}

// An emptied box keeps the saved number, because 0 would mean never give up.
const hours = (entered: number | '', saved: number) =>
  entered === '' ? saved : Math.max(0, Math.round(Number(entered) || 0))

onMounted(async () => {
  try {
    const settings = await apiService.getUpgradeSettings()
    show(settings.stalledGiveUpHours, settings.stalledPartialGiveUpHours)
    loaded.value = true
  } catch {
    report('These settings could not be loaded. Refresh the page to try again.', true)
  }
})

const save = async () => {
  if (saving.value) return
  const nothing = hours(nothingHours.value, stored.value.nothing)
  const partial = hours(partialHours.value, stored.value.partial)
  if (nothing > 720 || partial > 720) {
    report('Enter a number of hours from 0 to 720.', true)
    return
  }

  saving.value = true
  report('')
  try {
    // The same file holds the upgrade settings from the General tab, so start from what is saved now
    const latest = await apiService.getUpgradeSettings()
    const saved = await apiService.saveUpgradeSettings({
      ...latest,
      stalledGiveUpHours: nothing,
      stalledPartialGiveUpHours: partial,
    })
    show(saved.stalledGiveUpHours, saved.stalledPartialGiveUpHours)
    report('Saved.')
  } catch {
    report('The settings could not be saved. Try again.', true)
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
