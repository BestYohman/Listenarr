<!--
  Listenarr - Audiobook Management System
  Copyright (C) 2024-2026 Listenarr Contributors

  This program is free software: you can redistribute it and/or modify
  it under the terms of the GNU Affero General Public License as published
  by the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  This program is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
  GNU Affero General Public License for more details.

  You should have received a copy of the GNU Affero General Public License
  along with this program. If not, see <https://www.gnu.org/licenses/>.
-->
<template>
  <div class="form-section">
    <h3><PhBookOpen aria-hidden="true" /> Books from abook.link</h3>
    <div class="form-body">
      <p class="section-help">
        Listenarr looks up one missing book at a time, 20 to 60 minutes apart, with pauses between
        searching, unlocking and downloading. The times are different every day, and never soon
        after midnight. Each book is looked up at most once in 30 days. When abook.link asks to slow
        down, Listenarr waits, and the second time within a day it turns abook.link off. So it does
        after 3 books in a row whose files can't be found. Only you can turn it on again.
      </p>
      <p data-testid="abook-link-usage">
        <strong>{{ enabled ? 'On.' : 'Off.' }}</strong> {{ usage }}
      </p>
      <p v-if="overview?.usage.problem" class="problem">{{ paused }}</p>
      <p v-if="overview?.plan.first" data-testid="abook-link-first">
        {{ overview.plan.first }} books of your own list go first. For those, NZBKing is searched
        before the other sites.
      </p>
      <div class="save-row">
        <button
          type="button"
          class="btn btn-secondary"
          data-testid="get-one-book"
          :disabled="!enabled || !overview"
          :aria-disabled="busy"
          @click="getOne"
        >
          Get one book now
        </button>
        <span role="status" aria-live="polite" :class="['save-message', { error: failed }]">{{
          about === 'book' ? message : ''
        }}</span>
      </div>
      <template v-if="overview?.plan.latest.length">
        <h4>Latest books</h4>
        <ul class="found" data-testid="abook-link-latest">
          <li v-for="item in overview.plan.latest" :key="item.at">
            <strong>{{ item.title }}</strong>
            <div>{{ item.result }} ({{ new Date(item.at).toLocaleString() }})</div>
          </li>
        </ul>
      </template>

      <h4>NZBKing</h4>
      <p class="section-help">
        Listenarr looks for the files on NZBIndex, Binsearch and, with your own free account,
        NZBKing. {{ nzbKing }}
      </p>
      <FormRow
        label="Feed key"
        label-for="nzbking-key"
        help="The key NZBKing gives you for its RSS feed. Leave this empty to keep the saved key."
      >
        <PasswordInput
          id="nzbking-key"
          v-model="feedKey"
          class="form-input"
          autocomplete="off"
          :placeholder="overview?.nzbKing.hasFeedKey ? 'A key is saved' : 'Not set'"
        />
      </FormRow>
      <FormRow label="User name" label-for="nzbking-name">
        <input
          id="nzbking-name"
          v-model="userName"
          class="form-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
        />
      </FormRow>
      <FormRow
        label="Password"
        label-for="nzbking-password"
        help="Needed because NZB downloads are only for signed-in members. Leave this empty to keep the saved password."
      >
        <PasswordInput
          id="nzbking-password"
          v-model="password"
          class="form-input"
          autocomplete="new-password"
          :placeholder="overview?.nzbKing.hasPassword ? 'A password is saved' : 'Not set'"
        />
      </FormRow>
      <div class="save-row">
        <button
          type="button"
          class="btn btn-primary"
          data-testid="save-nzbking"
          :disabled="!overview"
          :aria-disabled="busy"
          @click="save"
        >
          Save NZBKing account
        </button>
        <button
          type="button"
          class="btn btn-secondary"
          data-testid="test-nzbking"
          :disabled="!canTest"
          :aria-disabled="busy"
          @click="test"
        >
          Test
        </button>
        <span role="status" aria-live="polite" :class="['save-message', { error: failed }]">{{
          about === 'nzbking' ? message : ''
        }}</span>
      </div>

      <h4>Files not found</h4>
      <p class="section-help">
        Books that were unlocked, but whose files were on none of the sites. This list shows what
        was searched for. It is kept encrypted, and never goes into Listenarr's log.
      </p>
      <p v-if="!overview?.notFound">None.</p>
      <button
        v-else-if="!notFound"
        type="button"
        class="btn btn-secondary"
        data-testid="show-not-found"
        @click="showNotFound"
      >
        Show {{ overview.notFound }} with search strings and passwords
      </button>
      <template v-else>
        <ul class="found">
          <li v-for="item in notFound" :key="item.id">
            <strong>{{ item.title }}</strong>
            <dl>
              <dt>Searched for</dt>
              <dd>
                <code>{{ item.searchedFor }}</code>
              </dd>
              <template v-if="item.searchString !== item.searchedFor">
                <dt>From abook.link</dt>
                <dd>
                  <code>{{ item.searchString }}</code>
                </dd>
              </template>
              <dt>Password</dt>
              <dd>
                <code v-if="item.password">{{ item.password }}</code>
                <template v-else>None</template>
              </dd>
              <dt>Result</dt>
              <dd>{{ item.report }} ({{ new Date(item.at).toLocaleString() }})</dd>
            </dl>
            <button
              type="button"
              class="btn btn-secondary"
              :aria-label="`Remove ${item.title} from this list`"
              @click="forget(item.id)"
            >
              Remove from list
            </button>
          </li>
        </ul>
        <button type="button" class="btn btn-secondary" @click="notFound = null">Hide</button>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { PhBookOpen } from '@phosphor-icons/vue'
