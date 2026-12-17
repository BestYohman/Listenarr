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
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { describe, it, expect, vi, afterEach } from 'vitest'
import ManualSearchModal from '@/components/domain/search/ManualSearchModal.vue'
import * as apiModule from '@/services/api'

const { apiService } = apiModule

if (!(apiService as unknown as Record<string, unknown>).getEnabledIndexers) {
  ;(apiService as unknown as { getEnabledIndexers: () => Promise<unknown[]> }).getEnabledIndexers =
    async () => []
}
if (!(apiService as unknown as Record<string, unknown>).searchByApi) {
  ;(apiService as unknown as { searchByApi: () => Promise<unknown[]> }).searchByApi = async () => []
}
if (!(apiService as unknown as Record<string, unknown>).getDefaultQualityProfile) {
  ;(
    apiService as unknown as {
      getDefaultQualityProfile: () => Promise<{ id: number }>
    }
  ).getDefaultQualityProfile = async () => ({ id: 1 })
}
if (!(apiService as unknown as Record<string, unknown>).scoreSearchResults) {
  ;(
    apiService as unknown as {
      scoreSearchResults: () => Promise<unknown[]>
    }
  ).scoreSearchResults = async () => []
}

type ManualSearchResult = {
  id: string
  title?: string
  downloadType?: string
  resultUrl?: string
  source?: string
  nzbUrl?: string
  sourceLink?: string
  productUrl?: string
  publishedDate?: string
  size?: number
  quality?: string
  format?: string
  language?: string
}

type QualityScore = {
  searchResult: ManualSearchResult
  totalScore: number
  scoreBreakdown: Record<string, unknown>
  rejectionReasons: string[]
  isRejected: boolean
  smartScore?: number
  smartScoreBreakdown?: Record<string, unknown>
}

type QualityScoresMap =
  | Map<string, QualityScore>
  | { value?: Map<string, QualityScore>; set?: (k: string, v: QualityScore) => void }

