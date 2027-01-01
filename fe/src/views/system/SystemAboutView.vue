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
  <div class="system-about-view">
    <div class="page-header">
      <h1>
        <PhInfo aria-hidden="true" />
        About
      </h1>
    </div>

    <section class="card" aria-label="This version">
      <p v-for="(line, index) in whatsNew.intro" :key="index"><TextPieces :pieces="line" /></p>
      <dl>
        <dt>Version</dt>
        <dd data-testid="about-version">{{ version }}</dd>
        <template v-if="status?.currentBuild">
          <dt>Build</dt>
          <dd data-testid="about-build">
            <a
              :href="`${REPOSITORY}/releases/tag/upgrades-${status.currentBuild}`"
              target="_blank"
              rel="noopener noreferrer"
              >{{ status.currentBuild }}</a
            >
            <template v-if="status.updateAvailable">
              (<RouterLink to="/system/updates">build {{ status.latestBuild }} is out</RouterLink>)
            </template>
          </dd>
        </template>
        <dt>Source code</dt>
        <dd>
          <a :href="REPOSITORY" target="_blank" rel="noopener noreferrer">BestYohman/Listenarr</a>
        </dd>
        <dt>License</dt>
        <dd>
          <a
            href="https://www.gnu.org/licenses/agpl-3.0.html"
            target="_blank"
            rel="noopener noreferrer"
            >GNU AGPL, version 3 or later</a
          >
        </dd>
      </dl>
    </section>

    <section v-if="adds" class="card" aria-labelledby="about-adds">
      <h2 id="about-adds">{{ adds.title }}</h2>
      <ul>
        <li v-for="(item, index) in adds.items" :key="index"><TextPieces :pieces="item" /></li>
      </ul>
    </section>

    <section class="card" aria-labelledby="about-changes">
      <h2 id="about-changes">What's new</h2>
      <div v-for="day in changes" :key="day.title" data-testid="about-day">
        <h3>{{ day.title }}</h3>
        <ul>
          <li v-for="(item, index) in day.items" :key="index"><TextPieces :pieces="item" /></li>
        </ul>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { PhInfo } from '@phosphor-icons/vue'
import TextPieces from '@/components/ui/TextPieces.vue'
import { apiService } from '@/services/api'
import type { ApplicationUpdateStatus } from '@/types'
import { REPOSITORY, whatsNew } from '@/utils/whatsNew'

const [adds, ...changes] = whatsNew.sections

const status = ref<ApplicationUpdateStatus | null>(null)
const failed = ref(false)
const version = computed(() =>
  failed.value ? 'Could not be loaded' : (status.value?.currentVersion.split('-')[0] ?? 'Loading'),
)

onMounted(async () => {
  try {
    status.value = await apiService.getUpdateStatus()
  } catch {
    failed.value = true
  }
})
</script>

<style scoped>
.system-about-view {
  max-width: 60rem;
  padding: 1em;
  color: #e6eef8;
}

.page-header h1 {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0 0 1rem;
  font-size: 2rem;
  font-weight: 500;
}

.card {
  margin-bottom: 1.25rem;
  padding: 1.25rem;
  border: 1px solid #333;
  border-radius: 6px;
  background-color: #232323;
  line-height: 1.5;
}

.card p:first-child,
.card h2 {
  margin-top: 0;
}

h2 {
  margin-bottom: 0.75rem;
  font-size: 1.3rem;
  font-weight: 500;
}

h3 {
  margin: 1.5rem 0 0.4rem;
  font-size: 1.05rem;
  font-weight: 600;
}

ul {
  margin: 0;
  padding-left: 1.25rem;
}

li {
  margin: 0.35rem 0;
}

a {
  color: #5dade2;
  text-decoration: underline;
}

dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 0.4rem 1.25rem;
  margin: 1rem 0 0;
}

dt {
  color: #adb5bd;
}

dd {
  margin: 0;
}
</style>
