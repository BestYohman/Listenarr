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
  <div class="score-popover">
    <button
      v-if="content"
      type="button"
      class="score-toggle"
      :aria-expanded="isOpen"
      :title="content"
      @click="isOpen = !isOpen"
    >
      <slot>
        <span class="score">{{ score }}</span>
      </slot>
    </button>
    <slot v-else>
      <span class="score">{{ score }}</span>
    </slot>
    <div v-if="content && isOpen" class="score-details">{{ content }}</div>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue'

withDefaults(defineProps<{ score?: number; content?: string }>(), { score: 0, content: '' })

// How the score came about is shown below it on a click, which works with a keyboard and on a phone as well
const isOpen = ref(false)
</script>

<style scoped>
.score-popover {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
}
.score-toggle {
  background: none;
  border: none;
  padding: 0;
  color: inherit;
  font: inherit;
  cursor: pointer;
}
.score-details {
  margin-top: 0.35rem;
  max-width: 14rem;
  white-space: pre-line;
  text-align: left;
  font-size: 0.8rem;
}
.score {
  background: rgba(255, 255, 255, 0.04);
  padding: 0.15rem 0.5rem;
  border-radius: 4px;
}
</style>
