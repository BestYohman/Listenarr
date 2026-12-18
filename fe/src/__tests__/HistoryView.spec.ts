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
import { beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({
  getHistoryPage: vi.fn(),
  getHistoryIndexers: vi.fn(),
  getDownloadClientConfigurations: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))

import HistoryView from '@/views/activity/HistoryView.vue'

const grab = {
  id: 1,
  eventType: 'Grabbed',
  outcome: 1,
  audiobookTitle: 'One Shot',
  sourceTitle: 'Lee Child - One Shot (2005)',
  timestamp: '2026-12-18T14:00:00Z',
  downloadId: 'AAAA1111',
  downloadClientId: 'qbit',
}

async function open() {
  const wrapper = mount(HistoryView, {
    global: { stubs: { RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } } },
  })
  await flushPromises()
  return wrapper
}

describe('HistoryView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    api.getHistoryPage.mockResolvedValue({
      history: [
        grab,
        { ...grab, id: 2, eventType: 'ImportFailed', outcome: 2, error: 'Could not copy' },
      ],
      total: 2,
      limit: 50,
      offset: 0,
      downloads: {
        aaaa1111: {
          downloadId: 'AAAA1111',
          indexer: 'abook.link',
          quality: 'MP3',
          size: 314572800,
          audiobookId: 7,
        },
      },
    })
    api.getHistoryIndexers.mockResolvedValue(['abook.link', 'Knaben (Prowlarr)'])
    api.getDownloadClientConfigurations.mockResolvedValue([{ id: 'qbit', name: 'qBittorrent' }])
  })

  it('shows each event with the indexer, quality, size and a link to the book', async () => {
    const wrapper = await open()

    const first = wrapper.findAll('tbody tr')[0]!
    expect(first.text()).toContain('Grabbed')
    expect(first.text()).toContain('abook.link')
    expect(first.text()).toContain('300 MB')
    expect(first.find('a').attributes('href')).toBe('/audiobooks/7')
    expect(wrapper.text()).toContain('Import failed')
    expect(api.getHistoryPage).toHaveBeenCalledWith(
      expect.objectContaining({ offset: 0, eventTypes: expect.arrayContaining(['Grabbed']) }),
    )
  })

  it('filters by indexer and by failures', async () => {
    const wrapper = await open()

    await wrapper.get('[data-testid="history-indexer"]').setValue('abook.link')
    await flushPromises()
    expect(api.getHistoryPage).toHaveBeenLastCalledWith(
      expect.objectContaining({ indexer: 'abook.link' }),
    )

    await wrapper.get('[data-testid="history-filter"]').setValue('failed')
    await flushPromises()
    expect(api.getHistoryPage).toHaveBeenLastCalledWith(
      expect.objectContaining({ outcome: 'Failed', eventTypes: undefined, indexer: 'abook.link' }),
    )
  })

  it('reads a time without a zone as UTC', async () => {
    api.getHistoryPage.mockResolvedValue({
      history: [{ ...grab, timestamp: '2026-12-18T14:54:00' }],
      total: 1,
      limit: 50,
      offset: 0,
    })
    const wrapper = await open()

    expect(wrapper.get('time').attributes('title')).toBe(
      new Date('2026-12-18T14:54:00Z').toLocaleString(),
    )
  })

  it('opens the details of an event', async () => {
    const wrapper = await open()

    const button = wrapper.findAll('.details-btn')[1]!
    await button.trigger('click')

    expect(button.attributes('aria-expanded')).toBe('true')
    const details = wrapper.get('.details').text()
    expect(details).toContain('Could not copy')
    expect(details).toContain('qBittorrent')
  })
})
