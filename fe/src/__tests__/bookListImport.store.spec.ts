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
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({
  getApplicationSettings: vi.fn(),
  getLibrary: vi.fn(),
  advancedSearch: vi.fn(),
  getAudibleMetadata: vi.fn(),
  addToLibrary: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))

import { useBookListImportStore } from '@/stores/bookListImport'

const LIST =
  'Title,Author\nDune,Frank Herbert\nThe Trap,Melanie Raabe\nEmma,Jane Austen\nNowhere,Nobody Known'
const options = { qualityProfileId: 3, rootFolderPath: 'G:\\Books', monitored: false }

const audible: Record<string, unknown[]> = {
  Dune: [
    {
      asin: 'B00000DUNE',
      title: 'Dune',
      authors: [{ name: 'Frank Herbert' }],
      description: 'A long text',
      series: [{ name: 'Dune', position: '1' }],
    },
  ],
  'The Trap': [{ asin: 'B000OTHER1', title: 'The Trap', authors: [{ name: 'Someone Else' }] }],
}

describe('bookListImport store', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    setActivePinia(createPinia())
    api.getApplicationSettings.mockResolvedValue({
      defaultSearchRegion: 'us',
      defaultSearchLanguage: 'english',
    })
    api.getLibrary.mockResolvedValue([{ id: 1, title: 'Emma', authors: ['Jane Austen'] }])
    api.advancedSearch.mockImplementation(
      async ({ title }: { title: string }) => audible[title] ?? [],
    )
    api.getAudibleMetadata.mockImplementation(async (asin: string) => ({
      metadata: { asin, title: 'Dune', description: 'A long text' },
    }))
    api.addToLibrary.mockResolvedValue({ message: 'ok', audiobook: { id: 2 } })
  })

  it('sorts the list into found, to choose, not found and already there', async () => {
    const store = useBookListImportStore()
    store.load(LIST, 'list.csv')
    await store.find()

    expect(store.rows.map((row) => row.status)).toEqual(['ready', 'choose', 'owned', 'missing'])
    expect(store.activity).toBe('idle')
    expect(api.addToLibrary).not.toHaveBeenCalled()
  })

  it('adds the found books without monitoring or searching for them', async () => {
    const store = useBookListImportStore()
    store.load(LIST, 'list.csv')
    await store.find()
    await store.add(options)

    expect(api.addToLibrary).toHaveBeenCalledTimes(1)
    expect(api.addToLibrary).toHaveBeenCalledWith(
      expect.objectContaining({ asin: 'B00000DUNE', series: 'Dune', description: 'A long text' }),
      {
        monitored: false,
        qualityProfileId: 3,
        destinationRoot: 'G:\\Books',
        autoSearch: false,
      },
    )
    expect(store.counts.added).toBe(1)
  })

  it("takes the record of the list's ASIN when its author agrees", async () => {
    api.getAudibleMetadata.mockImplementation(async (asin: string) =>
      asin === 'B0UKTITLE1'
        ? { metadata: { asin, title: 'Dune (UK)', authors: [{ name: 'Frank Herbert' }] } }
        : { metadata: { asin, title: 'Dune', authors: [{ name: 'Not Herbert' }] } },
    )
    const store = useBookListImportStore()
    store.load(
      'Title,Author,ASIN\nDune,Frank Herbert,B0UKTITLE1\nDune Messiah,Frank Herbert,B0WRONG001',
      'l.csv',
    )
    await store.find()

    const [right, wrong] = store.rows
    expect(right!.status).toBe('ready')
    expect(right!.match?.asin).toBe('B0UKTITLE1')
    expect(api.advancedSearch).toHaveBeenCalledTimes(2) // only for the wrong ASIN
    expect(wrong!.status).toBe('choose')
    expect(wrong!.candidates[0]?.asin).toBe('B0WRONG001')
    expect(wrong!.note).toContain('B0WRONG001')
  })

  it('searches by name when Audible has no book for the ASIN', async () => {
    api.getAudibleMetadata.mockRejectedValue(Object.assign(new Error('Not found'), { status: 404 }))
    const store = useBookListImportStore()
    store.load('Title,Author,ASIN\nDune,Frank Herbert,B0GONE0001', 'l.csv')
    await store.find()

    expect(store.rows[0]!.status).toBe('ready')
    expect(store.rows[0]!.match?.asin).toBe('B00000DUNE')
  })

  it('goes on where it was after a reload', async () => {
    const before = useBookListImportStore()
    before.load(LIST, 'list.csv')
    await before.find()

    setActivePinia(createPinia())
    const after = useBookListImportStore()
    after.restore()

    expect(after.fileName).toBe('list.csv')
    expect(after.counts.ready).toBe(1)
    await after.add(options)
    expect(after.counts.added).toBe(1)
  })

  it('stops when Audible seems to be away, and keeps those books for later', async () => {
    const store = useBookListImportStore()
    const names = Array.from({ length: 12 }, (_, index) => `Book ${index},Ann Author`)
    store.load(`Title,Author\nDune,Frank Herbert\n${names.join('\n')}`, 'list.csv')
    api.advancedSearch.mockImplementation(
      async ({ title }: { title: string }) => audible[title] ?? [],
    )
    api.getAudibleMetadata.mockRejectedValue(new Error('Timed out'))
    await store.find()

    expect(store.problem).toContain("doesn't answer")
    expect(store.counts.ready).toBe(1)
    expect(store.counts.waiting).toBe(12)
  })

  it('goes on through many books in a row that Audible does not have', async () => {
    const store = useBookListImportStore()
    const names = Array.from({ length: 12 }, (_, index) => `Book ${index},Claire Cook`)
    store.load(`Title,Author\nDune,Frank Herbert\n${names.join('\n')}`, 'list.csv')
    await store.find()

    expect(store.problem).toBe('')
    expect(store.counts.ready).toBe(1)
    expect(store.counts.missing).toBe(12)
  })

  it('stops when the server fails again and again', async () => {
    api.advancedSearch.mockRejectedValue(new Error('Bad gateway'))
    const store = useBookListImportStore()
    store.load(`${LIST}\nFive,Ann Author`, 'list.csv')
    await store.find()

    expect(store.problem).toContain('Bad gateway')
    expect(store.counts.waiting).toBe(4)
  })

  it('marks a book the library turns out to have', async () => {
    api.addToLibrary.mockRejectedValue(Object.assign(new Error('Conflict'), { status: 409 }))
    const store = useBookListImportStore()
    store.load(LIST, 'list.csv')
    await store.find()
    await store.add(options)

    expect(store.counts.owned).toBe(2)
    expect(store.counts.failed).toBe(0)
  })
})
