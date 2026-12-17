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
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'

const browseDirectory = vi.fn()
const validatePath = vi.fn()
vi.mock('@/services/api', () => ({ apiService: { browseDirectory, validatePath } }))

const share = '\\\\192.168.2.52\\Download\\AudioBooks'
const find = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!

const type = async (selector: string, value: string) => {
  const input = find<HTMLInputElement>(selector)
  input.value = value
  input.dispatchEvent(new Event('input', { bubbles: true }))
  // Browsers send this when the field is left, also by a click on Save.
  input.dispatchEvent(new Event('change', { bubbles: true }))
  await flushPromises()
}

const submit = async () => {
  find<HTMLFormElement>('form').dispatchEvent(
    new Event('submit', { bubbles: true, cancelable: true }),
  )
  await flushPromises()
}

describe('RemotePathMappingModal', () => {
  let wrapper: VueWrapper

  beforeEach(async () => {
    browseDirectory.mockReset().mockResolvedValue({ currentPath: 'Computer', items: [] })
    validatePath.mockReset().mockResolvedValue({ isValid: true, message: 'Directory is valid' })
    const Modal = (await import('@/components/feedback/RemotePathMappingModal.vue')).default
    wrapper = mount(Modal, {
      props: {
        visible: true,
        editingMapping: null,
        downloadClients: [{ id: 'qb', name: 'qBittorrent' }] as never,
      },
      attachTo: document.body,
    })
    await flushPromises()
    const select = find<HTMLSelectElement>('#download-client')
    select.value = 'qb'
    select.dispatchEvent(new Event('change', { bubbles: true }))
    await type('#remote-path', '/home/me/Download/AudioBooks')
  })

  afterEach(() => {
    wrapper.unmount()
    document.body.innerHTML = ''
  })

  it('saves a network folder that was typed instead of chosen', async () => {
    await type('#local-path', share)
    await submit()

    expect(wrapper.emitted('save')?.[0]?.[0]).toMatchObject({
      downloadClientId: 'qb',
      remotePath: '/home/me/Download/AudioBooks',
      localPath: share,
    })
  })

  it('says what is missing instead of sending an empty folder', async () => {
    await submit()

    expect(wrapper.emitted('save')).toBeUndefined()
    expect(find('[role="alert"]').textContent).toContain('Enter or choose the folder')

    await type('#local-path', share)
    expect(document.querySelector('[role="alert"]')).toBeNull()
  })

  it('does not offer the list of drives as a folder', async () => {
    find<HTMLButtonElement>('button[aria-label="Browse folders"]').click()
    await flushPromises()

    expect(browseDirectory).toHaveBeenCalled()
    const inputs = Array.from(document.querySelectorAll<HTMLInputElement>('input.browser-input'))
    expect(inputs.map((input) => input.value)).not.toContain('Computer')
  })
})
