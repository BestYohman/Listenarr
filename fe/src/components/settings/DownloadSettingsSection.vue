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
    <h3><PhDownload /> Download Settings</h3>
    <div class="form-body">
      <FormRow
        label="Max Concurrent Downloads"
        help="Maximum number of simultaneous downloads (1-10)"
      >
        <input
          :value="settings.maxConcurrentDownloads"
          @input="
            (e) =>
              updateField(
                'maxConcurrentDownloads',
                Number((e.target as HTMLInputElement).value || 1),
              )
          "
          type="number"
          min="1"
          max="10"
        />
      </FormRow>

      <FormRow
        label="Unmatched Scan Concurrency"
        help="Number of concurrent ffprobe processes during an unmatched scan (1-8). Lower values reduce NAS/disk pressure; higher values speed up large libraries."
      >
        <input
          :value="settings.unmatchedScanConcurrency ?? 2"
          @input="
            (e) =>
              updateField(
                'unmatchedScanConcurrency',
                Number((e.target as HTMLInputElement).value || 2),
              )
          "
          type="number"
          min="1"
          max="8"
        />
      </FormRow>

      <FormRow
        label="Polling Interval (seconds)"
        help="How often to check download status (10-300 seconds)"
      >
        <input
          :value="settings.pollingIntervalSeconds"
          @input="
            (e) =>
              updateField(
                'pollingIntervalSeconds',
                Number((e.target as HTMLInputElement).value || 10),
              )
          "
          type="number"
          min="10"
          max="300"
        />
      </FormRow>

      <FormRow
        label="Download Completion Stability (seconds)"
        help="How long (seconds) a download must be seen as complete on the client before finalization begins. Increase for clients that post-process/extract after completion."
      >
        <input
          :value="settings.downloadCompletionStabilitySeconds"
          @input="
            (e) =>
              updateField(
                'downloadCompletionStabilitySeconds',
                Number((e.target as HTMLInputElement).value || 1),
              )
          "
          type="number"
          min="1"
          max="600"
        />
      </FormRow>

      <FormRow
        label="Missing-source Retry Initial Delay (seconds)"
        help="Initial retry delay (seconds) used when files are not yet available at finalization time."
      >
        <input
          :value="settings.missingSourceRetryInitialDelaySeconds"
          @input="
            (e) =>
              updateField(
                'missingSourceRetryInitialDelaySeconds',
                Number((e.target as HTMLInputElement).value || 1),
              )
          "
          type="number"
          min="1"
          max="600"
        />
      </FormRow>

      <FormRow
        label="Missing-source Max Retries"
        help="Maximum number of retries to attempt if the finalized download's source files are missing."
      >
        <input
          :value="settings.missingSourceMaxRetries"
          @input="
            (e) =>
              updateField(
                'missingSourceMaxRetries',
                Number((e.target as HTMLInputElement).value || 0),
              )
          "
          type="number"
          min="0"
          max="20"
        />
      </FormRow>

      <CheckboxCard
        :modelValue="settings.failedDownloadHandlingEnabled"
        @update:modelValue="updateFailedDownloadHandlingEnabled"
        title="Enable Failed Download Handling"
        description="When a download fails, remove it from the client, blocklist the release and move it from the queue to History."
      />

      <CheckboxCard
        :modelValue="settings.failedDownloadAutoSearch"
        @update:modelValue="updateFailedDownloadAutoSearch"
        :disabled="!settings.failedDownloadHandlingEnabled"
        title="Auto-search on Failed Downloads"
        description="Automatically search for a replacement when a download fails (requires failed download handling)."
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import type { ApplicationSettings } from '@/types'
import { PhDownload } from '@phosphor-icons/vue'
import FormRow from '@/components/settings/FormRow.vue'
import CheckboxCard from '@/components/settings/CheckboxCard.vue'

const props = defineProps<{ settings: Partial<ApplicationSettings> }>()
const emit = defineEmits<{
  'update:settings': [value: Partial<ApplicationSettings>]
}>()

function updateField(field: keyof ApplicationSettings, value: unknown) {
  const payload = { ...(props.settings || {}), [field]: value } as Partial<ApplicationSettings>
  emit('update:settings', payload)
}

function updateFailedDownloadHandlingEnabled(value: boolean) {
  updateField('failedDownloadHandlingEnabled', value)
}

function updateFailedDownloadAutoSearch(value: boolean) {
  updateField('failedDownloadAutoSearch', value)
}
</script>

<style scoped>
h3 {
  margin: 0 0 1.5rem 0;
  padding: 0;
  font-size: 1.1rem;
  font-weight: 500;
  display: flex;
  align-items: center;
  gap: 0.5rem;
  color: #fff;
}

/* Modal-like card and local form styles for Download Settings */
.form-body {
  padding: 1.25rem;
  border-radius: 6px;
  border: 1px solid #333;
  box-shadow: 0 4px 14px rgba(0, 0, 0, 0.6);
  background-color: #232323;
}

.form-row-label {
  margin-bottom: 0.5rem;
  font-weight: 500;
  color: #fff;
}

.form-group input[type='number'],
.form-row-control input[type='number'] {
  width: 100%;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
}

.form-group input:focus,
.form-row-control input:focus {
  outline: none;
  border-color: var(--brand-500);
  box-shadow: 0 0 0 3px rgba(77, 171, 247, 0.08);
}
.form-group input::placeholder,
.form-row-control input::placeholder {
  color: #6c757d;
}

.form-help {
  display: block;
  margin-top: 0.5rem;
  font-size: 0.85rem;
  color: #adb5bd;
  line-height: 1.5;
}
</style>
