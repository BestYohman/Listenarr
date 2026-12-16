import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import BookLockNotice from '@/components/domain/audiobook/BookLockNotice.vue'
import { apiService } from '@/services/api'

vi.mock('@/services/api', () => ({
  apiService: { getAudiobookLock: vi.fn(), unlockAudiobook: vi.fn() },
}))

const getLock = vi.mocked(apiService.getAudiobookLock)
const unlock = vi.mocked(apiService.unlockAudiobook)

describe('BookLockNotice', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    getLock.mockReset()
    unlock.mockReset()
  })

  it('shows nothing for a book that is free', async () => {
    getLock.mockResolvedValue({ locked: false, reason: null, canUnlock: false })
    const wrapper = mount(BookLockNotice, { props: { audiobookId: 7 } })
    await flushPromises()

    expect(wrapper.find('[data-testid="book-lock-notice"]').exists()).toBe(false)
  })

  it('unlocks a held book and says what was left on disk', async () => {
    getLock
      .mockResolvedValueOnce({ locked: true, reason: 'An interrupted move.', canUnlock: true })
      .mockResolvedValue({ locked: false, reason: null, canUnlock: false })
    unlock.mockResolvedValue({
      unlocked: true,
      message: 'The book is unlocked. One extra copy stays on disk; you can delete it yourself.',
      leftFiles: ['E:\\Books\\Title.m4b'],
      filesToCheck: [],
    })
    const wrapper = mount(BookLockNotice, {
      props: { audiobookId: 7 },
      attachTo: document.body,
    })
    await flushPromises()
    expect(wrapper.text()).toContain('An interrupted move.')

    await wrapper.get('[data-testid="unlock-book-button"]').trigger('click')
    await flushPromises()

    expect(unlock).toHaveBeenCalledWith(7)
    expect(wrapper.get('[role="status"]').text()).toContain('The book is unlocked.')
    expect(wrapper.text()).toContain('E:\\Books\\Title.m4b')
    expect(wrapper.find('[data-testid="unlock-book-button"]').exists()).toBe(false)
    expect(wrapper.emitted('unlocked')).toHaveLength(1)
    expect(document.activeElement?.getAttribute('role')).toBe('status')
    wrapper.unmount()
  })

  it('drops what an earlier unlock said once the book is locked again', async () => {
    getLock
      .mockResolvedValueOnce({ locked: true, reason: 'An interrupted move.', canUnlock: true })
      .mockResolvedValueOnce({ locked: false, reason: null, canUnlock: false })
      .mockResolvedValue({ locked: true, reason: 'Another interrupted move.', canUnlock: true })
    unlock.mockResolvedValue({
      unlocked: true,
      message: 'The book is unlocked.',
      leftFiles: ['E:\\Books\\Title.m4b'],
      filesToCheck: [],
    })
    const wrapper = mount(BookLockNotice, { props: { audiobookId: 7 } })
    await flushPromises()
    await wrapper.get('[data-testid="unlock-book-button"]').trigger('click')
    await flushPromises()
    await wrapper.vm.refresh()
    await flushPromises()

    expect(wrapper.text()).toContain('Another interrupted move.')
    expect(wrapper.text()).not.toContain('E:\\Books\\Title.m4b')
  })

  it('offers no unlock while the operation still runs', async () => {
    getLock.mockResolvedValue({ locked: true, reason: 'A move is in progress.', canUnlock: false })
    const wrapper = mount(BookLockNotice, { props: { audiobookId: 7 } })
    await flushPromises()

    expect(wrapper.text()).toContain('A move is in progress.')
    expect(wrapper.find('[data-testid="unlock-book-button"]').exists()).toBe(false)
  })
})
