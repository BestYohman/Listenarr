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
  getBlocklistPage: vi.fn(),
  removeBlocklistEntries: vi.fn(),
  clearBlocklist: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))
vi.mock('@/services/toastService', () => ({
  useToast: () => ({ success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() }),
}))

import BlocklistView from '@/views/activity/BlocklistView.vue'

const entry = {
  id: 4,
  audiobookId: 9,
  audiobookTitle: 'Seven Up',
  title: 'Janet Evanovich-Seven Up',
  size: 314572800,
  blockedAt: '2026-12-18T14:00:00',
  reason: 'Nobody shared any of this torrent in 6 hours',
}

async function open() {
  const wrapper = mount(BlocklistView, {
    global: {
      stubs: {
        RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
        ConfirmModal: true,
      },
    },
  })
  await flushPromises()
  return wrapper
}

describe('BlocklistView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    api.getBlocklistPage.mockResolvedValue({ records: [entry], total: 1, offset: 0, limit: 50 })
    api.removeBlocklistEntries.mockResolvedValue({ removed: 1 })
  })

  it('lists each blocked release with its book and reason', async () => {
    const wrapper = await open()

    const row = wrapper.find('tbody tr')
    expect(row.text()).toContain('Seven Up')
    expect(row.text()).toContain('Janet Evanovich-Seven Up')
    expect(row.text()).toContain('Nobody shared')
    expect(row.find('a').attributes('href')).toBe('/audiobooks/9')
  })

  it('unblocks the selected releases', async () => {
    const wrapper = await open()

    await wrapper.find('tbody input[type="checkbox"]').setValue(true)
    await wrapper.find('[data-testid="blocklist-remove-selected"]').trigger('click')
    await flushPromises()

    expect(api.removeBlocklistEntries).toHaveBeenCalledWith([4])
    expect(api.getBlocklistPage).toHaveBeenCalledTimes(2)
  })
})
