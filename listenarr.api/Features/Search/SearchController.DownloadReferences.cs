/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 */
using Microsoft.AspNetCore.Mvc;

namespace Listenarr.Api.Features.Search
{
    public partial class SearchController : ControllerBase
    {
        private void AttachDownloadReference(IndexerSearchResult result)
        {
            if (_downloadReferenceService == null)
            {
                return;
            }

            result.DownloadReference = _downloadReferenceService.Create(
                TrustedDownloadCandidateFactory.Create(SearchResultConverters.ToSearchResult(result)));
        }

        private void AttachDownloadReference(SearchResult result)
        {
            if (_downloadReferenceService == null)
            {
                return;
            }

            result.DownloadReference = _downloadReferenceService.Create(
                TrustedDownloadCandidateFactory.Create(result));
        }

        // Prowlarr and others give the download itself as the page of a release, with their key in it. Without it
        // the web page links to the release's id, which is its real page.
        private static string? KeepPage(string? page, params string?[] locators) =>
            page != null && page.Contains('?') && locators.Contains(page) ? null : page;

        private static IndexerResultDto ToDtoWithoutLocators(IndexerSearchResult result)
        {
            var dto = SearchResultConverters.ToIndexerResultDto(result);
            dto.DownloadUrl = null;
            dto.InfoUrl = KeepPage(dto.InfoUrl, result.TorrentUrl, result.NzbUrl);
            dto.Guid = KeepPage(dto.Guid, result.TorrentUrl, result.NzbUrl) ?? result.Id;
            return dto;
        }

        private static void ClearExecutableLocators(SearchResult result)
        {
            result.ResultUrl = KeepPage(result.ResultUrl, result.TorrentUrl, result.NzbUrl);
            result.SourceLink = KeepPage(result.SourceLink, result.TorrentUrl, result.NzbUrl);
            result.MagnetLink = string.Empty;
            result.TorrentUrl = string.Empty;
            result.NzbUrl = string.Empty;
        }

        private static void ClearExecutableLocators(IndexerSearchResult result)
        {
            result.ResultUrl = KeepPage(result.ResultUrl, result.TorrentUrl, result.NzbUrl);
            result.SourceLink = KeepPage(result.SourceLink, result.TorrentUrl, result.NzbUrl);
            result.MagnetLink = string.Empty;
            result.TorrentUrl = string.Empty;
            result.NzbUrl = string.Empty;
        }
    }
}
