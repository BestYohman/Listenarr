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
import { describe, expect, it } from 'vitest'
import { parseBookList } from '@/utils/bookList'
import { matchListedBook } from '@/utils/matching/bookListMatch'
import type { SearchResult } from '@/types'

const result = (title: string, author: string, extra: Record<string, unknown> = {}) =>
  ({
    asin: `B0${title}${JSON.stringify(extra)}`,
    title,
    authors: [{ name: author }],
    ...extra,
  }) as unknown as SearchResult

describe('parseBookList', () => {
  it('reads the columns by name, with a byte order mark, quotes and other columns', () => {
    const { books, duplicates, untitled } = parseBookList(
      '\uFEFFBook id,Author,Title,Series,Number,Folder\r\n' +
        '1,"LaHaye, Tim","Nicolae: The ""Rise""",Left Behind,3,E:\\Books\r\n' +
        '2,Alex North,The Angel Maker,,,E:\\Books\r\n' +
        '3,Alex North,Angel Maker,,,E:\\Other\r\n' +
        '4,Alex North,,,,E:\\Other\r\n',
    )

    expect(books).toEqual([
      { title: 'Nicolae: The "Rise"', author: 'LaHaye, Tim', series: 'Left Behind', number: '3' },
      { title: 'The Angel Maker', author: 'Alex North' },
    ])
    expect(duplicates).toBe(1)
    expect(untitled).toBe(1)
  })

  it('leaves out a second line with the same ASIN', () => {
    const { books, duplicates } = parseBookList(
      'Title,Author,ASIN\nNo Good Deed,Allison Brennan,b0176m2z16\nNo Good Deed (Copy),Allison Brennan,B0176M2Z16',
    )
    expect(books).toEqual([
      { title: 'No Good Deed', author: 'Allison Brennan', asin: 'B0176M2Z16' },
    ])
    expect(duplicates).toBe(1)
  })

  it('reads a list that uses semicolons', () => {
    expect(parseBookList('Title;Author\nDune;Frank Herbert').books).toEqual([
      { title: 'Dune', author: 'Frank Herbert' },
    ])
  })

  it('says what is missing', () => {
    expect(() => parseBookList('Dune,Frank Herbert')).toThrow('called Title')
    expect(() => parseBookList('Title,Author\n')).toThrow('no books')
  })
})

describe('matchListedBook', () => {
  it('takes the complete recording of two', () => {
    const abridged = result('The Ghost', 'Danielle Steel', {
      lengthMinutes: 337,
      bookFormat: 'abridged',
    })
    const complete = result('The Ghost', 'Danielle Steel', {
      lengthMinutes: 658,
      bookFormat: 'unabridged',
    })

    const found = matchListedBook({ title: 'The Ghost', author: 'Danielle Steel' }, [
      abridged,
      complete,
    ])

    expect(found.match).toBe(complete)
    expect(found.candidates).toEqual([complete, abridged])
  })

  it('never takes a book by another author for granted', () => {
    const found = matchListedBook({ title: 'The Trap', author: 'Melanie Raabe' }, [
      result('The Trap', 'Catherine Ryan Howard'),
    ])

    expect(found.match).toBeNull()
    expect(found.candidates).toHaveLength(1)
  })

  it('does not take a sequel that shares the first half of its title', () => {
    const sequel = result('Must Love Dogs', 'Claire Cook', {
      subtitle: 'New Leash on Life',
      series: [{ name: 'Must Love Dogs', position: '2' }],
    })

    const first = { title: 'Must Love Dogs', author: 'Claire Cook', series: 'Must Love Dogs' }
    expect(matchListedBook({ ...first, number: '1' }, [sequel]).match).toBeNull()
    expect(
      matchListedBook({ ...first, title: 'Must Love Dogs: New Leash on Life', number: '2' }, [
        sequel,
      ]).match,
    ).toBe(sequel)
  })

  it('knows an author with or without a middle initial or a co-author', () => {
    const island = result('Forever Island', 'Patrick Smith')
    expect(
      matchListedBook({ title: 'Forever Island', author: 'Patrick D. Smith' }, [island]).match,
    ).toBe(island)
    const child = result('Child of Mine', 'Beverly Lewis')
    expect(
      matchListedBook({ title: 'Child of Mine', author: 'David Lewis, Beverly Lewis' }, [child])
        .match,
    ).toBe(child)
  })
})
