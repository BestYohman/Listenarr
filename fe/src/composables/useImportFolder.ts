/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { apiService } from '@/services/api'
import type { UpgradeSettings, WatchedFolderReport } from '@/types'

const REFRESH_MS = 15_000

/** The message the server sent with a refusal, or the given one. */
export function serverMessage(error: unknown, otherwise: string): string {
  const body = (error as { body?: unknown })?.body
  try {
    const parsed = JSON.parse(typeof body === 'string' ? body : '') as { message?: string }
    if (parsed.message) return parsed.message
  } catch {
    // Not JSON, so use the general message.
  }
  return otherwise
}

/** Loading, saving and the last check of a folder that Listenarr imports books from. */
export function useImportFolder(options: {
  folderKey: 'watchedFolder' | 'autoImportFolder'
  loadReport: () => Promise<WatchedFolderReport>
  // Puts saved settings on the page, and reads the page's settings back
  show: (settings: UpgradeSettings) => void
  read: () => Partial<UpgradeSettings>
}) {
  const watching = ref(false)
  const found = ref<WatchedFolderReport | null>(null)
  const loaded = ref(false)
  const saving = ref(false)
  const failed = ref(false)
  const message = ref('')
  let timer: ReturnType<typeof setInterval> | undefined

  const report = (text: string, isError = false) => {
    message.value = text
    failed.value = isError
  }

  const show = (settings: UpgradeSettings) => {
    options.show(settings)
    watching.value = !!settings[options.folderKey]
  }

  const refresh = async () => {
    if (!watching.value) return
    try {
      found.value = await options.loadReport()
    } catch {
      found.value = null
    }
  }

  onMounted(async () => {
    try {
      show(await apiService.getUpgradeSettings())
      loaded.value = true
    } catch {
      report('This setting could not be loaded. Refresh the page to try again.', true)
      return
    }
    await refresh()
    timer = setInterval(() => void refresh(), REFRESH_MS)
  })

  onBeforeUnmount(() => clearInterval(timer))

  const save = async () => {
    if (saving.value) return
    saving.value = true
    report('')
    try {
      // The same file holds other settings, so start from what is saved now
      const latest = await apiService.getUpgradeSettings()
      const saved = await apiService.saveUpgradeSettings({ ...latest, ...options.read() })
      if (saved[options.folderKey] !== latest[options.folderKey]) found.value = null
      show(saved)
      report('Saved.')
    } catch (error) {
      report(
        serverMessage(
          error,
          'The folder could not be saved. Check that it exists and is outside your library.',
        ),
        true,
      )
    } finally {
      saving.value = false
    }
  }

  const summary = computed(() => {
    if (!found.value?.checkedAt) return 'Not checked yet. The first check is within 2 minutes.'
    if (found.value.problem) return found.value.problem
    const time = new Date(found.value.checkedAt).toLocaleTimeString([], { timeStyle: 'short' })
    const count = found.value.items.length
    if (count === 0) return `Checked at ${time}. No audiobooks there.`
    return `Checked at ${time}. ${count} audiobook${count === 1 ? '' : 's'} listed below.`
  })

  return { watching, found, loaded, saving, failed, message, summary, report, refresh, save }
}
