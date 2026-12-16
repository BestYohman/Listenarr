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
    <p ref="message" role="status" tabindex="-1">{{ result?.message }}</p>
    <template v-if="result?.leftFiles.length">
      <h3 id="book-lock-extra">Extra copies you can delete</h3>
      <ul aria-labelledby="book-lock-extra">
        <li v-for="file in result.leftFiles" :key="file">
          <code>{{ file }}</code>
        </li>
      </ul>
    </template>
    <template v-if="result?.filesToCheck.length">
      <h3 id="book-lock-check">Files to check before you delete any</h3>
      <ul aria-labelledby="book-lock-check">
        <li v-for="file in result.filesToCheck" :key="file">
          <code>{{ file }}</code>
        </li>
      </ul>
    </template>
    <template v-if="lock?.locked && lock.canUnlock">
      <p>
        Unlocking ends the unfinished job. The book keeps the files the library lists, and no book
        is deleted.
      </p>
      <button
        type="button"
        class="btn btn-primary"
        data-testid="unlock-book-button"
        :aria-disabled="unlocking"
        @click="unlock"
      >
        {{ unlocking ? 'Unlocking...' : 'Unlock this book' }}
      </button>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { apiService } from '@/services/api'
import { useMoveJobsStore } from '@/stores/moveJobs'
import { logger } from '@/utils/logger'
import type { AudiobookLockState, AudiobookUnlockResult } from '@/types'

const props = defineProps<{ audiobookId: number }>()
const emit = defineEmits<{ unlocked: [] }>()

const lock = ref<AudiobookLockState | null>(null)
const result = ref<AudiobookUnlockResult | null>(null)
const unlocking = ref(false)
const message = ref<HTMLElement | null>(null)
const moveJobsStore = useMoveJobsStore()

// A finished or failed move changes whether the book is held, also while this page stays open.
const moveStates = computed(() =>
  (moveJobsStore.trackedJobs ?? [])
    .filter((job) => job.audiobookId === props.audiobookId)
    .map((job) => `${job.jobId}:${job.status}`)
    .join(),
)

async function refresh() {
  const id = props.audiobookId
  try {
    const state = await apiService.getAudiobookLock(id)
    if (id !== props.audiobookId) return
    lock.value = state
    // Locked again after an unlock, or free after a failed one: what that answer said no longer holds.
    if (result.value?.unlocked === state.locked) result.value = null
  } catch (error) {
    logger.debug('Could not read whether the book is locked', error)
  }
}

async function unlock() {
  if (unlocking.value) return
  const id = props.audiobookId
  unlocking.value = true
  try {
    const outcome = await apiService.unlockAudiobook(id)
    if (id !== props.audiobookId) return
    result.value = outcome
    await refresh()
    if (outcome.unlocked) emit('unlocked')
    // Without the button, keyboard focus would fall back to the top of the page.
    await nextTick()
    if (!lock.value?.canUnlock) message.value?.focus()
  } catch (error) {
    if (id !== props.audiobookId) return
    result.value = {
      unlocked: false,
      message: error instanceof Error ? error.message : 'The book could not be unlocked.',
      leftFiles: [],
      filesToCheck: [],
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
watch(moveStates, () => void refresh())

const timer = setInterval(() => {
  if (lock.value?.locked && !unlocking.value) void refresh()
}, 15000)
onUnmounted(() => clearInterval(timer))

defineExpose({ refresh })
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

.book-lock-notice h3 {
  margin: 0.5rem 0 0.25rem;
  font-size: 1rem;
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
