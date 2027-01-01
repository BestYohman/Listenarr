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
  getAbookLinkOverview: vi.fn(),
  getOneAbookLinkBook: vi.fn(),
  saveNzbKing: vi.fn(),
  testNzbKing: vi.fn(),
  getAbookLinkNotFound: vi.fn(),
  forgetAbookLinkNotFound: vi.fn(),
}))
vi.mock('@/services/api', () => ({ apiService: api }))

import AbookLinkSection from '@/components/settings/AbookLinkSection.vue'

const overview = (nzbKing = {}, notFound = 0, usage = {}, plan = {}) => ({
  plan: { next: null, first: 0, latest: [], ...plan },
  usage: {
    requestsToday: 3,
    mostRequestsADay: 200,
    unlocksToday: 1,
    mostUnlocksADay: 10,
    booksLookedUp: 12,
    ...usage,
  },
  nzbKing: {
    hasFeedKey: false,
    userName: '',
    hasPassword: false,
    searchesLeft: 98,
    searchesToday: 2,
    mostSearchesADay: 24,
    downloadsToday: 0,
    mostDownloadsADay: 20,
    ...nzbKing,
  },
  notFound,
})
const setUp = { hasFeedKey: true, userName: 'me', hasPassword: true }

const open = async (enabled = false) => {
  const wrapper = mount(AbookLinkSection, { props: { enabled } })
  await flushPromises()
  return wrapper
}

describe('AbookLinkSection', () => {
  beforeEach(() => {
    for (const mock of Object.values(api)) mock.mockReset()
    api.getAbookLinkOverview.mockResolvedValue(overview())
  })

  it('shows what was used and why it waits', async () => {
    api.getAbookLinkOverview.mockResolvedValue(
      overview({}, 0, { problem: 'Slow down.', pausedUntil: '2026-12-31T20:00:00Z' }),
    )
    const wrapper = await open()

    const usage = wrapper.find('[data-testid="abook-link-usage"]').text()
    expect(usage).toContain('Off.')
    expect(usage).toContain('3 of 200 requests and 1 of 10 unlocks')
    expect(wrapper.find('.problem').text()).toContain('Slow down. Waiting until')
  })

  it('gets one book when asked, and only when abook.link is on', async () => {
    const plan = {
      first: 303,
      latest: [{ at: '2026-12-31T17:00:00Z', title: 'A Book', result: 'Sent to SABnzbd.' }],
    }
    api.getOneAbookLinkBook.mockResolvedValue(overview({}, 0, {}, plan))
    const off = await open()
    expect(off.find('[data-testid="get-one-book"]').attributes('disabled')).toBeDefined()

    const wrapper = await open(true)
    await wrapper.find('[data-testid="get-one-book"]').trigger('click')
    await flushPromises()

    expect(api.getOneAbookLinkBook).toHaveBeenCalledOnce()
    expect(wrapper.findAll('[role="status"]').map((status) => status.text())).toEqual([
      expect.stringContaining('It starts within a minute'),
      '',
    ])
    expect(wrapper.find('[data-testid="abook-link-first"]').text()).toContain('303 books')
    expect(wrapper.find('[data-testid="abook-link-latest"]').text()).toContain('Sent to SABnzbd.')
  })

  it('saves the account and forgets the secrets on the page', async () => {
    api.saveNzbKing.mockResolvedValue(overview(setUp))
    const wrapper = await open()
    expect(wrapper.find('[data-testid="test-nzbking"]').attributes('disabled')).toBeDefined()

    await wrapper.find('#nzbking-key').setValue(' key ')
    await wrapper.find('#nzbking-name').setValue('me')
    await wrapper.find('#nzbking-password').setValue('secret')
    await wrapper.find('[data-testid="save-nzbking"]').trigger('click')
    await flushPromises()

    expect(api.saveNzbKing).toHaveBeenCalledWith({
      feedKey: 'key',
      userName: 'me',
      password: 'secret',
    })
    expect((wrapper.find('#nzbking-password').element as HTMLInputElement).value).toBe('')
    expect((wrapper.find('#nzbking-key').element as HTMLInputElement).value).toBe('')
    expect(wrapper.findAll('[role="status"]')[1]!.text()).toBe('Saved.')
  })

  it('shows what was used of the NZBKing account', async () => {
    api.getAbookLinkOverview.mockResolvedValue(overview(setUp))
    const wrapper = await open()

    expect(wrapper.text()).toContain('2 of 24 searches and 0 of 20 NZB files')
    expect(wrapper.text()).toContain('about 98 of 100 searches left')
  })

  it('says what is wrong when the test fails', async () => {
    api.getAbookLinkOverview.mockResolvedValue(overview(setUp))
    api.testNzbKing.mockResolvedValue({ success: false, message: 'Wrong password.' })
    const wrapper = await open()

    await wrapper.find('[data-testid="test-nzbking"]').trigger('click')
    await flushPromises()

    const status = wrapper.findAll('[role="status"]')[1]!
    expect(status.text()).toBe('Wrong password.')
    expect(status.classes()).toContain('error')
  })

  it('shows search strings only when asked, and removes one', async () => {
    api.getAbookLinkOverview.mockResolvedValue(overview({}, 1))
    api.getAbookLinkNotFound.mockResolvedValue([
      {
        id: 5,
        title: 'A Book',
        at: '2026-12-31T12:00:00Z',
        searchString: 'Example_ABOOK',
        searchedFor: 'Example',
        password: 'pw',
        report: 'NZBIndex: nothing found.',
      },
    ])
    const wrapper = await open()
    expect(api.getAbookLinkNotFound).not.toHaveBeenCalled()

    await wrapper.find('[data-testid="show-not-found"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('.found code').map((code) => code.text())).toEqual([
      'Example',
      'Example_ABOOK',
      'pw',
    ])

    await wrapper.find('.found button').trigger('click')
    await flushPromises()
    expect(api.forgetAbookLinkNotFound).toHaveBeenCalledWith(5)
    expect(wrapper.text()).toContain('None.')
  })
})
