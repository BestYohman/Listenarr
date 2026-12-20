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
  <section class="form-section" :aria-labelledby="hideHeading ? undefined : 'updates-heading'">
    <h3 v-if="!hideHeading" id="updates-heading">
      <PhArrowsClockwise aria-hidden="true" /> Updates
    </h3>
    <div class="form-body">
      <p
        ref="statusText"
        role="status"
        tabindex="-1"
        :class="['status-text', { error: isProblem }]"
      >
        {{ text }}
      </p>
      <p v-if="status?.updateAvailable && status.releaseUrl">
        <a :href="status.releaseUrl" target="_blank" rel="noopener noreferrer"
          >What is new in build {{ status.latestBuild }} (opens GitHub in a new tab)</a
        >
      </p>

      <div class="actions">
        <button
          v-if="status?.updateAvailable && status.canInstall"
          type="button"
          class="btn btn-primary"
          data-testid="install-update"
          :aria-disabled="isBusy"
          @click="install"
        >
          Install build {{ status.latestBuild }} now
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          data-testid="check-updates"
          :aria-disabled="isBusy || checking"
          @click="check"
        >
          {{ checking ? 'Checking...' : 'Check for updates' }}
        </button>
      </div>

      <label v-if="status?.canInstall" class="automatic">
        <input
          type="checkbox"
          data-testid="automatic-updates"
          aria-describedby="automatic-updates-help"
          :checked="status.automatic"
          @change="setAutomatic(($event.target as HTMLInputElement).checked)"
        />
        Install updates automatically
      </label>
      <p v-if="status?.canInstall" id="automatic-updates-help" class="form-help">
        Listenarr looks for a new build once a day, only on this fork's own GitHub page. It restarts
        by itself when no books are being moved or imported. If the new build does not start, the
        old one is put back.
      </p>
    </div>
  </section>
</template>

<script setup lang="ts">
// The System → Updates page already has an Updates title, so it hides this one
defineProps<{ hideHeading?: boolean }>()
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { PhArrowsClockwise } from '@phosphor-icons/vue'
import { apiService } from '@/services/api'
import type { ApplicationUpdateStatus } from '@/types'

const POLL_MS = 3000

const status = ref<ApplicationUpdateStatus | null>(null)
const statusText = ref<HTMLElement | null>(null)
const checking = ref(false)
// What this page has to say itself, such as when Listenarr cannot answer.
const ownText = ref('')
const ownProblem = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
let buildBefore: number | null = null

const isBusy = computed(() => !!status.value && status.value.state !== 'idle')
const text = computed(() => ownText.value || status.value?.message || 'Loading.')
const isProblem = computed(() => (ownText.value ? ownProblem.value : !!status.value?.isProblem))

const say = (message: string, problem = false) => {
  ownText.value = message
  ownProblem.value = problem
}

const show = (next: ApplicationUpdateStatus) => {
  say('')
  status.value = next
  if (isBusy.value) watchProgress()
}

/** The text stays on screen while the page follows along, also while Listenarr is away for the restart. */
const watchProgress = () => {
  clearTimeout(timer)
  buildBefore ??= status.value?.currentBuild ?? null
  timer = setTimeout(async () => {
    try {
      const next = await apiService.getUpdateStatus()
      if (next.currentBuild !== buildBefore) {
        say(`Listenarr now runs build ${next.currentBuild}. This page is loaded again.`)
        timer = setTimeout(() => window.location.reload(), POLL_MS)
        return
      }
      const isDone = next.state === 'idle'
      show(next)
      if (isDone) buildBefore = null
    } catch {
      watchProgress()
    }
  }, POLL_MS)
}

const load = async () => {
  try {
    show(await apiService.getUpdateStatus())
  } catch {
    say('The update settings could not be loaded. Refresh the page to try again.', true)
  }
}

const check = async () => {
  if (checking.value || isBusy.value) return
  checking.value = true
  // Emptied first, or the same answer as before would not be read out.
  say('Checking for updates.')
  try {
    show(await apiService.checkForUpdates())
  } catch {
    say('Listenarr could not check for updates. Try again.', true)
  } finally {
    checking.value = false
  }
}

const install = async () => {
  if (isBusy.value) return
  try {
    show(await apiService.installUpdate())
    await nextTick()
    // The button can go away during the update, and keyboard focus would go with it.
    statusText.value?.focus()
  } catch {
    say('The update could not be started. Try again.', true)
  }
}

const setAutomatic = async (automatic: boolean) => {
  try {
    show(await apiService.setAutomaticUpdates(automatic))
    if (!isBusy.value) {
      say(
        automatic
          ? 'Updates are installed automatically.'
          : 'Updates are only installed when you ask.',
      )
    }
  } catch {
    say('That could not be saved. Try again.', true)
    await load()
  }
}

onMounted(load)
onBeforeUnmount(() => clearTimeout(timer))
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

.status-text {
  margin: 0 0 1rem;
  color: #fff;
}

.status-text.error {
  color: #ff8787;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 1rem;
  margin: 1rem 0;
}

.actions [aria-disabled='true'] {
  opacity: 0.6;
  cursor: not-allowed;
}

.automatic {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  color: #fff;
}
</style>
