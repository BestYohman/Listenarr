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
import { apiService } from '@/services/api'
import { useConfigurationStore } from '@/stores/configuration'
import { normalizePreferredSearchLanguage, normalizeSearchRegion } from '@/utils/languageMapping'

/** Only the book itself, every book of the series once, or every book now and in the future. */
export type SeriesScope = 'book' | 'series' | 'monitor'

export interface SeriesChoice {
  scope: SeriesScope
  seriesName?: string
  seriesAsin?: string
}

export interface SeriesAddOutcome {
  ok: boolean
  title: string
  message: string
}

const books = (count: number) => `${count} more book${count === 1 ? '' : 's'}`

/**
 * Adds the rest of a series along with a book. Uses the region and language of the settings, like
 * the series page, so that page shows the same series as monitored.
 */
export function useAddSeries() {
  const configStore = useConfigurationStore()

  const region = () => normalizeSearchRegion(configStore.applicationSettings?.defaultSearchRegion)
  const language = () =>
    normalizePreferredSearchLanguage(
      configStore.applicationSettings?.defaultSearchLanguage ?? 'english',
    )

  async function isMonitored(seriesName: string): Promise<boolean> {
    const status = await apiService.getSeriesMonitoringStatus(seriesName, region(), language())
    return Boolean(status.monitoredSeries)
  }

  /** Never throws: by now the book itself is in the library, whatever becomes of its series. */
  async function addSeries(
    choice: SeriesChoice,
    qualityProfileId?: number,
  ): Promise<SeriesAddOutcome | null> {
    if (choice.scope === 'book' || !choice.seriesName) return null
    const name = choice.seriesName

    try {
      // Adding a series goes through monitoring it. If only its present books are wanted, the
      // monitoring ends again, unless the series was monitored already.
      const wasMonitored = await isMonitored(name)
      const result = await apiService.monitorSeries({
        name,
        asin: choice.seriesAsin,
        region: region(),
        language: language(),
        qualityProfileId,
      })
      const keepsMonitoring = choice.scope === 'monitor' || wasMonitored
      if (!keepsMonitoring) await apiService.unmonitorSeries(result.monitoredSeries.id)

      const problem =
        result.errorMessage ||
        (result.failedCount > 0 ? `${books(result.failedCount)} could not be added.` : '')
      if (problem) {
        return {
          ok: false,
          title: 'Series not complete',
          message: `Added ${books(result.addedCount)} from "${name}". ${problem}`,
        }
      }

      const added =
        result.addedCount > 0
          ? `Added ${books(result.addedCount)} from "${name}".`
          : `Every book of "${name}" was already in your library.`
      return {
        ok: true,
        title: keepsMonitoring ? 'Series monitored' : 'Series added',
        message: keepsMonitoring ? `${added} New books will be added as they appear.` : added,
      }
    } catch (error) {
      const reason = error instanceof Error ? ` ${error.message}` : ''
      return {
        ok: false,
        title: 'Series could not be added',
        message: `The book was added, but the rest of "${name}" was not.${reason}`,
      }
    }
  }

  return { addSeries, isMonitored, region, language }
}