import PasswordInput from '@/components/form/PasswordInput.vue'
import FormRow from '@/components/settings/FormRow.vue'
import { serverMessage } from '@/composables/useImportFolder'
import { apiService } from '@/services/api'
import type { AbookLinkNotFound, AbookLinkOverview } from '@/types'

const props = defineProps<{ enabled: boolean }>()

const overview = ref<AbookLinkOverview | null>(null)
const notFound = ref<AbookLinkNotFound[] | null>(null)
const feedKey = ref('')
const userName = ref('')
const password = ref('')
const busy = ref(false)
const failed = ref(false)
const message = ref('')
// Which part of the page the message is about
const about = ref<'book' | 'nzbking'>('nzbking')

const usage = computed(() => {
  if (!overview.value) return ''
  const used = overview.value.usage
  const next = overview.value.plan.next
  return (
    `In the last 24 hours: ${used.requestsToday} of ${used.mostRequestsADay} requests and ` +
    `${used.unlocksToday} of ${used.mostUnlocksADay} unlocks. ` +
    `Books looked up in the last 30 days: ${used.booksLookedUp}.` +
    (props.enabled && next ? ` Next one: ${new Date(next).toLocaleString()}.` : '')
  )
})

const paused = computed(() => {
  const until = overview.value?.usage.pausedUntil
  return `${overview.value?.usage.problem}${until ? ` Waiting until ${new Date(until).toLocaleString()}.` : ''}`
})

const canTest = computed(() => {
  const account = overview.value?.nzbKing
  return !!account?.hasFeedKey && !!account.hasPassword && !!account.userName
})

const nzbKing = computed(() => {
  const account = overview.value?.nzbKing
  if (!account || !canTest.value) return 'It is not set up yet.'
  return (
    account.problem ||
    `In the last 24 hours: ${account.searchesToday} of ${account.mostSearchesADay} searches and ` +
      `${account.downloadsToday} of ${account.mostDownloadsADay} NZB files. ` +
      `Your key has about ${account.searchesLeft} of 100 searches left.`
  )
})

const report = (text: string, isError = false) => {
  message.value = text
  failed.value = isError
}

const show = (latest: AbookLinkOverview) => {
  overview.value = latest
  userName.value = latest.nzbKing.userName
}

onMounted(async () => {
  try {
    show(await apiService.getAbookLinkOverview())
  } catch {
    report('This could not be loaded. Refresh the page to try again.', true)
  }
})

// A book takes some minutes, so that its result shows up by itself
const refresh = setInterval(async () => {
  if (!props.enabled || busy.value) return
  try {
    overview.value = await apiService.getAbookLinkOverview()
  } catch {
    // The next time will do
  }
}, 30000)
onUnmounted(() => clearInterval(refresh))

const run = async (
  action: () => Promise<void>,
  otherwise: string,
  part: 'book' | 'nzbking' = 'nzbking',
) => {
  if (busy.value) return
  busy.value = true
  about.value = part
  report('')
  try {
    await action()
  } catch (error) {
    report(serverMessage(error, otherwise), true)
  } finally {
    busy.value = false
  }
}

const getOne = () =>
  run(
    async () => {
      overview.value = await apiService.getOneAbookLinkBook()
      report('It starts within a minute. With the pauses it can take up to 10 minutes.')
    },
    'It did not work. Try again.',
    'book',
  )

const save = () =>
  run(async () => {
    show(
      await apiService.saveNzbKing({
        feedKey: feedKey.value.trim(),
        userName: userName.value.trim(),
        password: password.value,
      }),
    )
    feedKey.value = ''
    password.value = ''
    report('Saved.')
  }, 'The account could not be saved. Try again.')

const test = () =>
  run(async () => {
    report('Testing...')
    const result = await apiService.testNzbKing()
    report(result.message, !result.success)
    overview.value = await apiService.getAbookLinkOverview()
  }, 'The test did not work. Try again.')

const showNotFound = () =>
  run(async () => {
    notFound.value = await apiService.getAbookLinkNotFound()
  }, 'The list could not be loaded. Try again.')

const forget = (id: number) =>
  run(async () => {
    await apiService.forgetAbookLinkNotFound(id)
    notFound.value = notFound.value?.filter((item) => item.id !== id) ?? null
    if (overview.value) overview.value.notFound = notFound.value?.length ?? 0
  }, 'It could not be removed. Try again.')
</script>

<style scoped>
h3 {
  margin: 2rem 0 1.5rem 0;
  padding: 0.5rem 0;
  font-size: 1.2rem;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 0.625rem;
  color: #fff;
}

h3 svg {
  color: var(--brand-500);
}

h4 {
  margin: 1.75rem 0 0.5rem;
  color: #fff;
}

.form-body {
  padding: 1.25rem;
  border-radius: 6px;
  border: 1px solid #333;
  box-shadow: 0 4px 14px rgba(0, 0, 0, 0.6);
  background-color: #232323;
}

.section-help {
  margin: 0 0 1rem;
  color: #adb5bd;
}

.problem {
  color: #ffc078;
}

.form-input {
  width: 100%;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
  font-family: inherit;
}

.save-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 1rem;
  margin-top: 1.25rem;
}

.save-message {
  color: #8ce99a;
}

.save-message.error {
  color: #ff8787;
}

.found {
  margin: 0 0 1rem;
  padding: 0;
  list-style: none;
}

.found li {
  padding: 1rem 0;
  border-top: 1px solid #333;
  overflow-wrap: anywhere;
}

dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 0.35rem 1rem;
  margin: 0.6rem 0 0.8rem;
}

dt {
  color: #adb5bd;
}

dd {
  margin: 0;
}

@media (max-width: 600px) {
  dl {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
