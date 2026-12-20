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
import { mount, flushPromises } from '@vue/test-utils'
import { setActivePinia, createPinia } from 'pinia'
import { describe, it, expect, vi } from 'vitest'

vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/wanted/cutoff' }),
  RouterLink: { props: ['to'], template: '<a><slot /></a>' },
}))
vi.mock('@/services/api', () => ({
  apiService: {
    getImageUrl: vi.fn((url: string) => url || ''),
    getQualityProfiles: vi.fn(async () => []),
    getDownloads: vi.fn(async () => []),
    searchAndDownload: vi.fn(async () => ({ success: true, indexerUsed: 'MockIndexer' })),
  },
  getImageUrl: vi.fn((url: string) => url || ''),
  ensureImageCached: vi.fn(async () => true),
}))

import WantedView from '@/views/content/WantedView.vue'
import { useLibraryStore } from '@/stores/library'
import { apiService } from '@/services/api'

describe('WantedView Cutoff Unmet', () => {
  it('lists monitored books below cutoff and searches the selected ones', async () => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn().mockImplementation(() => ({
        matches: false,
        addListener: vi.fn(),
        removeListener: vi.fn(),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    )
    const pinia = createPinia()
    setActivePinia(pinia)
    const store = useLibraryStore()
    store.audiobooks = [
      { id: 1, title: 'Low Bitrate', monitored: true, status: 'quality-mismatch', files: [] },
      { id: 2, title: 'Not Monitored', monitored: false, status: 'quality-mismatch', files: [] },
      { id: 3, title: 'Has No File', monitored: true, status: 'no-file', files: [] },
    ] as unknown as ReturnType<typeof useLibraryStore>['audiobooks']
    store.fetchLibrary = vi.fn(async () => undefined)

    const wrapper = mount(WantedView, { global: { plugins: [pinia] } })
    await flushPromises()

    const rows = wrapper.findAll('.wanted-row')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('Low Bitrate')
    expect(rows[0]!.text()).toContain('Below Cutoff')

    await rows[0]!.find('.col-select input').setValue(true)
    await wrapper.find('[data-testid="wanted-search-selected"]').trigger('click')
    await flushPromises()

    expect(apiService.searchAndDownload).toHaveBeenCalledWith(1)
  })
})