describe('ManualSearchModal.vue', () => {
  const stubs = {
    PhMagnifyingGlass: true,
    PhX: true,
    PhSpinner: true,
    PhArrowClockwise: true,
    PhArrowUp: true,
    PhArrowDown: true,
    PhXCircle: true,
    PhDownloadSimple: true,
    PhArrowsDownUp: true,
    // Ensure ScorePopover renders its default slot in tests so the inner badge is present
    ScorePopover: { template: '<div><slot /></div>' },
    Modal: { template: '<div><slot name="header" /><slot /></div>' },
    ModalHeader: { template: '<div><slot /></div>' },
    ModalBody: { template: '<div><slot /></div>' },
  }

  // Helper to set `results` on the component instance in a way that works
  // whether the component exposes a ref (`.value`) or an unwrapped array.
  const setResultsOnVm = (vm: unknown, r: unknown) => {
    if (vm && vm.results && typeof vm.results === 'object' && 'value' in vm.results) {
      vm.results.value = r
    } else if (vm) {
      vm.results = r
    }
  }

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('uses details page for Usenet title links instead of direct NZB', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: 'https://indexer/info/123',
        title: 'Test Usenet',
        downloadType: 'Usenet',
        resultUrl: '',
        sourceLink: 'https://indexer/info/123',
        nzbUrl: 'https://indexer/download/123.nzb',
        source: 'altHUB',
        size: 123,
      },
    ])

    await nextTick()

    const anchor = wrapper.find('a.title-text')
    expect(anchor.exists()).toBe(true)
    expect(anchor.attributes('href')).toBe('https://indexer/info/123')
  })

  it('uses canonical result URL for DDL title links and hides invalid age', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: '7a5b7a7d-3300-4dc2-97a8-1c1f5ac1e2b7',
        title: "Alice's Adventures in Wonderland",
        downloadType: 'DDL',
        resultUrl: 'https://archive.org/details/alices_adventures_1003',
        source: 'ia (Internet Archive)',
        publishedDate: '',
        size: 73_000_000,
      },
    ])

    await nextTick()

    const anchor = wrapper.find('a.title-text')
    expect(anchor.exists()).toBe(true)
    expect(anchor.attributes('href')).toBe('https://archive.org/details/alices_adventures_1003')
    expect(wrapper.find('tbody .col-age').text()).toBe('-')
    expect(wrapper.text()).not.toContain('NaN years')
  })

  it('normalizes ISO language codes before rendering badges', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: 'lang-deu',
        title: 'German Language Test',
        language: 'deu',
        downloadType: 'DDL',
        resultUrl: 'https://archive.org/details/german-test',
        source: 'ia',
        size: 0,
      },
    ])

    await nextTick()

    const langBadge = wrapper.find('.language-badge')
    expect(langBadge.exists()).toBe(true)
    expect(langBadge.text()).toBe('German')
  })

  it('does not show language badge when language is Unknown', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: 'u2',
        title: 'Lang Test',
        language: 'Unknown',
        downloadType: 'Usenet',
        resultUrl: 'https://indexer/info/2',
        source: 'alt',
        size: 0,
      },
    ])

    await nextTick()

    const langBadge = wrapper.find('.language-badge')
    expect(langBadge.exists()).toBe(false)
  })

  it('does not show duplicate format fallback when format equals quality', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: 'q1',
        title: 'Format Fallback Test',
        quality: 'FLAC',
        format: 'FLAC',
        downloadType: 'Torrent',
        resultUrl: 'https://indexer/info/4',
        source: 'test',
        size: 0,
      },
    ])

    await nextTick()

    const badge = wrapper.find('.col-quality .quality-badge')
    expect(badge.exists()).toBe(true)
    expect(badge.text()).toContain('FLAC')
    // Should not contain duplicate 'FLAC' after the dot
    expect(badge.text()).not.toContain('FLAC · FLAC')
  })

  it('shows rejection reason instead of score for rejected results', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    const fake = {
      id: 'r3',
      title: 'Rejected Test',
      downloadType: 'Torrent',
      resultUrl: 'https://indexer/info/3',
      source: 'test',
      size: 0,
    }

    setResultsOnVm(vm, [fake])

    const scoreObj: QualityScore = {
      searchResult: fake,
      totalScore: -1,
      scoreBreakdown: {},
      rejectionReasons: ['No seeds'],
      isRejected: true,
    }

    // Try to set via .value (ref) when available
    if (
      vm.qualityScores &&
      (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value &&
      typeof (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value!.set === 'function'
    ) {
      ;(
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value!.set('r3', scoreObj)
    }

    // Also set directly on the unwrapped proxy for compatibility with test runner behavior
    if (
      vm.qualityScores &&
      typeof (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).set === 'function'
    ) {
      ;(
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).set!('r3', scoreObj)
    }

    await nextTick()

    const badge = wrapper.find('.col-score .score-badge.rejected')
    expect(badge.exists()).toBe(true)
    // Badge should read 'Rejected'
    expect(badge.text()).toContain('Rejected')
    // The title/hover should contain the rejection reason
    expect(badge.attributes('title')).toContain('No seeds')
  })

  it('shows Smart total as the score badge when smartScore is present', async () => {
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: true, audiobook: null },
      global: { stubs },
    })
    const vm = wrapper.vm as unknown as {
      results: ManualSearchResult[]
      qualityScores?: QualityScoresMap
    }

    setResultsOnVm(vm, [
      {
        id: 'r1',
        title: 'Smart Score Test',
        downloadType: 'Torrent',
        resultUrl: 'https://indexer/info/1',
        source: 'test',
        size: 0,
      },
    ])

    // Provide a quality score with a smartScore. Ensure both ref.value and unwrapped Map get the entry
    const scoreObj: QualityScore = {
      searchResult: vm.results[0],
      totalScore: 47,
      scoreBreakdown: { Quality: 65 },
      rejectionReasons: [],
      isRejected: false,
      smartScore: 12345,
      smartScoreBreakdown: { Quality: 65000 },
    }

    // Try to set via .value (ref) when available
    if (
      vm.qualityScores &&
      (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value &&
      typeof (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value!.set === 'function'
    ) {
      ;(
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).value!.set('r1', scoreObj)
    }

    // Also set directly on the unwrapped proxy for compatibility with test runner behavior
    if (
      vm.qualityScores &&
      typeof (
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).set === 'function'
    ) {
      ;(
        vm.qualityScores as unknown as {
          value?: Map<string, QualityScore>
          set?: (k: string, v: QualityScore) => void
        }
      ).set!('r1', scoreObj)
    }

    // As a last-resort replace the Map entirely
    // Provide smartScoreBreakdown so the visible total is computed from component averages
    scoreObj.smartScore = 1234.5
    scoreObj.smartScoreBreakdown = { Quality: 90000, Format: 8500, Seed: 2000 }
    vm.qualityScores = new Map([['r1', scoreObj]])

    await nextTick()

    const badge = wrapper.find('.col-score .score-badge')
    expect(badge.exists()).toBe(true)
    // Normalized components: Quality=90, Format=85, Seed=20 -> avg ~65
    expect(badge.text()).toContain('65')
  })

  it('loads and attaches score data after search completes', async () => {
    vi.spyOn(apiService, 'getEnabledIndexers').mockResolvedValue([
      { id: 1, name: 'Test', implementation: 'Test', additionalSettings: null } as never,
    ])
    vi.spyOn(apiService, 'searchByApi').mockResolvedValue([
      {
        guid: 'score-result-1',
        title: 'Scored Result',
        size: 1024,
        publishDate: new Date().toISOString(),
        indexer: 'TestIndexer',
        indexerId: 1,
      } as never,
    ])
    vi.spyOn(apiService, 'getDefaultQualityProfile').mockResolvedValue({ id: 77 } as never)
    vi.spyOn(apiService, 'scoreSearchResults').mockImplementation(
      async (_profileId, searchResults) =>
        [
          {
            searchResult: searchResults[0],
            totalScore: 88,
            scoreBreakdown: { Quality: 88 },
            rejectionReasons: [],
            isRejected: false,
          },
        ] as never,
    )

    const wrapper = mount(ManualSearchModal, {
      props: {
        isOpen: false,
        audiobook: { id: 99, title: 'Target Book', authors: ['Author Name'] },
      },
      global: { stubs },
    })

    await wrapper.setProps({ isOpen: true })

    const start = Date.now()
    while (Date.now() - start < 3000) {
      await nextTick()
      const badge = wrapper.find('.col-score .score-badge')
      if (badge.exists() && badge.text().includes('88')) {
        break
      }
      await new Promise((resolve) => setTimeout(resolve, 25))
    }

    expect(apiService.getDefaultQualityProfile).toHaveBeenCalledTimes(1)
    expect(apiService.scoreSearchResults).toHaveBeenCalledTimes(1)

    const badge = wrapper.find('.col-score .score-badge')
    expect(badge.exists()).toBe(true)
    expect(badge.text()).toContain('88')
  })

  it('searches without the edition, which few release names have', async () => {
    vi.spyOn(apiService, 'getEnabledIndexers').mockResolvedValue([
      { id: 1, name: 'Test', implementation: 'Test', additionalSettings: null } as never,
    ])
    const searchByApi = vi.spyOn(apiService, 'searchByApi').mockResolvedValue([])
    const wrapper = mount(ManualSearchModal, {
      props: {
        isOpen: false,
        audiobook: {
          id: 99,
          title: 'Harry Potter and the Deathly Hallows (Full-Cast Edition)',
          authors: ['J.K. Rowling'],
        },
      },
      global: { stubs },
    })

    await wrapper.setProps({ isOpen: true })

    await vi.waitFor(() => expect(searchByApi).toHaveBeenCalled())
    expect(searchByApi.mock.calls[0]?.[1]).toBe('Harry Potter and the Deathly Hallows J.K. Rowling')
  })

  it('never shows the results of one book under another', async () => {
    vi.spyOn(apiService, 'getEnabledIndexers').mockResolvedValue([
      { id: 1, name: 'Test', implementation: 'Test', additionalSettings: null } as never,
    ])
    vi.spyOn(apiService, 'scoreSearchResults').mockResolvedValue([])
    let answerFirst: (results: unknown[]) => void = () => {}
    vi.spyOn(apiService, 'searchByApi')
      .mockImplementationOnce(() => new Promise((resolve) => (answerFirst = resolve)) as never)
      .mockResolvedValue([
        { id: 'b', title: 'Release of book B', size: 1, source: 'Test' },
      ] as never)
    const wrapper = mount(ManualSearchModal, {
      props: { isOpen: false, audiobook: { id: 1, title: 'Book A', authors: ['Author'] } },
      global: { stubs },
    })

    await wrapper.setProps({ isOpen: true })
    await vi.waitFor(() => expect(apiService.searchByApi).toHaveBeenCalledTimes(1))
    await wrapper.setProps({ isOpen: false })
    await wrapper.setProps({
      isOpen: true,
      audiobook: { id: 2, title: 'Book B', authors: ['Author'] },
    })
    await vi.waitFor(() => expect(wrapper.text()).toContain('Release of book B'))
    answerFirst([{ id: 'a', title: 'Release of book A', size: 1, source: 'Test' }])
    await new Promise((resolve) => setTimeout(resolve, 20))

    expect(wrapper.text()).toContain('Release of book B')
    expect(wrapper.text()).not.toContain('Release of book A')
  })

  describe('with three indexers', () => {
    const open = async (answers: Record<string, () => Promise<unknown[]>>) => {
      vi.spyOn(apiService, 'getEnabledIndexers').mockResolvedValue([
        { id: 1, name: 'Good', implementation: 'Newznab', enableInteractiveSearch: true },
        { id: 2, name: 'Broken', implementation: 'Newznab', enableInteractiveSearch: true },
        { id: 3, name: 'Off', implementation: 'Newznab', enableInteractiveSearch: false },
      ] as never)
      vi.spyOn(apiService, 'getDefaultQualityProfile').mockResolvedValue({ id: 1 } as never)
      vi.spyOn(apiService, 'scoreSearchResults').mockResolvedValue([])
      vi.spyOn(apiService, 'searchByApi').mockImplementation(
        (id: string) => (answers[id]?.() ?? Promise.resolve([])) as never,
      )
      const wrapper = mount(ManualSearchModal, {
        props: { isOpen: false, audiobook: { id: 1, title: 'The Book', authors: ['Ann Writer'] } },
        global: { stubs },
      })
      await wrapper.setProps({ isOpen: true })
      return wrapper
    }
    const release = (id: string, title: string, size: number) => ({
      id,
      title,
      size,
      source: 'Good',
    })

    it('says which one failed and why, and leaves out the one that is off', async () => {
      const wrapper = await open({
        1: async () => [release('a', 'Ann Writer - The Book', 5)],
        2: async () => {
          throw Object.assign(new Error('HTTP error'), {
            body: JSON.stringify({ message: 'It does not accept the API key.' }),
          })
        },
      })

      await vi.waitFor(() =>
        expect(wrapper.get('[role="status"]').text()).toContain('1 result found'),
      )
      expect(wrapper.get('.search-problems').text()).toContain(
        'Broken could not be searched. It does not accept the API key.',
      )
      const searched = vi.mocked(apiService.searchByApi).mock.calls.map(([id]) => id)
      expect(searched).toEqual(['1', '2'])
    })

    it('sorts by a heading without searching again', async () => {
      const wrapper = await open({
        1: async () => [release('a', 'Small', 5), release('b', 'Large', 50)],
      })
      await vi.waitFor(() =>
        expect(wrapper.get('[role="status"]').text()).toContain('2 results found'),
      )

      await wrapper.get('th.col-size button').trigger('click')

      expect(wrapper.findAll('.title-text').map((title) => title.text())).toEqual([
        'Large',
        'Small',
      ])
      expect(wrapper.get('th.col-size').attributes('aria-sort')).toBe('descending')
      expect(apiService.searchByApi).toHaveBeenCalledTimes(2)
    })

    it('looks for the title alone when nothing was found with the author', async () => {
      const wrapper = await open({})

      await vi.waitFor(() => expect(wrapper.text()).toContain('only the title was searched'))
      await vi.waitFor(() =>
        expect(wrapper.get('[role="status"]').text()).toContain('0 results found'),
      )
      const queries = vi.mocked(apiService.searchByApi).mock.calls.map(([, query]) => query)
      expect(queries).toEqual([
        'The Book Ann Writer',
        'The Book Ann Writer',
        'The Book',
        'The Book',
      ])
    })
  })
})
