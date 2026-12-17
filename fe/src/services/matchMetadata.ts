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
// A search result picked as a book's record, turned into what the library stores.
import { apiService } from '@/services/api'
import { isEmptyRecord, recordOfResponse } from '@/services/audiobookSearch'
import { regionLabel } from '@/utils/languageMapping'
import { buildSeriesFields, type SeriesEntry } from '@/utils/seriesUtils'
import type { AudibleBookMetadata, SearchResult } from '@/types'

// The Audible catalogue has no usable record for the match's ASIN in its region: the book must not
// be imported without it, the user picks the match (and its region) again
export class MatchRecordNotFoundError extends Error {}

export function normalizeGenres(genres: unknown): string[] | undefined {
  if (!Array.isArray(genres)) return genres as string[] | undefined
  return genres
    .map((g) => (typeof g === 'string' ? g : ((g as { name?: string })?.name ?? '')))
    .filter(Boolean)
}

export function matchToMetadata(result: SearchResult): AudibleBookMetadata {
  const authors: string[] =
    result.authors && result.authors.length > 0
      ? result.authors.map((a) => a.name ?? '').filter(Boolean)
      : []

  // series may come back as AudibleSeries[] from the search endpoint. A book can belong to
  // more than one series (Audnexus seriesPrimary/seriesSecondary), so every entry becomes a
  // membership; the scalar fields stay populated from the primary for older consumers.
  const seriesRaw = result.series as unknown
  const seriesEntries = Array.isArray(seriesRaw) ? (seriesRaw as SeriesEntry[]) : []
  const seriesFields = buildSeriesFields(seriesEntries)
  const series = seriesFields.series ?? (typeof seriesRaw === 'string' ? seriesRaw : undefined)
  const seriesNumber = seriesFields.seriesNumber ?? result.seriesNumber
  const seriesAsin = seriesFields.seriesAsin ?? result.seriesAsin

  return {
    title: result.title ?? '',
    asin: result.asin ?? '',
    authors,
    subtitle: result.subtitle,
    series,
    seriesNumber,
    seriesAsin,
    ...(seriesFields.seriesMemberships
      ? { seriesMemberships: seriesFields.seriesMemberships }
      : {}),
    description: result.description,
    publisher: result.publisher,
    language: result.language,
    runtime: result.runtime ?? result.lengthMinutes,
    imageUrl: result.imageUrl,
    // SearchResult.genres comes as objects {asin, name, type} from Audible;
    // AudibleBookMetadata.genres expects string[] (genre names only)
    genres: normalizeGenres(result.genres),
    narrators: result.narrators?.map((n) => n.name ?? '').filter(Boolean),
    publishYear: result.releaseDate?.substring(0, 4) ?? result.publishDate?.substring(0, 4),
    metadataSource: result.metadataSource,
    region: result.region,
  }
}

// Enrich metadata with full Audible data before adding to library.
// Search results often have authors: [{ asin, name: undefined }] — the full
// metadata fetch is the only way to get real author/narrator names.
export async function enrichMatch(
  match: SearchResult,
  fallbackRegion: string,
): Promise<AudibleBookMetadata> {
  // A match saved before regions were recorded has none: use (and keep) the fallback
  const region = match.region || fallbackRegion
  const base = { ...matchToMetadata(match), region }
  if (!match.asin) return base
  const notFound = new MatchRecordNotFoundError(
    `Audible ${regionLabel(region)} has no record for ${match.asin}. ` +
      'Use "Search for a match" to pick the book again, in the right region.',
  )
  type AudiblePayload = {
    asin?: string
    title?: string
    description?: string
    authors?: { name?: string }[]
    narrators?: { name?: string }[]
    series?: SeriesEntry[]
  }
  let resp: { source?: string; metadata?: AudiblePayload } | AudiblePayload
  try {
    resp = await apiService.getAudibleMetadata<
      { source?: string; metadata?: AudiblePayload } | AudiblePayload
    >(match.asin, region)
  } catch (e: unknown) {
    if ((e as { status?: number })?.status === 404) throw notFound
    throw new Error(`Audible metadata lookup failed: ${(e as Error)?.message ?? 'unknown error'}`)
  }
  const raw = recordOfResponse<AudiblePayload>(resp)
  if (isEmptyRecord(raw)) throw notFound
  const enrichedAuthors = (raw.authors ?? []).map((a) => a?.name ?? '').filter(Boolean)
  const enrichedNarrators = (raw.narrators ?? []).map((n) => n?.name ?? '').filter(Boolean)
  // The product record is the better source of series data than the search match, and
  // its memberships and legacy scalars have to move together.
  const enrichedSeries = buildSeriesFields(raw.series)
  return {
    ...base,
    description: base.description || raw.description,
    ...(enrichedAuthors.length > 0 ? { authors: enrichedAuthors } : {}),
    ...(enrichedNarrators.length > 0 ? { narrators: enrichedNarrators } : {}),
    ...(enrichedSeries.seriesMemberships ? enrichedSeries : {}),
  }
}
