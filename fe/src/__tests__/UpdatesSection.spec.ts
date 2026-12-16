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
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'

const getUpdateStatus = vi.fn()
const checkForUpdates = vi.fn()
const installUpdate = vi.fn()
const setAutomaticUpdates = vi.fn()
vi.mock('@/services/api', () => ({
  apiService: { getUpdateStatus, checkForUpdates, installUpdate, setAutomaticUpdates },
}))

const status = (changes: Record<string, unknown> = {}) => ({
  currentVersion: '1.11.5-upgrades.30',
  currentBuild: 30,
  latestBuild: 30,
  releaseUrl: null,
  updateAvailable: false,
  canInstall: true,
  automatic: true,
  state: 'idle',
  message: 'Build 30 is the newest.',
  isProblem: false,
  lastCheckedAt: null,
  ...changes,
})
const available = {
  latestBuild: 31,
  updateAvailable: true,
  releaseUrl: 'https://github.com/BestYohman/Listenarr/releases/tag/upgrades-31',
  message: 'Build 31 is available.',
}

const mountSection = async () => {
  const Section = (await import('@/components/settings/UpdatesSection.vue')).default
  const wrapper = mount(Section, { attachTo: document.body })
  await flushPromises()
  return wrapper
}

describe('UpdatesSection', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    getUpdateStatus.mockReset().mockResolvedValue(status())
    checkForUpdates.mockReset().mockResolvedValue(status(available))
    installUpdate.mockReset()
    setAutomaticUpdates.mockReset()
  })

  afterEach(() => {
    vi.useRealTimers()
    document.body.innerHTML = ''
  })

  it('offers a new build after a check, with a link to what is new', async () => {
    const wrapper = await mountSection()
    expect(wrapper.find('[data-testid="install-update"]').exists()).toBe(false)

    await wrapper.get('[data-testid="check-updates"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[role="status"]').text()).toBe('Build 31 is available.')
    expect(wrapper.get('[data-testid="install-update"]').text()).toBe('Install build 31 now')
    expect(wrapper.get('a').attributes('href')).toBe(available.releaseUrl)
    wrapper.unmount()
  })

  it('follows an update through the restart and loads the new page', async () => {
    const reload = vi.fn()
    vi.stubGlobal('location', { ...window.location, reload })
    getUpdateStatus.mockResolvedValueOnce(status(available))
    installUpdate.mockResolvedValue(
      status({ ...available, state: 'downloading', message: 'Downloading build 31.' }),
    )
    const wrapper = await mountSection()
    await wrapper.get('[data-testid="install-update"]').trigger('click')
    await flushPromises()
    expect(document.activeElement?.getAttribute('role')).toBe('status')

    getUpdateStatus
      .mockResolvedValueOnce(
        status({ ...available, state: 'restarting', message: 'Restarting with build 31.' }),
      )
      .mockRejectedValueOnce(new Error('Network error'))
      .mockResolvedValue(status({ currentBuild: 31, latestBuild: null, message: 'Running.' }))
    await vi.advanceTimersByTimeAsync(3000)
    expect(wrapper.get('[role="status"]').text()).toBe('Restarting with build 31.')
    await vi.advanceTimersByTimeAsync(3000)
    expect(wrapper.get('[role="status"]').text()).toBe('Restarting with build 31.')
    await vi.advanceTimersByTimeAsync(3000)
    expect(wrapper.get('[role="status"]').text()).toContain('now runs build 31')
    await vi.advanceTimersByTimeAsync(3000)
    expect(reload).toHaveBeenCalledOnce()
    vi.unstubAllGlobals()
    wrapper.unmount()
  })

  it('says why when the old build was put back', async () => {
    getUpdateStatus.mockResolvedValueOnce(status({ ...available, state: 'restarting' }))
    const wrapper = await mountSection()
    getUpdateStatus.mockResolvedValue(
      status({ message: 'Build 31 did not start, so build 30 was put back.', isProblem: true }),
    )
    await vi.advanceTimersByTimeAsync(3000)

    expect(wrapper.get('[role="status"]').text()).toContain('build 30 was put back')
    expect(wrapper.get('[data-testid="check-updates"]').attributes('aria-disabled')).toBe('false')
    wrapper.unmount()
  })

  it('turns automatic updates off', async () => {
    setAutomaticUpdates.mockResolvedValue(status({ automatic: false }))
    const wrapper = await mountSection()
    await wrapper.get('[data-testid="automatic-updates"]').setValue(false)
    await flushPromises()

    expect(setAutomaticUpdates).toHaveBeenCalledWith(false)
    expect(wrapper.get('[role="status"]').text()).toContain('only installed when you ask')
    wrapper.unmount()
  })
})
