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
  <div class="result-actions">
    <button
      :class="['btn', isAdded ? 'btn-success' : 'btn-primary']"
      :disabled="isAdded"
      @click="$emit('add')"
      :title="isAdded ? 'Already in library' : 'Add to library'"
    >
      <component :is="isAdded ? PhCheck : PhPlus" />
      {{ isAdded ? 'Added' : 'Add to Library' }}
    </button>
  </div>
</template>

<script setup lang="ts">
import { PhCheck, PhPlus } from '@phosphor-icons/vue'

interface Props {
  isAdded: boolean
}

withDefaults(defineProps<Props>(), {
  isAdded: false,
})

defineEmits<{
  add: []
}>()
</script>

<style scoped>
.result-actions {
  display: flex;
  gap: 0.5rem;
  flex-wrap: wrap;
  margin-top: auto;
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.5rem;
  padding: 0.5rem 1rem;
  border: none;
  border-radius: 0.375rem;
  font-size: 0.875rem;
  font-weight: 500;
  cursor: pointer;
  transition: all 0.2s ease;
  white-space: nowrap;
}

.btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.btn-primary {
  background: var(--color-primary, #5d9cec);
  color: white;
}

.btn-primary:not(:disabled):hover {
  background: var(--color-primary-dark, #3483e7);
}

.btn-primary:not(:disabled):active {
  transform: scale(0.98);
}

.btn-success {
  background: var(--color-success, #4caf50);
  color: white;
}

.btn-secondary {
  background: var(--color-surface, #e0e0e0);
  color: var(--color-text, #000);
}

.btn-secondary:not(:disabled):hover {
  background: var(--color-surface-hover, #d0d0d0);
}

.btn-secondary:not(:disabled):active {
  transform: scale(0.98);
}

.btn :deep(svg) {
  width: 1rem;
  height: 1rem;
  flex-shrink: 0;
}

@media (max-width: 640px) {
  .result-actions {
    flex-direction: column;
    width: 100%;
  }

  .btn {
    width: 100%;
  }
}
</style>
