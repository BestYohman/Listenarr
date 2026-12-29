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

const { getUpgradeSettings, saveUpgradeSettings, getWatchedFolderReport } = vi.hoisted(() => ({
  getUpgradeSettings: vi.fn(),
  saveUpgradeSettings: vi.fn(),
  getWatchedFolderReport: vi.fn(),
}))
vi.mock('@/services/api', () => ({
  apiService: { getUpgradeSettings, saveUpgradeSettings, getWatchedFolderReport },
}))

import WatchedFolderSection from '@/components/settings/WatchedFolderSection.vue'

const saved = {
  recycleBinPaths: [],
  stalledGiveUpHours: 6,
  watchedFolder: '',
  deleteImportedFromWatchedFolder: false,
}

describe('WatchedFolderSection', () => {
  beforeEach(() => {
    getUpgradeSettings.mockReset().mockResolvedValue({ ...saved })
    saveUpgradeSettings.mockReset().mockImplementation(async (settings: unknown) => settings)
    getWatchedFolderReport.mockReset()
  })

  it('saves the folder and keeps the other settings', async () => {
    const wrapper = mount(WatchedFolderSection)
    await flushPromises()
    expect(getWatchedFolderReport).not.toHaveBeenCalled()

    await wrapper.find('#watched-folder').setValue(' H:\\Downloads ')
    await wrapper.find('#watched-folder-delete').setValue(true)
    await wrapper.find('[data-testid="save-watched-folder"]').trigger('click')
    await flushPromises()

    expect(saveUpgradeSettings).toHaveBeenCalledWith({
      ...saved,
      watchedFolder: 'H:\\Downloads',
      deleteImportedFromWatchedFolder: true,
    })
    expect(wrapper.find('[role="status"]').text()).toBe('Saved.')
    expect(wrapper.find('[data-testid="watched-folder-summary"]').text()).toContain('Not checked')
  })

  it('lists what the last check found', async () => {
    getUpgradeSettings.mockResolvedValue({ ...saved, watchedFolder: 'H:\\Downloads' })
    getWatchedFolderReport.mockResolvedValue({
      checkedAt: '2026-12-29T01:00:00Z',
      items: [{ name: 'Megan Miranda - Daughter of Mine (2024)', message: 'Sent for import.' }],
    })
    const wrapper = mount(WatchedFolderSection)
    await flushPromises()

    expect(wrapper.find('[data-testid="watched-folder-summary"]').text()).toContain('1 audiobook ')
    expect(wrapper.find('.found li').text()).toContain('Daughter of Mine (2024) Sent for import.')
  })

  it('says why a folder was refused', async () => {
    saveUpgradeSettings.mockRejectedValue({
      body: JSON.stringify({ message: "'H:\\' is a whole drive." }),
    })
    const wrapper = mount(WatchedFolderSection)
    await flushPromises()
    await wrapper.find('[data-testid="save-watched-folder"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[role="status"]').text()).toBe("'H:\\' is a whole drive.")
  })
})
