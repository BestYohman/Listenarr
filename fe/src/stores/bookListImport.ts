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
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import type { Audiobook, SearchResult } from '@/types'
import { apiService } from '@/services/api'
import { getApiValidationError } from '@/services/apiErrors'
import { ASIN_PATTERN, searchAsin, searchFields, usableInRegion } from '@/services/audiobookSearch'
import { enrichMatch, MatchRecordNotFoundError, normalizeGenres } from '@/services/matchMetadata'
import { useConfigurationStore } from '@/stores/configuration'
import { parseBookList, type ListedBook } from '@/utils/bookList'
import { normalizeSearchRegion } from '@/utils/languageMapping'
import { logger } from '@/utils/logger'
import { hasAuthorOf, matchListedBook, plainTitle } from '@/utils/matching/bookListMatch'
import { matchTitle } from '@/utils/matching/identity'

export type BookListStatus =
  | 'waiting' // not looked up yet
  | 'ready' // its record is known
  | 'choose' // Audible has something like it
  | 'missing' // Audible has nothing like it
  | 'owned' // in the library before
  | 'added' // put in the library by this list
  | 'failed' // could not be put in the library
  | 'skipped' // left out by the user

export interface BookListRow extends ListedBook {
  id: number
  status: BookListStatus
  match: SearchResult | null
  candidates: SearchResult[]
  /** Why the row is where it is, when that needs saying. */
  note?: string
}

export interface BookListAddOptions {
  qualityProfileId: number
  rootFolderPath?: string
  monitored: boolean
}

const STORAGE_KEY = 'listenarr-book-list'
const CANDIDATE_POOL = 10
// Audible being away looks the same as a book it does not have, so a long run of nothing stops the
// search instead of filing every remaining book under "not found".
const EMPTY_ANSWERS_BEFORE_PAUSE = 8
const FAILURES_BEFORE_PAUSE = 3
const ROWS_BETWEEN_SAVES = 10

/** What the list needs of a result. Descriptions would not fit in the browser's storage. */
function compact(result: SearchResult): SearchResult {
  const series = result.series as unknown
  return {
    id: result.id,
    asin: result.asin,
    title: result.title,
    subtitle: result.subtitle,
    authors: result.authors?.map(({ name }) => ({ name })),
    narrators: result.narrators?.map(({ name }) => ({ name })),
    lengthMinutes: result.lengthMinutes,
    runtime: result.runtime,
    language: result.language,
    region: result.region,
    releaseDate: result.releaseDate,
    publisher: result.publisher,
    series: Array.isArray(series)
      ? series.map(({ name, position, asin }) => ({ name, position, asin }))
      : series,
    seriesNumber: result.seriesNumber,
    seriesAsin: result.seriesAsin,
    genres: normalizeGenres(result.genres),
    imageUrl: result.imageUrl,
    metadataSource: result.metadataSource,
    bookFormat: (result as { bookFormat?: string }).bookFormat,
  } as unknown as SearchResult
}

const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Unknown error')

/**
 * A list of books on its way into the library: looked up first, then added. Kept in the browser, so
 * it goes on after a reload, and in the store, so it goes on while other pages are open.
 */
