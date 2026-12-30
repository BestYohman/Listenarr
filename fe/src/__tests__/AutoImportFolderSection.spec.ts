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
  getUpgradeSettings: vi.fn(),
  saveUpgradeSettings: vi.fn(),
  getAutoImportReport: vi.fn(),
  chooseAutoImportBook: vi.fn(),
  getRootFolders: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))
vi.mock('@/components/domain/audiobook/LibraryImportSearchModal.vue', () => ({
  default: { name: 'FindMatch', props: ['item'], emits: ['select', 'close'], template: '<div />' },
}))
vi.mock('@/components/feedback/FolderBrowserModal.vue', () => ({
  default: {
    name: 'FolderBrowser',
    props: ['modelValue'],
    emits: ['update:modelValue', 'close'],
    template: '<div />',
  },
}))

import AutoImportFolderSection from '@/components/settings/AutoImportFolderSection.vue'

const saved = {
  watchedFolder: '/downloads',
  autoImportFolder: '',
  autoImportLibrary: '',
  deleteImportedFromAutoImportFolder: true,
}

const open = async () => {
  const wrapper = mount(AutoImportFolderSection)
  await flushPromises()
  return wrapper
}

describe('AutoImportFolderSection', () => {
  beforeEach(() => {
    api.getUpgradeSettings.mockReset().mockResolvedValue({ ...saved })
    api.saveUpgradeSettings.mockReset().mockImplementation(async (settings: unknown) => settings)
    api.getAutoImportReport.mockReset().mockResolvedValue({ checkedAt: null, items: [] })
    api.chooseAutoImportBook.mockReset().mockResolvedValue(undefined)
    api.getRootFolders
      .mockReset()
      .mockResolvedValue([{ id: 1, name: 'Books', path: '/books', isDefault: true }])
  })

  it('saves the folder that was browsed to, and the library folder', async () => {
    const wrapper = await open()
    await wrapper.find('[data-testid="auto-import-folder-browse"]').trigger('click')
    const browser = wrapper.findComponent({ name: 'FolderBrowser' })
    browser.vm.$emit('update:modelValue', '/drop')
    browser.vm.$emit('close')
    await flushPromises()
    expect(wrapper.findComponent({ name: 'FolderBrowser' }).exists()).toBe(false)

    await wrapper.find('#auto-import-library').setValue('/books')
    await wrapper.find('[data-testid="save-auto-import-folder"]').trigger('click')
    await flushPromises()

    expect(api.saveUpgradeSettings).toHaveBeenCalledWith({
      ...saved,
      autoImportFolder: '/drop',
      autoImportLibrary: '/books',
    })
    expect(wrapper.find('[role="status"]').text()).toBe('Saved.')
  })

  it('lets an unsure book be chosen', async () => {
    api.getUpgradeSettings.mockResolvedValue({ ...saved, autoImportFolder: '/drop' })
    api.getAutoImportReport.mockResolvedValue({
      checkedAt: '2026-12-30T16:00:00Z',
      items: [
        { name: 'Done', message: 'Imported.' },
        { name: 'x1', message: 'Choose the book.', chooseId: 'AB', title: 'Papillon', author: 'H' },
      ],
    })
    const wrapper = await open()
    const buttons = wrapper.findAll('.found button')
    expect(buttons).toHaveLength(1)
    await buttons[0]!.trigger('click')

    const match = wrapper.findComponent({ name: 'FindMatch' })
    expect(match.props('item')).toMatchObject({ detectedTitle: 'Papillon', detectedAuthor: 'H' })
    match.vm.$emit('select', { asin: 'B000000001', region: 'uk', title: 'Papillon' })
    match.vm.$emit('close')
    await flushPromises()

    expect(api.chooseAutoImportBook).toHaveBeenCalledWith('AB', 'B000000001', 'uk')
    expect(wrapper.find('[role="status"]').text()).toContain('Papillon will be imported')
    expect(wrapper.findComponent({ name: 'FindMatch' }).exists()).toBe(false)
  })
})
