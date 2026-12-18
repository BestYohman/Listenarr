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
<!-- Watches a whole author or series for new books. In the page header, with its words written out
     on every screen: in the toolbar it shrank to an icon that nobody recognised. -->
<template>
  <div class="monitor-panel" data-testid="monitor-panel">
    <div class="monitor-panel-controls">
      <button
        type="button"
        class="author-monitor-btn"
        :class="{ active: monitored }"
        :disabled="busy || blocked || (!monitored && !hasValidProfile)"
        :title="monitored ? `Stop monitoring this ${kind}` : `Monitor this ${kind}`"
        @click="emit('toggle')"
      >
        <PhArrowClockwise v-if="busy" class="spin-icon" />
        <component v-else :is="monitored ? PhEyeSlash : PhEye" />
        {{ monitored ? `Stop Monitoring ${kindLabel}` : `Monitor ${kindLabel} for New Books` }}
      </button>
      <select
        v-if="profiles.length > 0"
        v-model="profileId"
        class="monitoring-profile-select"
        data-testid="monitoring-quality-profile"
        aria-label="Quality profile for audiobooks added by monitoring"
        title="Quality profile for audiobooks added by monitoring"
        :disabled="busy"
      >
        <option :value="null" disabled>Select a quality profile</option>
        <option v-for="profile in profiles" :key="profile.id" :value="profile.id">
          {{ profile.name }}{{ profile.isDefault ? ' (Default)' : '' }}
        </option>
      </select>
      <span
        v-else-if="profilesLoaded"
        class="monitoring-profile-warning"
        data-testid="monitoring-quality-profile-warning"
      >
        <PhWarningCircle />
        No quality profiles.
        <RouterLink :to="{ path: '/settings', hash: '#quality-profiles' }"
          >Settings → Quality Profiles</RouterLink
        >
      </span>
      <button
        v-if="monitored && profiles.length > 0"
        type="button"
        class="monitor-save-btn"
        :disabled="busy || !hasValidProfile || profileId === savedProfileId"
        @click="emit('save')"
      >
        Save Profile
      </button>
    </div>
    <p class="monitor-panel-note">{{ note }}</p>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { PhArrowClockwise, PhEye, PhEyeSlash, PhWarningCircle } from '@phosphor-icons/vue'
import type { QualityProfile } from '@/types'

const props = defineProps<{
  kind: 'author' | 'series'
  monitored: boolean
  busy: boolean
  /** Something else is at work on this page, such as a metadata refresh. */
  blocked: boolean
  profiles: QualityProfile[]
  profilesLoaded: boolean
  savedProfileId?: number | null
  /** Books in the catalogue that are not in the library yet. */
  missingCount: number
}>()
const emit = defineEmits<{ toggle: []; save: [] }>()
const profileId = defineModel<number | null>('profileId', { required: true })

const kindLabel = computed(() => (props.kind === 'author' ? 'Author' : 'Series'))
const hasValidProfile = computed(() =>
  props.profiles.some((profile) => profile.id === profileId.value),
)
const note = computed(() => {
  const who = props.kind === 'author' ? 'by this author' : 'in this series'
  if (props.monitored) return `New books ${who} are added by themselves. Checked once a day.`
  if (props.missingCount === 0) return `Adds new books ${who} as they appear. Checked once a day.`
  const missing =
    props.missingCount === 1 ? 'the missing book' : `the ${props.missingCount} missing books`
  return `Adds ${missing} now, and new books ${who} as they appear. Checked once a day.`
})
</script>

<style scoped>
.monitor-panel {
  margin-bottom: 18px;
}

.monitor-panel-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.author-monitor-btn,
.monitor-save-btn,
.monitoring-profile-select {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 40px;
  padding: 8px 14px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  border-radius: 6px;
  background-color: rgba(0, 0, 0, 0.35);
  color: #e6eef8;
  font-size: 14px;
  cursor: pointer;
}

.author-monitor-btn {
  border-color: #3483e7;
  background-color: #3483e7;
  color: #fff;
  font-weight: 600;
}

.author-monitor-btn:hover:not(:disabled) {
  background-color: #1565c0;
}

.author-monitor-btn.active {
  border-color: rgba(72, 187, 120, 0.5);
  background-color: rgba(0, 0, 0, 0.35);
}

.author-monitor-btn:focus-visible,
.monitor-save-btn:focus-visible,
.monitoring-profile-select:focus-visible {
  outline: 2px solid #90caf9;
  outline-offset: 2px;
}

.author-monitor-btn:disabled,
.monitor-save-btn:disabled,
.monitoring-profile-select:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.monitoring-profile-select {
  max-width: 220px;
}

.monitoring-profile-select option {
  background-color: #202020;
}

.monitoring-profile-warning {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  color: #ffb74d;
}

.monitoring-profile-warning a {
  color: inherit;
  text-decoration: underline;
}

.monitor-panel-note {
  margin: 8px 0 0;
  color: #ccc;
  font-size: 13px;
}

.spin-icon {
  animation: monitor-panel-spin 0.9s linear infinite;
}

@keyframes monitor-panel-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 768px) {
  .monitor-panel-controls {
    justify-content: center;
  }

  .monitor-panel-note {
    text-align: center;
  }
}
</style>
