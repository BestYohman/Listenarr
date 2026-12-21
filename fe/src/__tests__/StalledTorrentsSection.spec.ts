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

const { getUpgradeSettings, saveUpgradeSettings } = vi.hoisted(() => ({
  getUpgradeSettings: vi.fn(),
  saveUpgradeSettings: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: { getUpgradeSettings, saveUpgradeSettings } }))

import StalledTorrentsSection from '@/components/settings/StalledTorrentsSection.vue'

const saved = {
  recycleBinPaths: ['F:\\_Deleted'],
  recycleBinCleanupDays: 30,
  maxActiveDownloads: 0,
  maxActiveMissingDownloads: 0,
  stalledGiveUpHours: 6,
  stalledPartialGiveUpHours: 24,
}

describe('StalledTorrentsSection', () => {
  beforeEach(() => {
    getUpgradeSettings.mockReset().mockResolvedValue({ ...saved })
    saveUpgradeSettings.mockReset().mockImplementation(async (settings: unknown) => settings)
  })

  it('shows the saved hours and saves new ones without touching the upgrade settings', async () => {
    const wrapper = mount(StalledTorrentsSection)
    await flushPromises()

    const nothing = wrapper.find('#stalled-nothing-hours')
    const partial = wrapper.find('#stalled-partial-hours')
    expect((nothing.element as HTMLInputElement).value).toBe('6')
    expect((partial.element as HTMLInputElement).value).toBe('24')

    await partial.setValue('48')
    await wrapper.find('[data-testid="save-stalled"]').trigger('click')
    await flushPromises()

    expect(saveUpgradeSettings).toHaveBeenCalledWith({ ...saved, stalledPartialGiveUpHours: 48 })
    expect(wrapper.find('[role="status"]').text()).toBe('Saved.')
  })

  it('keeps the saved number when a box is emptied, and refuses more than 30 days', async () => {
    const wrapper = mount(StalledTorrentsSection)
    await flushPromises()

    await wrapper.find('#stalled-nothing-hours').setValue('')
    await wrapper.find('[data-testid="save-stalled"]').trigger('click')
    await flushPromises()
    expect(saveUpgradeSettings).toHaveBeenLastCalledWith({ ...saved })

    await wrapper.find('#stalled-partial-hours').setValue('721')
    await wrapper.find('[data-testid="save-stalled"]').trigger('click')
    await flushPromises()
    expect(saveUpgradeSettings).toHaveBeenCalledTimes(1)
    expect(wrapper.find('[role="status"]').text()).toContain('0 to 720')
  })
})
