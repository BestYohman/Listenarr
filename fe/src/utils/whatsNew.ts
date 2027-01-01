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
import source from '../../../WHATS-NEW.md?raw'

export const REPOSITORY = 'https://github.com/BestYohman/Listenarr'
const FILES = `${REPOSITORY}/blob/feature/sonarr-style-upgrades/`

export interface Piece {
  text: string
  bold?: boolean
  href?: string
}

export interface WhatsNewSection {
  title: string
  items: Piece[][]
}

export interface WhatsNew {
  intro: Piece[][]
  sections: WhatsNewSection[]
}

/** Bold text and links are all that WHATS-NEW.md uses. */
const toPieces = (line: string): Piece[] =>
  line
    .split(/(\*\*[^*]+\*\*|\[[^\]]+\]\([^)]+\))/)
    .filter(Boolean)
    .map((part) => {
      const link = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(part)
      if (link) {
        const target = link[2]!
        return { text: link[1]!, href: target.startsWith('https://') ? target : FILES + target }
      }
      return /^\*\*.+\*\*$/.test(part) ? { text: part.slice(2, -2), bold: true } : { text: part }
    })

/** Reads the list that is also shown on GitHub, so that it is only written once. */
export const parseWhatsNew = (markdown: string): WhatsNew => {
  const result: WhatsNew = { intro: [], sections: [] }
  for (const line of markdown.split(/\r?\n/)) {
    const section = result.sections.at(-1)
    if (line.startsWith('## ')) {
      result.sections.push({ title: line.slice(3).trim(), items: [] })
    } else if (line.startsWith('- ')) {
      section?.items.push(toPieces(line.slice(2).trim()))
    } else if (line.trim() && !line.startsWith('#') && !section) {
      result.intro.push(toPieces(line.trim()))
    }
  }
  return result
}

export const whatsNew = parseWhatsNew(source)
