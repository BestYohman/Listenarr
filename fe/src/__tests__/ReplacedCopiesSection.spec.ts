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
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'

const getUpgradeSettings = vi.fn()
const saveUpgradeSettings = vi.fn()
vi.mock('@/services/api', () => ({ apiService: { getUpgradeSettings, saveUpgradeSettings } }))

const mountSection = async () => {
  const Section = (await import('@/components/settings/ReplacedCopiesSection.vue')).default
  const wrapper = mount(Section)
  await flushPromises()
  return wrapper
}

describe('ReplacedCopiesSection', () => {
  beforeEach(() => {
    getUpgradeSettings.mockReset().mockResolvedValue({
      recycleBinPaths: ['F:\\_Deleted'],
      recycleBinCleanupDays: 0,
      maxActiveDownloads: 5,
      maxActiveMissingDownloads: 10,
    })
    saveUpgradeSettings.mockReset().mockImplementation(async (settings: unknown) => settings)
  })

  it("is saved by the page's own Save, but only when something changed", async () => {
    const wrapper = await mountSection()
    const { saveChanges } = wrapper.vm as unknown as { saveChanges: () => Promise<string | null> }

    expect(await saveChanges()).toBeNull()
    expect(saveUpgradeSettings).not.toHaveBeenCalled()

    await wrapper.find('#recycle-bin-days').setValue('30')
    expect(await saveChanges()).toBeNull()
    expect(saveUpgradeSettings).toHaveBeenCalledWith({
      recycleBinPaths: ['F:\\_Deleted'],
      recycleBinCleanupDays: 30,
      maxActiveDownloads: 5,
      maxActiveMissingDownloads: 10,
    })
  })

  it('keeps stalled torrent limits saved on the Clients tab since the page loaded', async () => {
    getUpgradeSettings.mockResolvedValueOnce({
      recycleBinPaths: [],
      recycleBinCleanupDays: 0,
      maxActiveDownloads: 5,
      maxActiveMissingDownloads: 10,
      stalledGiveUpHours: 6,
      stalledPartialGiveUpHours: 24,
    })
    const wrapper = await mountSection()
    getUpgradeSettings.mockResolvedValueOnce({
      recycleBinPaths: [],
      recycleBinCleanupDays: 0,
      maxActiveDownloads: 5,
      maxActiveMissingDownloads: 10,
      stalledGiveUpHours: 0,
      stalledPartialGiveUpHours: 48,
    })
    const { saveChanges } = wrapper.vm as unknown as { saveChanges: () => Promise<string | null> }

    await wrapper.find('#recycle-bin-days').setValue('30')
    expect(await saveChanges()).toBeNull()
    expect(saveUpgradeSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        recycleBinCleanupDays: 30,
        stalledGiveUpHours: 0,
        stalledPartialGiveUpHours: 48,
      }),
    )
  })

  it('passes on why a folder was refused', async () => {
    saveUpgradeSettings.mockRejectedValue({
      body: JSON.stringify({ message: 'That folder overlaps a library folder.' }),
    })
    const wrapper = await mountSection()
    await wrapper.find('#recycle-bin-paths').setValue('F:\\Books')

    const { saveChanges } = wrapper.vm as unknown as { saveChanges: () => Promise<string | null> }
    expect(await saveChanges()).toBe('That folder overlaps a library folder.')
    expect(wrapper.find('[role="status"]').text()).toContain('overlaps')
  })

  it('reads out the help text with each field', async () => {
    const wrapper = await mountSection()

    const field = wrapper.find('#recycle-bin-days')
    expect(field.attributes('aria-describedby')).toBe('recycle-bin-days-help')
    expect(wrapper.find('#recycle-bin-days-help').text()).toContain('deleted for good')
  })
})
