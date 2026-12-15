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
    <h3><PhRecycle /> Replaced Copies</h3>
    <div class="form-body">
      <FormRow
        label="Recycle bin folders"
        label-for="recycle-bin-paths"
        help="When a better copy replaces a book, the old one is moved to a Listenarr folder inside one of these. Enter one folder per line. With several, the one on the same drive as the book is used. Leave empty to keep old copies hidden beside each book."
      >
        <textarea
          id="recycle-bin-paths"
          v-model="paths"
          rows="3"
          spellcheck="false"
          placeholder="F:\Books\_Deleted"
        />
      </FormRow>

      <FormRow
        label="Days to keep replaced copies"
        label-for="recycle-bin-days"
        help="Older ones are deleted for good. 0 keeps them forever. Only copies Listenarr put there are ever deleted."
      >
        <input id="recycle-bin-days" v-model.number="days" type="number" min="0" max="3650" />
      </FormRow>

      <div class="save-row">
        <button type="button" class="btn btn-primary" :disabled="saving || !loaded" @click="save">
          {{ saving ? 'Saving...' : 'Save replaced copy settings' }}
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
import { PhRecycle } from '@phosphor-icons/vue'
import FormRow from '@/components/settings/FormRow.vue'
import { apiService } from '@/services/api'

const paths = ref('')
const days = ref<number | ''>(0)
const loaded = ref(false)
const saving = ref(false)
const failed = ref(false)
const message = ref('')

const show = (settings: { recycleBinPaths: string[]; recycleBinCleanupDays: number }) => {
  paths.value = settings.recycleBinPaths.join('\n')
  days.value = settings.recycleBinCleanupDays
}

const report = (text: string, isError = false) => {
  message.value = text
  failed.value = isError
}

const errorText = (error: unknown): string => {
  const body = (error as { body?: unknown })?.body
  if (typeof body === 'string') {
    try {
      const parsed = JSON.parse(body) as { message?: string }
      if (parsed.message) return parsed.message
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

const save = async () => {
  saving.value = true
  report('')
  try {
    show(
      await apiService.saveUpgradeSettings({
        recycleBinPaths: paths.value
          .split(/\r?\n/)
          .map((path) => path.trim())
          .filter(Boolean),
        recycleBinCleanupDays: Number(days.value) || 0,
      }),
    )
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
  background-color: #1a1a1a;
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
