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
  <div class="system-updates-view">
    <div class="page-header">
      <h1>
        <PhArrowsClockwise />
        Updates
      </h1>
    </div>
    <!-- Sonarr keeps updates under System; the same section also stays in Settings → General. -->
    <UpdatesSection hide-heading />
    <p><RouterLink to="/system/about">What has changed in this version</RouterLink></p>
  </div>
</template>

<script setup lang="ts">
import { PhArrowsClockwise } from '@phosphor-icons/vue'
import UpdatesSection from '@/components/settings/UpdatesSection.vue'
</script>

<style scoped>
.system-updates-view {
  padding: 1em;
  color: #e6eef8;
}

.system-updates-view > p a {
  color: #5dade2;
  text-decoration: underline;
}

.page-header h1 {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0 0 1rem;
  font-size: 2rem;
  font-weight: 500;
}
</style>
