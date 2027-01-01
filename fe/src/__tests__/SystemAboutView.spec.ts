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
import { flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({ getUpdateStatus: vi.fn() }))
vi.mock('@/services/api', () => ({ apiService: api }))

import SystemAboutView from '@/views/system/SystemAboutView.vue'
import { parseWhatsNew, whatsNew } from '@/utils/whatsNew'

const open = async () => {
  const wrapper = mount(SystemAboutView, { global: { stubs: { RouterLink: RouterLinkStub } } })
  await flushPromises()
  return wrapper
}

describe('SystemAboutView', () => {
  beforeEach(() => {
    api.getUpdateStatus.mockReset()
    api.getUpdateStatus.mockResolvedValue({
      currentVersion: '1.11.5-upgrades.97',
      currentBuild: 97,
      latestBuild: 98,
      updateAvailable: true,
    })
  })

  it('shows the version, the build and what changed', async () => {
    const wrapper = await open()

    expect(wrapper.find('[data-testid="about-version"]').text()).toBe('1.11.5')
    const build = wrapper.find('[data-testid="about-build"]')
    expect(build.text()).toContain('97')
    expect(build.text()).toContain('build 98 is out')
    expect(build.find('a').attributes('href')).toContain('/releases/tag/upgrades-97')
    expect(wrapper.find('#about-adds').text()).toBe('What this version adds')
    expect(wrapper.findAll('[data-testid="about-day"]').length).toBe(whatsNew.sections.length - 1)
  })

  it('still shows the changes when the version cannot be loaded', async () => {
    api.getUpdateStatus.mockRejectedValue(new Error('no'))
    const wrapper = await open()

    expect(wrapper.find('[data-testid="about-version"]').text()).toBe('Could not be loaded')
    expect(wrapper.find('[data-testid="about-build"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-testid="about-day"]').length).toBeGreaterThan(5)
  })
})

describe('parseWhatsNew', () => {
  it('reads sections, bold text and links', () => {
    const parsed = parseWhatsNew(
      '# Title\r\n\r\nSee [the guide](FORK.md).\r\n\r\n## Today\n\n- **New.** A [site](https://example.com) <b>x</b>\n- Two\n',
    )

    expect(parsed.intro).toEqual([
      [
        { text: 'See ' },
        { text: 'the guide', href: expect.stringMatching(/^https:\/\/github\.com\/.+\/FORK\.md$/) },
        { text: '.' },
      ],
    ])
    expect(parsed.sections).toEqual([
      {
        title: 'Today',
        items: [
          [
            { text: 'New.', bold: true },
            { text: ' A ' },
            { text: 'site', href: 'https://example.com' },
            { text: ' <b>x</b>' },
          ],
          [{ text: 'Two' }],
        ],
      },
    ])
  })

  it('understands every line of the list itself', () => {
    expect(whatsNew.intro.length).toBe(1)
    expect(whatsNew.sections.every((section) => section.items.length > 0)).toBe(true)
    const text = JSON.stringify(whatsNew)
    expect(text).not.toContain('**')
    expect(text).not.toContain('](')
  })
})
