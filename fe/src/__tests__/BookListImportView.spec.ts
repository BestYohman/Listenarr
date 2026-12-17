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
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({
  getApplicationSettings: vi.fn(),
  getQualityProfiles: vi.fn(),
  getRootFolders: vi.fn(),
  getLibrary: vi.fn(),
  advancedSearch: vi.fn(),
  getAudibleMetadata: vi.fn(),
  addToLibrary: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))

import BookListImportView from '@/views/library/BookListImportView.vue'
import { useBookListImportStore } from '@/stores/bookListImport'

async function open() {
  const pinia = createPinia()
  setActivePinia(pinia)
  const store = useBookListImportStore()
  store.load('Title,Author\nThe Trap,Melanie Raabe', 'list.csv')
  const wrapper = mount(BookListImportView, {
    global: {
      plugins: [pinia],
      stubs: { RouterLink: { template: '<a><slot /></a>' } },
    },
  })
  await flushPromises()
  return { wrapper, store }
}

describe('BookListImportView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    api.getApplicationSettings.mockResolvedValue({ defaultSearchRegion: 'us' })
    api.getQualityProfiles.mockResolvedValue([{ id: 3, name: 'Any', isDefault: true }])
    api.getRootFolders.mockResolvedValue([
      { id: 1, name: 'Books', path: 'G:\\Books', isDefault: true },
    ])
    api.getLibrary.mockResolvedValue([])
    api.advancedSearch.mockResolvedValue([
      { asin: 'B000OTHER1', title: 'The Trap', authors: [{ name: 'Someone Else' }] },
    ])
    api.getAudibleMetadata.mockResolvedValue({
      metadata: { asin: 'B000OTHER1', title: 'The Trap' },
    })
    api.addToLibrary.mockResolvedValue({ audiobook: { id: 2 } })
  })

  it('asks about a doubtful book, then adds it unmonitored', async () => {
    const { wrapper, store } = await open()
    const addButton = () => wrapper.get<HTMLButtonElement>('[data-testid="book-list-add"]')
    expect(addButton().element.disabled).toBe(true)

    await wrapper.get('[data-testid="book-list-find"]').trigger('click')
    await flushPromises()
    expect(store.counts.choose).toBe(1)
    expect(wrapper.get('[role="status"]').text()).toContain('1 to choose')

    await wrapper.get('.candidate').trigger('click')
    expect(addButton().text()).toBe('Add 1 book')
    await addButton().trigger('click')
    await flushPromises()

    expect(api.addToLibrary).toHaveBeenCalledWith(
      expect.objectContaining({ asin: 'B000OTHER1' }),
      expect.objectContaining({ monitored: false, destinationRoot: 'G:\\Books' }),
    )
    expect(store.counts.added).toBe(1)
  })

  it('says what is wrong with a file that is not a list', async () => {
    const { wrapper } = await open()
    const input = wrapper.get<HTMLInputElement>('#book-list-file')
    const file = { name: 'notes.txt', text: async () => 'just some words' }
    Object.defineProperty(input.element, 'files', { value: [file], configurable: true })
    await input.trigger('change')
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('called Title')
  })
})
