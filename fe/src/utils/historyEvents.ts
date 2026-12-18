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
// How the History page names and groups the events the server records.
import type { HistoryEntry } from '@/types'

export type HistoryFilter =
  | 'main'
  | 'grabbed'
  | 'imported'
  | 'failed'
  | 'deleted'
  | 'renamed'
  | 'all'

const DELETED = ['Deleted', 'File Removed', 'FileDeleted', 'LibraryDeleted', 'Removed']
const RENAMED = ['Renamed', 'Moved', 'Organized', 'FileMoved']
const IMPORTED = ['Imported', 'ReleaseUpgraded']

/** The event types each filter shows; none means every type. Failed goes by outcome instead. */
export const HISTORY_FILTERS: { value: HistoryFilter; label: string; eventTypes?: string[] }[] = [
  {
    value: 'main',
    label: 'Main events',
    eventTypes: [
      'Grabbed',
      ...IMPORTED,
      'DownloadFailed',
      'ImportFailed',
      'Added',
      ...DELETED,
      ...RENAMED,
    ],
  },
  { value: 'grabbed', label: 'Grabbed', eventTypes: ['Grabbed'] },
  { value: 'imported', label: 'Imported', eventTypes: IMPORTED },
  { value: 'failed', label: 'Failed' },
  { value: 'deleted', label: 'Deleted', eventTypes: DELETED },
  { value: 'renamed', label: 'Renamed or moved', eventTypes: RENAMED },
  { value: 'all', label: 'Every event' },
]

const LABELS: Record<string, string> = {
  Grabbed: 'Grabbed',
  Imported: 'Imported',
  ReleaseUpgraded: 'Upgraded',
  DownloadCompleted: 'Download finished',
  DownloadFailed: 'Download failed',
  ImportStarted: 'Import started',
  ImportFailed: 'Import failed',
  ImportRetry: 'Import retried',
  FileCopied: 'File copied',
  FileMoved: 'File moved',
  FileDeleted: 'File deleted',
  'File Added': 'File added',
  'File Removed': 'File removed',
  Added: 'Added to library',
  Deleted: 'Deleted',
  LibraryDeleted: 'Deleted',
  ScanQueued: 'Scan queued',
  ScanCompleted: 'Scan finished',
  ScanFailed: 'Scan failed',
  QualitySkipped: 'Not an upgrade',
}

export function eventLabel(eventType: string): string {
  return (
    LABELS[eventType] ??
    eventType
      .replace(/([a-z])([A-Z])/g, '$1 $2')
      .toLowerCase()
      .replace(/^./, (first) => first.toUpperCase())
  )
}

export function isFailure(entry: HistoryEntry): boolean {
  return entry.outcome === 2 || entry.outcome === 'Failed'
}

/** Kind of event, for its colour: grabbed, imported, failed, deleted or other. */
export function eventKind(entry: HistoryEntry): string {
  if (isFailure(entry)) return 'failed'
  if (entry.eventType === 'Grabbed') return 'grabbed'
  if (IMPORTED.includes(entry.eventType)) return 'imported'
  if (DELETED.includes(entry.eventType)) return 'deleted'
  return 'other'
}

export function formatSize(bytes: number | undefined | null): string {
  if (!bytes || bytes <= 0) return ''
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1)
  const value = bytes / 1024 ** power
  return `${value >= 100 || power === 0 ? Math.round(value) : value.toFixed(1)} ${units[power]}`
}
