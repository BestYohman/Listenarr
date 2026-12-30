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
  <FormRow :label="label" :label-for="id" :help="help">
    <div class="folder-field">
      <input
        :id="id"
        v-model="path"
        :disabled="disabled"
        type="text"
        placeholder="No folder chosen"
        autocomplete="off"
        spellcheck="false"
      />
      <button
        type="button"
        class="btn btn-secondary browse-button"
        :data-testid="`${id}-browse`"
        :disabled="disabled"
        :aria-label="`Browse: ${label}`"
        @click="browsing = true"
      >
        <PhFolder aria-hidden="true" /> Browse
      </button>
    </div>
    <FolderBrowserModal
      v-if="browsing"
      :visible="true"
      :model-value="path"
      :show-input="false"
      @update:model-value="(chosen: string | null) => (path = chosen ?? path)"
      @close="browsing = false"
    />
  </FormRow>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import { PhFolder } from '@phosphor-icons/vue'
import FolderBrowserModal from '@/components/feedback/FolderBrowserModal.vue'
import FormRow from '@/components/settings/FormRow.vue'

defineProps<{ id: string; label: string; help?: string; disabled?: boolean }>()
const path = defineModel<string>({ required: true })
const browsing = ref(false)
</script>

<style scoped>
.folder-field {
  display: flex;
  gap: 0.5rem;
  align-items: stretch;
}

.folder-field input {
  flex: 1;
  min-width: 0;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
  font-family: inherit;
}

.folder-field input:focus {
  outline: none;
  border-color: var(--brand-500);
  box-shadow: 0 0 0 3px rgba(77, 171, 247, 0.1);
}

.browse-button {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  white-space: nowrap;
}
</style>
