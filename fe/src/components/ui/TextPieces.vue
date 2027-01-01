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
  <template v-for="(piece, index) in pieces" :key="index">
    <a v-if="piece.href" :href="piece.href" target="_blank" rel="noopener noreferrer">{{
      piece.text
    }}</a>
    <strong v-else-if="piece.bold">{{ piece.text }}</strong>
    <template v-else>{{ piece.text }}</template>
  </template>
</template>

<script setup lang="ts">
import type { Piece } from '@/utils/whatsNew'

defineProps<{ pieces: Piece[] }>()
</script>

<style scoped>
strong {
  font-weight: 700;
}

a {
  padding: 0;
  color: #5dade2;
  text-decoration: underline;
}
</style>
