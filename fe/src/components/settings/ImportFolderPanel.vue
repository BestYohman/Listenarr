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
    <h3><PhFolderOpen aria-hidden="true" /> {{ title }}</h3>
    <div class="form-body">
      <p class="section-help">{{ intro }}</p>
      <slot />

      <div class="save-row">
        <button
          type="button"
          class="btn btn-primary"
          :data-testid="`save-${testId}`"
          :disabled="!folder.loaded.value"
          :aria-disabled="folder.saving.value"
          @click="folder.save"
        >
          {{ folder.saving.value ? 'Saving...' : saveLabel }}
        </button>
        <span
          role="status"
          aria-live="polite"
          :class="['save-message', { error: folder.failed.value }]"
          >{{ folder.message.value }}</span
        >
      </div>

      <template v-if="folder.watching.value">
        <h4>Last check</h4>
        <p class="section-help" :data-testid="`${testId}-summary`">{{ folder.summary.value }}</p>
        <ul v-if="folder.found.value?.items.length" class="found">
          <li v-for="(item, index) in folder.found.value.items" :key="index">
            <div>
              {{ item.name }} <span class="found-message">{{ item.message }}</span>
            </div>
            <button
              v-if="item.chooseId"
              type="button"
              class="btn btn-secondary"
              :aria-label="`Choose the book for ${item.name}`"
              @click="emit('choose', item)"
            >
              Choose the book
            </button>
          </li>
        </ul>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { PhFolderOpen } from '@phosphor-icons/vue'
import type { useImportFolder } from '@/composables/useImportFolder'
import type { WatchedFolderItem } from '@/types'

defineProps<{
  title: string
  intro: string
  saveLabel: string
  testId: string
  folder: ReturnType<typeof useImportFolder>
}>()
const emit = defineEmits<{ choose: [item: WatchedFolderItem] }>()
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

h4 {
  margin: 1.5rem 0 0.5rem;
  color: #fff;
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
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.6rem 0;
  border-top: 1px solid #333;
  overflow-wrap: anywhere;
}

.found li > div {
  flex: 1 1 16rem;
}

.found-message {
  display: block;
  color: #adb5bd;
}
</style>
