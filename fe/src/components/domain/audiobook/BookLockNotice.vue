<template>
  <section
    v-if="lock?.locked || result"
    class="book-lock-notice"
    aria-labelledby="book-lock-heading"
    data-testid="book-lock-notice"
  >
    <h2 id="book-lock-heading">
      {{ lock?.locked ? 'This book is locked' : 'This book was unlocked' }}
    </h2>
    <p v-if="lock?.locked && !result">{{ lock.reason }}</p>
    <p role="status">{{ result?.message }}</p>
    <ul v-if="result?.leftFiles.length" aria-label="Files left on disk">
      <li v-for="file in result.leftFiles" :key="file">
        <code>{{ file }}</code>
      </li>
    </ul>
    <template v-if="lock?.locked && lock.canUnlock">
      <p>
        Unlocking ends the unfinished job. The book keeps the files the library lists, and no book
        is deleted.
      </p>
      <button
        type="button"
        class="btn btn-primary"
        data-testid="unlock-book-button"
        :disabled="unlocking"
        @click="unlock"
      >
        {{ unlocking ? 'Unlocking...' : 'Unlock this book' }}
      </button>
    </template>
  </section>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue'
import { apiService } from '@/services/api'
import { logger } from '@/utils/logger'
import type { AudiobookLockState, AudiobookUnlockResult } from '@/types'

const props = defineProps<{ audiobookId: number }>()
const emit = defineEmits<{ unlocked: [] }>()

const lock = ref<AudiobookLockState | null>(null)
const result = ref<AudiobookUnlockResult | null>(null)
const unlocking = ref(false)

async function refresh() {
  const id = props.audiobookId
  try {
    const state = await apiService.getAudiobookLock(id)
    if (id === props.audiobookId) lock.value = state
  } catch (error) {
    logger.debug('Could not read whether the book is locked', error)
  }
}

async function unlock() {
  const id = props.audiobookId
  unlocking.value = true
  try {
    const outcome = await apiService.unlockAudiobook(id)
    if (id !== props.audiobookId) return
    result.value = outcome
    await refresh()
    if (outcome.unlocked) emit('unlocked')
  } catch (error) {
    if (id !== props.audiobookId) return
    result.value = {
      unlocked: false,
      message: error instanceof Error ? error.message : 'The book could not be unlocked.',
      leftFiles: [],
    }
  } finally {
    unlocking.value = false
  }
}

watch(
  () => props.audiobookId,
  () => {
    lock.value = null
    result.value = null
    void refresh()
  },
  { immediate: true },
)
</script>

<style scoped>
.book-lock-notice {
  margin: 1rem 2rem;
  padding: 1rem;
  border: 1px solid rgba(255, 152, 0, 0.35);
  border-radius: 6px;
  background: rgba(255, 152, 0, 0.1);
}

.book-lock-notice h2 {
  margin: 0 0 0.5rem;
  font-size: 1.1rem;
}

.book-lock-notice p {
  margin: 0 0 0.5rem;
}

.book-lock-notice p:empty {
  margin: 0;
}

.book-lock-notice code {
  overflow-wrap: anywhere;
}
</style>
