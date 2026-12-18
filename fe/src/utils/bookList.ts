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
// A list of books in a text file, such as a spreadsheet saved as CSV.
import { matchTitle } from '@/utils/matching/identity'

export interface ListedBook {
  title: string
  author: string
  series?: string
  number?: string
  asin?: string
}

export interface ParsedBookList {
  books: ListedBook[]
  /** Lines that name a book the list already had. */
  duplicates: number
  /** Lines without a title. */
  untitled: number
}

const COLUMNS: Record<keyof ListedBook, string[]> = {
  title: ['title', 'booktitle', 'book', 'name'],
  author: ['author', 'authors', 'authorname', 'writer'],
  series: ['series', 'seriesname', 'seriestitle'],
  number: ['number', 'seriesnumber', 'booknumber', 'position', 'no', 'volume', 'vol'],
  asin: ['asin', 'audibleid', 'audibleasin'],
}

const columnKey = (value: string) => value.toLowerCase().replace(/[^a-z]/g, '')

/** Rows and cells of delimited text. A quoted cell can hold the delimiter, quotes and line ends. */
export function parseDelimited(text: string, delimiter: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  const endCell = () => {
    row.push(cell.trim())
    cell = ''
  }
  const endRow = () => {
    endCell()
    if (row.some(Boolean)) rows.push(row)
    row = []
  }
  for (let index = 0; index < text.length; index++) {
    const character = text[index]!
    if (quoted) {
      if (character !== '"') cell += character
      else if (text[index + 1] === '"') {
        cell += '"'
        index++
      } else quoted = false
    } else if (character === '"' && !cell.trim()) {
      cell = ''
      quoted = true
    } else if (character === delimiter) endCell()
    else if (character === '\n') endRow()
    else if (character !== '\r') cell += character
  }
  endRow()
  return rows
}

const bookKey = (book: ListedBook) =>
  `${matchTitle(book.title)}|${book.author.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '')}`

/** Reads the list by the names of its columns. Throws an Error that says what is missing. */
export function parseBookList(text: string): ParsedBookList {
  const content = text.replace(/^\uFEFF/, '')
  const firstLine = content.split('\n', 1)[0] ?? ''
  const delimiter = [',', ';', '\t'].reduce((best, candidate) =>
    firstLine.split(candidate).length > firstLine.split(best).length ? candidate : best,
  )
  const [header = [], ...rows] = parseDelimited(content, delimiter)
  const names = header.map(columnKey)
  const columnOf = (field: keyof ListedBook) =>
    COLUMNS[field].map((name) => names.indexOf(name)).find((index) => index >= 0) ?? -1
  const columns = {
    title: columnOf('title'),
    author: columnOf('author'),
    series: columnOf('series'),
    number: columnOf('number'),
    asin: columnOf('asin'),
  }
  if (columns.title < 0 || columns.author < 0) {
    throw new Error(
      'The first line has to name the columns, with at least one called Title and one called Author.',
    )
  }

  const books = new Map<string, ListedBook>()
  const asins = new Set<string>()
  let duplicates = 0
  let untitled = 0
  for (const row of rows) {
    const cell = (index: number) => (index < 0 ? '' : (row[index] ?? ''))
    const book: ListedBook = {
      title: cell(columns.title),
      author: cell(columns.author),
      series: cell(columns.series) || undefined,
      number: cell(columns.number) || undefined,
      asin: cell(columns.asin).toUpperCase() || undefined,
    }
    if (!book.title) untitled++
    else if (books.has(bookKey(book)) || (book.asin && asins.has(book.asin))) duplicates++
    else {
      books.set(bookKey(book), book)
      if (book.asin) asins.add(book.asin)
    }
  }
  if (books.size === 0) throw new Error('The list has no books in it.')
  return { books: [...books.values()], duplicates, untitled }
}
