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
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { api, toast } = vi.hoisted(() => ({
  api: {
    getAudibleMetadata: vi.fn(),
    previewLibraryPath: vi.fn(),
    getApplicationSettings: vi.fn(),
    getQualityProfiles: vi.fn(),
    getRootFolders: vi.fn(),
    addToLibrary: vi.fn(),
    getSeriesMonitoringStatus: vi.fn(),
    getSeriesCatalog: vi.fn(),
    monitorSeries: vi.fn(),
    unmonitorSeries: vi.fn(),
  },
  toast: { success: vi.fn(), warning: vi.fn(), error: vi.fn(), info: vi.fn() },
}))

vi.mock('@/services/api', () => ({ apiService: api }))
vi.mock('@/services/toastService', () => ({ useToast: () => toast }))

import AddLibraryModal from '@/components/domain/audiobook/AddLibraryModal.vue'

const seriesName = 'Harry Potter (Full-Cast Editions)'
const book = {
  title: 'Goblet of Fire',
  authors: ['J.K. Rowling'],
  series: seriesName,
  seriesNumber: '4',
}

let wrapper: ReturnType<typeof mount> | undefined

async function openWindow(overrides = {}) {
  wrapper = mount(AddLibraryModal, {
    props: { visible: true, book: { ...book, ...overrides } as never },
    attachTo: document.body,
    global: { plugins: [createPinia()] },
  })
  await flushPromises()
  await flushPromises()
}

function seriesSelect() {
  return document.body.querySelector<HTMLSelectElement>('[data-testid="series-select"]')
}

function seriesHelp() {
  return document.body.querySelector('[data-testid="series-help"]')?.textContent ?? ''
}

async function choose(value: string) {
  const select = seriesSelect()!
  select.value = value
  select.dispatchEvent(new Event('change'))
  await flushPromises()
}

async function add() {
  await (wrapper!.vm as unknown as { addToLibrary: () => Promise<void> }).addToLibrary()
  await flushPromises()
}

describe('AddLibraryModal whole series', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    api.getAudibleMetadata.mockResolvedValue({})
    api.previewLibraryPath.mockResolvedValue({ fullPath: '/root/a/b', relativePath: 'a/b' })
    api.getApplicationSettings.mockResolvedValue({
      outputPath: '/root',
      defaultSearchRegion: 'uk',
      defaultSearchLanguage: 'english',
    })
    api.getQualityProfiles.mockResolvedValue([{ id: 7, name: 'Any', isDefault: true }])
    api.getRootFolders.mockResolvedValue([])
    api.addToLibrary.mockResolvedValue({ audiobook: { id: 1 } })
    api.getSeriesMonitoringStatus.mockResolvedValue({ isMonitored: false, monitoredSeries: null })
    api.getSeriesCatalog.mockResolvedValue({
      series: { name: seriesName },
      books: [
        { title: 'One', language: 'english' },
        { title: 'Two', language: 'english' },
        { title: 'Zwei', language: 'german' },
      ],
      totalBooks: 3,
    })
    api.monitorSeries.mockResolvedValue({
      monitoredSeries: { id: 12 },
      addedCount: 5,
      existingCount: 2,
      failedCount: 0,
    })
    api.unmonitorSeries.mockResolvedValue({ message: 'ok' })
  })

  afterEach(() => wrapper?.unmount())

  it('adds only the book unless the series is chosen', async () => {
    await openWindow()

    expect(seriesSelect()?.value).toBe('book')
    expect(seriesHelp()).toContain('Book 4 of "Harry Potter (Full-Cast Editions)"')

    await add()

    expect(api.addToLibrary).toHaveBeenCalled()
    expect(api.monitorSeries).not.toHaveBeenCalled()
  })

  it('does not ask about a book without a series', async () => {
    await openWindow({ series: undefined, seriesNumber: undefined })

    expect(seriesSelect()).toBeNull()
  })

  it('adds the series after the book and keeps watching it for new books', async () => {
    await openWindow()
    await choose('monitor:0')

    expect(api.getSeriesCatalog).toHaveBeenCalledWith(seriesName, 'uk')
    expect(seriesHelp()).toContain('The series has 2 books.')

    await add()

    expect(api.monitorSeries).toHaveBeenCalledWith({
      name: seriesName,
      asin: undefined,
      region: 'uk',
      language: 'english',
      qualityProfileId: 7,
    })
    expect(api.addToLibrary.mock.invocationCallOrder[0]).toBeLessThan(
      api.monitorSeries.mock.invocationCallOrder[0]!,
    )
    expect(api.unmonitorSeries).not.toHaveBeenCalled()
    expect(toast.success).toHaveBeenCalledWith(
      'Series monitored',
      expect.stringContaining('Added 5 more books'),
    )
    expect(wrapper!.emitted('added')).toHaveLength(1)
  })

  it('stops monitoring again when only the present books are wanted', async () => {
    await openWindow()
    await choose('series:0')
    await add()

    expect(api.monitorSeries).toHaveBeenCalled()
    expect(api.unmonitorSeries).toHaveBeenCalledWith(12)
  })

  it('offers nothing to add for a series that is monitored already', async () => {
    api.getSeriesMonitoringStatus.mockResolvedValue({
      isMonitored: true,
      monitoredSeries: { id: 3 },
    })
    await openWindow()

    expect(seriesHelp()).toContain('already monitored')
    const options = Array.from(seriesSelect()!.options).filter((option) => option.value !== 'book')
    expect(options.every((option) => option.disabled)).toBe(true)
  })

  it('says so when the book was added but its series was not', async () => {
    api.monitorSeries.mockRejectedValue(new Error('Audible is not answering.'))
    await openWindow()
    await choose('monitor:0')
    await add()

    expect(toast.warning).toHaveBeenCalledWith(
      'Series could not be added',
      expect.stringContaining('Audible is not answering.'),
    )
    expect(wrapper!.emitted('added')).toHaveLength(1)
  })
})
