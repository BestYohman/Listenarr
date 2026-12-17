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
// Finds the Audible record of a book that is only known by name. Without audio there is no running
// time to tell a right match from a wrong one, so title and author both have to agree.
import type { SearchResult } from '@/types'
import type { ListedBook } from '@/utils/bookList'
import { detectedAuthorsMatch, matchTitle, pickBestMatch } from '@/utils/matching/identity'
import { catalogueDurationSeconds } from '@/utils/matching/confidence'
import { isAbridgedFormat } from '@/utils/textUtils'

export interface BookListMatch {
  /** Set only when the book is sure. */
  match: SearchResult | null
  /** What to choose from, the likeliest first. */
  candidates: SearchResult[]
}

const MAX_CANDIDATES = 6
/** A recording this much shorter than another of the same book is a shortened one. */
const SHORTENED = 0.75

/** "Dead Man's Bones (China Bayles #13)" without the part in brackets. */
export function plainTitle(title: string): string {
  return title.replace(/\s*[([][^)\]]*#\s*\d[^)\]]*[)\]]\s*$/, '').trim() || title
}

function authorWords(name: string): string[] {
  return name
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/\b(?:jr|sr|ph\.?\s?d|m\.?\s?d)\b\.?/g, ' ')
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean)
}

/** The same first and last name: "Patrick D. Smith" and "Patrick Smith". */
function isSamePerson(left: string, right: string): boolean {
  const a = authorWords(left)
  const b = authorWords(right)
  return a.length > 1 && b.length > 1 && a[0] === b[0] && a.at(-1) === b.at(-1)
}

/** One author in common is enough: lists often leave out a co-author. */
export function hasAuthorOf(listed: string, actual: string[]): boolean {
  const names = [listed, ...listed.split(/\s*[,;&]\s*/)].filter((name) => name.trim())
  return names.some(
    (name) =>
      detectedAuthorsMatch(name, actual) || actual.some((author) => isSamePerson(name, author)),
  )
}

export function isSameTitle(listed: string, title: string, subtitle?: string): boolean {
  const wanted = [matchTitle(listed), matchTitle(plainTitle(listed))].filter(Boolean)
  const offered = [matchTitle(title), matchTitle(`${title} ${subtitle ?? ''}`)]
  return wanted.some((name) => offered.includes(name))
}

const authorsOf = (result: SearchResult) =>
  (result.authors ?? []).map((author) => author.name?.trim() ?? '').filter(Boolean)

function isTitleOf(book: ListedBook, result: SearchResult): boolean {
  return (
    isSameTitle(book.title, result.title ?? '', result.subtitle) ||
    !!pickBestMatch([result], book.title)
  )
}

/** The same series with another number: "Must Love Dogs" is also the first half of its sequels. */
function hasOtherNumber(book: ListedBook, result: SearchResult): boolean {
  if (!book.series || !book.number) return false
  const series = result.series as unknown
  const entries = Array.isArray(series)
    ? (series as { name?: string; position?: string }[])
    : [{ name: series as string | undefined, position: result.seriesNumber }]
  const wanted = matchTitle(book.series)
  const numbers = entries
    .filter(({ name, position }) => {
      const other = matchTitle(name ?? '')
      return !!other && !!position && (other.includes(wanted) || wanted.includes(other))
    })
    .map(({ position }) => Number.parseFloat(position!))
  const number = Number.parseFloat(book.number)
  return Number.isFinite(number) && numbers.length > 0 && !numbers.includes(number)
}

const isAbridged = (result: SearchResult) =>
  isAbridgedFormat((result as { bookFormat?: string }).bookFormat ?? '')

/** Of several recordings of one book: a complete one, and then the one Audible puts first. */
function bestRecording(results: SearchResult[]): SearchResult {
  const complete = results.filter((result) => !isAbridged(result))
  const pool = complete.length > 0 ? complete : results
  const longest = Math.max(...pool.map((result) => catalogueDurationSeconds(result) ?? 0))
  return (
    pool.find((result) => (catalogueDurationSeconds(result) ?? 0) >= longest * SHORTENED) ??
    pool[0]!
  )
}

export function matchListedBook(book: ListedBook, results: SearchResult[]): BookListMatch {
  const usable = results.filter((result) => !!result.asin && !!result.title)
  const isRight = (result: SearchResult) =>
    isTitleOf(book, result) && hasAuthorOf(book.author, authorsOf(result))
  const sure = usable.filter((result) => isRight(result) && !hasOtherNumber(book, result))
  const rank = (result: SearchResult) =>
    (sure.includes(result) ? 4 : 0) +
    (isTitleOf(book, result) ? 2 : 0) +
    (hasAuthorOf(book.author, authorsOf(result)) ? 1 : 0)
  const match = sure.length > 0 ? bestRecording(sure) : null
  const candidates = usable
    .map((result, index) => ({ result, index, rank: result === match ? 9 : rank(result) }))
    .sort((left, right) => right.rank - left.rank || left.index - right.index)
    .slice(0, MAX_CANDIDATES)
    .map(({ result }) => result)
  return { match, candidates }
}
