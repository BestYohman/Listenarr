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
import { describe, it, expect } from 'vitest'
import { ConfirmModal } from '@/components/feedback'

describe('ConfirmModal', () => {
  it('renders message and emits confirm', async () => {
    const wrapper = mount(ConfirmModal, {
      props: { visible: true, message: 'Are you sure?', confirmLabel: 'Yes' },
    })
    // Modal content is teleported to document.body; assert message there
    expect(document.body.textContent).toContain('Are you sure?')
    // find save/confirm button rendered by teleport (in document.body)
    const btn = document.querySelector('button.btn-primary') as HTMLButtonElement | null
    expect(btn).not.toBeNull()
    btn!.click()
    // Modal emits 'confirm' on save
    expect(wrapper.emitted()).toHaveProperty('confirm')
  })

  it('closes only the top dialog on Escape', async () => {
    const props = { visible: true, message: 'Sure?' }
    const below = mount(ConfirmModal, { props })
    const above = mount(ConfirmModal, { props })
    const escape = () => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))

    escape()
    expect(above.emitted('cancel')).toHaveLength(1)
    expect(below.emitted('cancel')).toBeUndefined()

    above.unmount()
    escape()
    expect(below.emitted('cancel')).toHaveLength(1)
    below.unmount()
  })

  it('moves focus in, reads out the message, keeps focus inside and gives it back', async () => {
    const opener = document.createElement('button')
    document.body.appendChild(opener)
    opener.focus()
    const wrapper = mount(ConfirmModal, {
      props: { visible: false, message: 'Replace your copy?', confirmLabel: 'Replace' },
      attachTo: document.body,
    })

    await wrapper.setProps({ visible: true })
    await nextTick()
    await nextTick()
    const dialogs = document.querySelectorAll<HTMLElement>('[role="dialog"]')
    const dialog = dialogs[dialogs.length - 1]!
    expect(document.activeElement).toBe(dialog)
    const message = document.getElementById(dialog.getAttribute('aria-describedby')!)
    expect(message?.textContent ?? '').toContain('Replace your copy?')

    const buttons = Array.from(dialog.querySelectorAll('button'))
    buttons[buttons.length - 1]!.focus()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }))
    expect(dialog.contains(document.activeElement)).toBe(true)
    expect(document.activeElement).toBe(buttons[0])

    await wrapper.setProps({ visible: false })
    await nextTick()
    expect(document.activeElement).toBe(opener)
    wrapper.unmount()
    opener.remove()
  })
})