export const useBookListImportStore = defineStore('bookListImport', () => {
  const configStore = useConfigurationStore()

  const rows = ref<BookListRow[]>([])
  const fileName = ref('')
  const duplicates = ref(0)
  const untitled = ref(0)
  const activity = ref<'idle' | 'finding' | 'adding'>('idle')
  /** Why the work stopped by itself. */
  const problem = ref('')
  let run = 0

  const countOf = (status: BookListStatus) =>
    rows.value.filter((row) => row.status === status).length
  const counts = computed<Record<BookListStatus, number>>(() => ({
    waiting: countOf('waiting'),
    ready: countOf('ready'),
    choose: countOf('choose'),
    missing: countOf('missing'),
    owned: countOf('owned'),
    added: countOf('added'),
    failed: countOf('failed'),
    skipped: countOf('skipped'),
  }))

  function save() {
    try {
      if (rows.value.length === 0) localStorage.removeItem(STORAGE_KEY)
      else
        localStorage.setItem(
          STORAGE_KEY,
          JSON.stringify({
            rows: rows.value,
            fileName: fileName.value,
            duplicates: duplicates.value,
            untitled: untitled.value,
          }),
        )
    } catch (error) {
      logger.warn('The book list could not be kept for a reload', error)
    }
  }

  function restore() {
    if (rows.value.length > 0) return
    try {
      const kept = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null')
      if (!Array.isArray(kept?.rows)) return
      rows.value = kept.rows
      fileName.value = kept.fileName ?? ''
      duplicates.value = kept.duplicates ?? 0
      untitled.value = kept.untitled ?? 0
    } catch {
      /* An unreadable list starts empty */
    }
  }

  function clear() {
    stop()
    rows.value = []
    fileName.value = ''
    duplicates.value = 0
    untitled.value = 0
    problem.value = ''
    save()
  }

  /** Replaces the list. Throws an Error that says what is wrong with the text. */
  function load(text: string, name: string) {
    const parsed = parseBookList(text)
    clear()
    rows.value = parsed.books.map((book, id) => ({
      ...book,
      id,
      status: 'waiting',
      match: null,
      candidates: [],
    }))
    fileName.value = name
    duplicates.value = parsed.duplicates
    untitled.value = parsed.untitled
    save()
  }

  function stop() {
    run++
    activity.value = 'idle'
    save()
  }

  function pause(reason: string) {
    problem.value = reason
    stop()
  }

  const region = () => normalizeSearchRegion(configStore.applicationSettings?.defaultSearchRegion)

  async function search(title: string, author: string, language: string) {
    const results = await searchFields(
      { title, ...(author ? { author } : {}) },
      { region: region(), language, cap: CANDIDATE_POOL },
    )
    return usableInRegion(results, region())
  }

  /** The record of the list's ASIN; empty when Audible has none for it in this region. */
  async function recordOf(asin: string): Promise<SearchResult[]> {
    try {
      return usableInRegion(await searchAsin(asin, region()), region())
    } catch (error) {
      if ((error as { status?: number })?.status === 404) return []
      throw error
    }
  }

  /**
   * By the ASIN of the list when it has one. Its record is taken if the author agrees: the title
   * may differ (a UK title, a subtitle), but another author means a wrong ASIN.
   */
  async function lookUp(book: ListedBook): Promise<ReturnType<typeof matchListedBook>> {
    if (!book.asin || !ASIN_PATTERN.test(book.asin)) return lookUpByName(book)
    const records = await recordOf(book.asin)
    const record = records[0]
    const authors = (record?.authors ?? []).map(({ name }) => name ?? '').filter(Boolean)
    if (record && hasAuthorOf(book.author, authors)) return { match: record, candidates: [record] }
    const byName = await lookUpByName(book)
    const others = byName.candidates.filter(({ asin }) => asin !== record?.asin)
    return { match: byName.match, candidates: record ? [record, ...others] : others }
  }

  /** In the language of the settings first; a translated book is only found without it. */
  async function lookUpByName(book: ListedBook) {
    const language = configStore.applicationSettings?.defaultSearchLanguage ?? 'english'
    const firstAuthor = book.author.split(/\s*[,;&]\s*/)[0] ?? ''
    const title = plainTitle(book.title)
    const shortTitle = title.split(/[:([]/)[0]!.trim() || title

    const results = await search(title, firstAuthor, language)
    const found = matchListedBook(book, results)
    if (found.match) return found
    const known = new Set(results.map((result) => result.asin))
    const more = await search(shortTitle, firstAuthor, 'all')
    return matchListedBook(book, [...results, ...more.filter(({ asin }) => !known.has(asin))])
  }

  function settle(row: BookListRow, found: ReturnType<typeof matchListedBook>) {
    row.candidates = found.candidates.map(compact)
    row.match = found.match ? compact(found.match) : null
    row.status = found.match ? 'ready' : found.candidates.length > 0 ? 'choose' : 'missing'
    row.note =
      row.asin && found.match?.asin !== row.asin && row.status !== 'missing'
        ? `The list's ASIN ${row.asin} was not used: Audible has no such book here, or it is by someone else.`
        : undefined
  }

  /** Asked by title and by ASIN, so a long list and a large library stay quick. */
  function libraryLookup(library: Audiobook[]): (book: ListedBook) => boolean {
    const asins = new Set(library.map(({ asin }) => asin?.toUpperCase()).filter(Boolean))
    const byTitle = new Map<string, Audiobook[]>()
    for (const owned of library) {
      const title = owned.title ?? ''
      for (const key of new Set([
        matchTitle(title),
        matchTitle(`${title} ${owned.subtitle ?? ''}`),
      ])) {
        byTitle.set(key, [...(byTitle.get(key) ?? []), owned])
      }
    }
    return (book) =>
      (!!book.asin && asins.has(book.asin)) ||
      [matchTitle(book.title), matchTitle(plainTitle(book.title))].some((key) =>
        byTitle.get(key)?.some((owned) => hasAuthorOf(book.author, owned.authors ?? [])),
      )
  }

  /** Whether Audible still answers for a book of this list it found before. Unknown: yes. */
  async function isAnswering(): Promise<boolean> {
    const known = rows.value.find((row) => row.match?.asin)?.match?.asin
    if (!known) return true
    try {
      return (await recordOf(known)).length > 0
    } catch {
      return false
    }
  }

  async function find() {
    if (activity.value !== 'idle') return
    const current = ++run
    activity.value = 'finding'
    problem.value = ''
    try {
      await configStore.loadApplicationSettings()
      const library = await apiService.getLibrary()
      if (current !== run) return
      const isInLibrary = libraryLookup(library)
      for (const row of rows.value) {
        if (row.status === 'waiting' && isInLibrary(row)) row.status = 'owned'
      }
      save()
    } catch (error) {
      if (current === run) pause(`Your library could not be read. ${messageOf(error)}`)
      return
    }

    let empty: BookListRow[] = []
    let failures = 0
    let done = 0
    for (const row of rows.value) {
      if (row.status !== 'waiting') continue
      try {
        const found = await lookUp(row)
        if (current !== run) return
        settle(row, found)
        failures = 0
        empty = found.candidates.length === 0 ? [...empty, row] : []
        if (empty.length >= EMPTY_ANSWERS_BEFORE_PAUSE) {
          // Books Audible doesn't have often come in a row, all by one author. A book it found
          // before tells whether it is away or simply has none of them.
          if (!(await isAnswering())) {
            if (current !== run) return
            for (const unsure of empty) unsure.status = 'waiting'
            pause(
              `Audible found nothing for ${empty.length} books in a row, and doesn't answer for a book it found before either. Try again later.`,
            )
            return
          }
          if (current !== run) return
          empty = []
        }
      } catch (error) {
        if (current !== run) return
        logger.debug('A book of the list could not be looked up', error)
        // It stays waiting, so the next search asks for it again
        row.note = `The last search failed. ${messageOf(error)}`
        if (++failures >= FAILURES_BEFORE_PAUSE) {
          pause(`Searching failed ${failures} times in a row. ${messageOf(error)}`)
          return
        }
      }
      if (++done % ROWS_BETWEEN_SAVES === 0) save()
    }
    stop()
  }

  async function addRow(row: BookListRow, options: BookListAddOptions) {
    const match = row.match!
    const metadata = await enrichMatch(match, region())
    await apiService.addToLibrary(metadata, {
      monitored: options.monitored,
      qualityProfileId: options.qualityProfileId,
      destinationRoot: options.rootFolderPath,
      autoSearch: false,
    })
  }

  async function add(options: BookListAddOptions) {
    if (activity.value !== 'idle') return
    const current = ++run
    activity.value = 'adding'
    problem.value = ''
    let failures = 0
    let done = 0
    for (const row of rows.value) {
      if (row.status !== 'ready' || !row.match) continue
      try {
        await addRow(row, options)
        row.status = 'added'
        row.note = undefined
        failures = 0
      } catch (error) {
        const profileError = getApiValidationError(error, 'qualityProfileId')
        if (profileError) {
          pause(profileError.message)
          return
        }
        if ((error as { status?: number })?.status === 409) {
          row.status = 'owned'
          failures = 0
        } else if (error instanceof MatchRecordNotFoundError) {
          row.status = 'choose'
          row.note = 'Audible lists this one but has no details for it. Choose another.'
          row.match = null
        } else {
          row.status = 'failed'
          row.note = messageOf(error)
          if (++failures >= FAILURES_BEFORE_PAUSE) {
            pause(`Adding failed ${failures} times in a row. ${messageOf(error)}`)
            return
          }
        }
      }
      // A book that was under way when Stop was pressed is finished, and marked, first
      if (current !== run) {
        save()
        return
      }
      if (++done % ROWS_BETWEEN_SAVES === 0) save()
    }
    stop()
  }

  function retryFailed() {
    for (const row of rows.value) if (row.status === 'failed') row.status = 'ready'
    save()
  }

  function pick(row: BookListRow, match: SearchResult) {
    row.match = match
    row.status = 'ready'
    row.note = undefined
    save()
  }

  function reconsider(row: BookListRow) {
    row.match = null
    row.status = row.candidates.length > 0 ? 'choose' : 'missing'
    save()
  }

  function skip(row: BookListRow) {
    row.status = 'skipped'
    save()
  }

  /** Looks one book up under another name. */
  async function searchAgain(row: BookListRow, title: string, author: string) {
    const results = await search(title.trim(), author.trim(), 'all')
    row.candidates = results.slice(0, CANDIDATE_POOL).map(compact)
    row.match = null
    row.status = results.length > 0 ? 'choose' : 'missing'
    row.note = undefined
    save()
  }

  return {
    rows,
    fileName,
    duplicates,
    untitled,
    activity,
    problem,
    counts,
    restore,
    clear,
    load,
    stop,
    find,
    add,
    retryFailed,
    pick,
    reconsider,
    skip,
    searchAgain,
  }
})
