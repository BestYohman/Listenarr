CREATE TABLE "__EFMigrationsLock" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK___EFMigrationsLock" PRIMARY KEY,
    "Timestamp" TEXT NOT NULL
);
CREATE TABLE "__EFMigrationsHistory" (
    "MigrationId" TEXT NOT NULL CONSTRAINT "PK___EFMigrationsHistory" PRIMARY KEY,
    "ProductVersion" TEXT NOT NULL
);
CREATE TABLE "ApiConfigurations" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_ApiConfigurations" PRIMARY KEY,
    "Name" TEXT NOT NULL,
    "BaseUrl" TEXT NOT NULL,
    "ApiKey" TEXT NOT NULL,
    "Type" TEXT NOT NULL,
    "IsEnabled" INTEGER NOT NULL,
    "Priority" INTEGER NOT NULL,
    "HeadersJson" TEXT NOT NULL,
    "ParametersJson" TEXT NOT NULL,
    "RateLimitPerMinute" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "LastUsed" TEXT NULL
);
CREATE TABLE "DownloadClientConfigurations" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_DownloadClientConfigurations" PRIMARY KEY,
    "Name" TEXT NOT NULL,
    "Type" TEXT NOT NULL,
    "Host" TEXT NOT NULL,
    "Port" INTEGER NOT NULL,
    "Username" TEXT NOT NULL,
    "Password" TEXT NOT NULL,
    "DownloadPath" TEXT NOT NULL,
    "UseSSL" INTEGER NOT NULL,
    "IsEnabled" INTEGER NOT NULL,
    "SettingsJson" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL
, "RemoveCompletedDownloads" TEXT NOT NULL DEFAULT '');
CREATE TABLE "Downloads" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_Downloads" PRIMARY KEY,
    "AudiobookId" INTEGER NULL,
    "Title" TEXT NOT NULL,
    "Artist" TEXT NOT NULL,
    "Album" TEXT NOT NULL,
    "OriginalUrl" TEXT NOT NULL,
    "Status" INTEGER NOT NULL,
    "Progress" TEXT NOT NULL,
    "TotalSize" INTEGER NOT NULL,
    "DownloadedSize" INTEGER NOT NULL,
    "DownloadPath" TEXT NOT NULL,
    "FinalPath" TEXT NOT NULL,
    "StartedAt" TEXT NOT NULL,
    "CompletedAt" TEXT NULL,
    "ErrorMessage" TEXT NULL,
    "DownloadClientId" TEXT NOT NULL
, "Metadata" TEXT NOT NULL DEFAULT '', "Asin" TEXT NULL, "ExpectedFileSize" INTEGER NULL, "Isbn" TEXT NULL, "Language" TEXT NULL, "Publisher" TEXT NULL, "Runtime" INTEGER NULL, "Series" TEXT NULL, "SeriesNumber" TEXT NULL, "HistoryId" INTEGER NULL, "ImportAttempts" INTEGER NOT NULL DEFAULT 0, "ImportBlockMessages" TEXT NULL, "ImportBlockReason" TEXT NULL, "LastImportedAt" TEXT NULL, "ActiveAudiobookDeduplicationKey" INTEGER NULL);
CREATE TABLE "History" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_History" PRIMARY KEY AUTOINCREMENT,
    "AudiobookId" INTEGER NULL,
    "AudiobookTitle" TEXT NULL,
    "EventType" TEXT NOT NULL,
    "Message" TEXT NULL,
    "Source" TEXT NULL,
    "Timestamp" TEXT NOT NULL,
    "Data" TEXT NULL
, "NotificationSent" INTEGER NOT NULL DEFAULT 0, "CorrelationId" TEXT NOT NULL DEFAULT '', "DownloadClientId" TEXT NULL, "DownloadId" TEXT NULL, "Error" TEXT NULL, "Outcome" INTEGER NOT NULL DEFAULT 0, "ParentEventId" INTEGER NULL, "SourceTitle" TEXT NULL, "AudiobookExternalId" TEXT NULL, "IdempotencyKey" TEXT NULL);
CREATE TABLE "Indexers" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_Indexers" PRIMARY KEY AUTOINCREMENT,
    "Name" TEXT NOT NULL,
    "Type" TEXT NOT NULL,
    "Implementation" TEXT NOT NULL,
    "Url" TEXT NOT NULL,
    "ApiKey" TEXT NULL,
    "Categories" TEXT NULL,
    "AnimeCategories" TEXT NULL,
    "Tags" TEXT NULL,
    "EnableRss" INTEGER NOT NULL,
    "EnableAutomaticSearch" INTEGER NOT NULL,
    "EnableInteractiveSearch" INTEGER NOT NULL,
    "EnableAnimeStandardSearch" INTEGER NOT NULL,
    "IsEnabled" INTEGER NOT NULL,
    "Priority" INTEGER NOT NULL,
    "MinimumAge" INTEGER NOT NULL,
    "Retention" INTEGER NOT NULL,
    "MaximumSize" INTEGER NOT NULL,
    "AdditionalSettings" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    "LastTestedAt" TEXT NULL,
    "LastTestSuccessful" INTEGER NULL,
    "LastTestError" TEXT NULL
);
CREATE TABLE "QualityProfiles" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_QualityProfiles" PRIMARY KEY AUTOINCREMENT,
    "Name" TEXT NOT NULL,
    "Description" TEXT NULL,
    "CutoffQuality" TEXT NULL,
    "MinimumSize" INTEGER NOT NULL,
    "MaximumSize" INTEGER NOT NULL,
    "MinimumSeeders" INTEGER NOT NULL,
    "IsDefault" INTEGER NOT NULL,
    "PreferNewerReleases" INTEGER NOT NULL,
    "MaximumAge" INTEGER NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
, "Qualities" TEXT NULL, "PreferredFormats" TEXT NULL, "PreferredWords" TEXT NULL, "MustNotContain" TEXT NULL, "MustContain" TEXT NULL, "PreferredLanguages" TEXT NULL, "MinimumScore" INTEGER NOT NULL DEFAULT 0, "CustomGroupNames" TEXT NULL, "UpgradeAllowed" INTEGER NOT NULL DEFAULT 1);
CREATE TABLE "RemotePathMappings" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_RemotePathMappings" PRIMARY KEY AUTOINCREMENT,
    "DownloadClientId" TEXT NOT NULL,
    "Name" TEXT NULL,
    "RemotePath" TEXT NOT NULL,
    "LocalPath" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
);
CREATE TABLE "Users" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_Users" PRIMARY KEY AUTOINCREMENT,
    "Username" TEXT NOT NULL,
    "PasswordHash" TEXT NOT NULL,
    "Email" TEXT NULL,
    "IsAdmin" INTEGER NOT NULL,
    "CreatedAt" TEXT NOT NULL
);
CREATE TABLE "Audiobooks" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_Audiobooks" PRIMARY KEY AUTOINCREMENT,
    "Title" TEXT NULL,
    "Subtitle" TEXT NULL,
    "ImageUrl" TEXT NULL,
    "PublishYear" TEXT NULL,
    "Series" TEXT NULL,
    "SeriesNumber" TEXT NULL,
    "Description" TEXT NULL,
    "Isbn" TEXT NULL,
    "Asin" TEXT NULL,
    "Publisher" TEXT NULL,
    "Language" TEXT NULL,
    "Runtime" INTEGER NULL,
    "Version" TEXT NULL,
    "Explicit" INTEGER NOT NULL,
    "Abridged" INTEGER NOT NULL,
    "Monitored" INTEGER NOT NULL,
    "FilePath" TEXT NULL,
    "FileSize" INTEGER NULL,
    "Quality" TEXT NULL,
    "QualityProfileId" INTEGER NULL,
    "LastSearchTime" TEXT NULL, "BasePath" TEXT NULL, "OpenLibraryId" TEXT NULL, "Authors" TEXT NULL, "Genres" TEXT NULL, "Tags" TEXT NULL, "Narrators" TEXT NULL, "AuthorAsins" TEXT NULL, "PublishedDate" TEXT NULL, "Edition" TEXT NULL, "Added" TEXT NULL,
    CONSTRAINT "FK_Audiobooks_QualityProfiles_QualityProfileId" FOREIGN KEY ("QualityProfileId") REFERENCES "QualityProfiles" ("Id")
);
CREATE TABLE "AudiobookFiles" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_AudiobookFiles" PRIMARY KEY AUTOINCREMENT,
    "AudiobookId" INTEGER NOT NULL,
    "Path" TEXT NULL,
    "Size" INTEGER NULL,
    "DurationSeconds" REAL NULL,
    "Format" TEXT NULL,
    "Container" TEXT NULL,
    "Codec" TEXT NULL,
    "Bitrate" INTEGER NULL,
    "SampleRate" INTEGER NULL,
    "Channels" INTEGER NULL,
    "CreatedAt" TEXT NOT NULL,
    "Source" TEXT NULL, "CanonicalPath" TEXT NULL, "PathCaseSensitivity" TEXT NOT NULL DEFAULT 'Unknown', "PathCaseSensitivityMode" TEXT NOT NULL DEFAULT 'Auto', "PathIdentityBoundary" TEXT NULL, "PathIdentityLookupKey" TEXT NULL, "PathIdentityReason" TEXT NULL, "PathIdentityState" TEXT NOT NULL DEFAULT 'Unavailable', "PathIdentityVersion" INTEGER NOT NULL DEFAULT 1, "PathOwnershipKey" TEXT NULL, "PathSyntax" TEXT NULL, "PhysicalIdentityObservedAtUtc" TEXT NULL, "PhysicalIdentityVersion" INTEGER NOT NULL DEFAULT 1, "PhysicalObjectIdentity" TEXT NULL,
    CONSTRAINT "FK_AudiobookFiles_Audiobooks_AudiobookId" FOREIGN KEY ("AudiobookId") REFERENCES "Audiobooks" ("Id") ON DELETE CASCADE
);
CREATE TABLE "DownloadProcessingJobs" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_DownloadProcessingJobs" PRIMARY KEY,
    "DownloadId" TEXT NOT NULL,
    "JobType" INTEGER NOT NULL,
    "Status" INTEGER NOT NULL,
    "Priority" INTEGER NOT NULL,
    "SourcePath" TEXT NULL,
    "DestinationPath" TEXT NULL,
    "DownloadClientId" TEXT NULL,
    "RetryCount" INTEGER NOT NULL,
    "MaxRetries" INTEGER NOT NULL,
    "ErrorMessage" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "StartedAt" TEXT NULL,
    "CompletedAt" TEXT NULL,
    "NextRetryAt" TEXT NULL,
    "JobData" TEXT NOT NULL,
    "ProcessingLog" TEXT NOT NULL
, "ActiveDeduplicationKey" TEXT NULL);
CREATE TABLE "RootFolders" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_RootFolders" PRIMARY KEY AUTOINCREMENT,
    "Name" TEXT NOT NULL,
    "Path" TEXT NOT NULL,
    "IsDefault" INTEGER NOT NULL DEFAULT 0,
    "CreatedAt" TEXT NOT NULL DEFAULT (CURRENT_TIMESTAMP),
    "UpdatedAt" TEXT NULL
, "CaseSensitivityMode" TEXT NOT NULL DEFAULT 'Auto', "DirectoryObjectIdentity" TEXT NULL, "DirectoryObjectIdentityUnavailableReason" TEXT NULL, "DirectoryObjectIdentityVersion" INTEGER NULL, "PathIdentityKey" TEXT NULL, "PathIdentityState" TEXT NOT NULL DEFAULT 'Unavailable', "ResolvedCaseSensitivity" TEXT NOT NULL DEFAULT 'Unknown', "StorageContractRevision" INTEGER NOT NULL DEFAULT 0, "WeakStoragePolicyRevision" INTEGER NOT NULL DEFAULT 0, "WeakStorageSourceCleanupPolicy" TEXT NOT NULL DEFAULT 'RetainSource');
CREATE TABLE "DownloadHistories" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_DownloadHistories" PRIMARY KEY AUTOINCREMENT,
    "DownloadId" TEXT NOT NULL,
    "EventType" INTEGER NOT NULL,
    "Status" INTEGER NOT NULL,
    "EventDate" TEXT NOT NULL,
    "AudiobookId" TEXT NULL,
    "DownloadClient" TEXT NOT NULL,
    "DownloadClientId" TEXT NOT NULL,
    "Protocol" INTEGER NOT NULL,
    "Title" TEXT NOT NULL,
    "OutputPath" TEXT NULL,
    "Data" TEXT NULL,
    "ErrorMessage" TEXT NULL,
    "WasImported" INTEGER NOT NULL DEFAULT 0,
    "ImportedAt" TEXT NULL
);
CREATE TABLE "AudiobookExternalIdentifiers" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_AudiobookExternalIdentifiers" PRIMARY KEY AUTOINCREMENT,
    "AudiobookId" INTEGER NOT NULL,
    "Type" TEXT NOT NULL,
    "ValueRaw" TEXT NOT NULL,
    "ValueNormalized" TEXT NOT NULL,
    "Region" TEXT NULL,
    "IsPrimary" INTEGER NOT NULL,
    "Source" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_AudiobookExternalIdentifiers_Audiobooks_AudiobookId" FOREIGN KEY ("AudiobookId") REFERENCES "Audiobooks" ("Id") ON DELETE CASCADE
);
CREATE TABLE "UserSessions" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_UserSessions" PRIMARY KEY AUTOINCREMENT,
    "Username" TEXT NOT NULL,
    "TokenHash" TEXT NOT NULL,
    "IsAdmin" INTEGER NOT NULL,
    "RememberMe" INTEGER NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "ExpiresAt" TEXT NOT NULL,
    "LastAccessed" TEXT NOT NULL
);
CREATE TABLE "MonitoredAuthors" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_MonitoredAuthors" PRIMARY KEY AUTOINCREMENT,
    "AuthorName" TEXT NOT NULL,
    "AuthorNameNormalized" TEXT NOT NULL,
    "AuthorAsin" TEXT NULL,
    "Region" TEXT NOT NULL,
    "Language" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    "LastCheckedAt" TEXT NULL,
    "LastSuccessfulSyncAt" TEXT NULL,
    "LastError" TEXT NULL
, "QualityProfileId" INTEGER NULL);
CREATE TABLE "AuthorCacheEntries" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_AuthorCacheEntries" PRIMARY KEY AUTOINCREMENT,
    "AuthorName" TEXT NOT NULL,
    "AuthorNameNormalized" TEXT NOT NULL,
    "AuthorAsin" TEXT NULL,
    "Region" TEXT NOT NULL,
    "ImageUrl" TEXT NULL,
    "Description" TEXT NULL,
    "SimilarAuthors" TEXT NULL,
    "CatalogBooks" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    "LastFetchedAt" TEXT NULL
);
CREATE TABLE "SeriesCacheEntries" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_SeriesCacheEntries" PRIMARY KEY AUTOINCREMENT,
    "SeriesName" TEXT NOT NULL,
    "SeriesNameNormalized" TEXT NOT NULL,
    "SeriesAsin" TEXT NULL,
    "Region" TEXT NOT NULL,
    "ImageUrl" TEXT NULL,
    "Description" TEXT NULL,
    "CatalogBooks" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    "LastFetchedAt" TEXT NULL
);
CREATE TABLE "MonitoredSeries" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_MonitoredSeries" PRIMARY KEY AUTOINCREMENT,
    "SeriesName" TEXT NOT NULL,
    "SeriesNameNormalized" TEXT NOT NULL,
    "SeriesAsin" TEXT NULL,
    "Region" TEXT NOT NULL,
    "Language" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    "LastCheckedAt" TEXT NULL,
    "LastSuccessfulSyncAt" TEXT NULL,
    "LastError" TEXT NULL
, "QualityProfileId" INTEGER NULL);
CREATE TABLE "AudiobookSeriesMemberships" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_AudiobookSeriesMemberships" PRIMARY KEY AUTOINCREMENT,
    "AudiobookId" INTEGER NOT NULL,
    "SeriesName" TEXT NULL,
    "SeriesNumber" TEXT NULL,
    "SeriesAsin" TEXT NULL,
    "IsPrimary" INTEGER NOT NULL,
    "SortOrder" INTEGER NOT NULL,
    CONSTRAINT "FK_AudiobookSeriesMemberships_Audiobooks_AudiobookId" FOREIGN KEY ("AudiobookId") REFERENCES "Audiobooks" ("Id") ON DELETE CASCADE
);
CREATE TABLE "ApplicationSettings" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_ApplicationSettings" PRIMARY KEY AUTOINCREMENT,
    "AllowedFileExtensions" TEXT NOT NULL,
    "AudnexusApiUrl" TEXT NOT NULL,
    "CompletedFileAction" INTEGER NOT NULL,
    "DefaultSearchLanguage" TEXT NOT NULL,
    "DefaultSearchRegion" TEXT NOT NULL,
    "DiscordApplicationId" TEXT NULL,
    "DiscordBotAvatar" TEXT NULL,
    "DiscordBotEnabled" INTEGER NOT NULL,
    "DiscordBotToken" TEXT NULL,
    "DiscordBotUsername" TEXT NULL,
    "DiscordChannelId" TEXT NULL,
    "DiscordCommandGroupName" TEXT NULL,
    "DiscordCommandSubcommandName" TEXT NULL,
    "DiscordGuildId" TEXT NULL,
    "DownloadCompletionStabilitySeconds" INTEGER NOT NULL,
    "EnableAmazonSearch" INTEGER NOT NULL,
    "EnableAudibleSearch" INTEGER NOT NULL,
    "EnableCoverArtDownload" INTEGER NOT NULL,
    "EnableMetadataProcessing" INTEGER NOT NULL,
    "EnableNotifications" INTEGER NOT NULL,
    "EnableOpenLibrarySearch" INTEGER NOT NULL,
    "EnabledNotificationTriggers" TEXT NOT NULL,
    "ExtractArchives" INTEGER NOT NULL,
    "FailedDownloadAutoSearch" INTEGER NOT NULL,
    "FailedDownloadHandlingEnabled" INTEGER NOT NULL,
    "FileNamingPattern" TEXT NOT NULL,
    "FolderNamingPattern" TEXT NOT NULL,
    "ImportBlacklistExtensions" TEXT NOT NULL,
    "MaxConcurrentDownloads" INTEGER NOT NULL,
    "MissingSourceMaxRetries" INTEGER NOT NULL,
    "MissingSourceRetryInitialDelaySeconds" INTEGER NOT NULL,
    "MultiFileNamingPattern" TEXT NOT NULL,
    "OutputPath" TEXT NOT NULL,
    "PollingIntervalSeconds" INTEGER NOT NULL,
    "ProwlarrApiKeyEncrypted" TEXT NULL,
    "ProwlarrPort" INTEGER NULL,
    "ProwlarrTagFilter" TEXT NULL,
    "ProwlarrUrl" TEXT NULL,
    "ShowCompletedExternalDownloads" INTEGER NOT NULL,
    "UnmatchedScanConcurrency" INTEGER NOT NULL,
    "WebhookUrl" TEXT NOT NULL,
    "Webhooks" TEXT NULL
, "HistoryRetentionDays" INTEGER NOT NULL DEFAULT 0, "Version" INTEGER NOT NULL DEFAULT 1, "AutomaticSearchBookDelaySeconds" INTEGER NOT NULL DEFAULT 5, "AutomaticSearchCooldownHours" INTEGER NOT NULL DEFAULT 24, "AutomaticSearchIntervalHours" INTEGER NOT NULL DEFAULT 1);
CREATE TABLE "ProcessExecutionLogs" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_ProcessExecutionLogs" PRIMARY KEY AUTOINCREMENT,
    "Timestamp" TEXT NOT NULL,
    "Source" TEXT NULL,
    "FileName" TEXT NULL,
    "Arguments" TEXT NULL,
    "ExitCode" INTEGER NULL,
    "TimedOut" INTEGER NOT NULL,
    "Stdout" TEXT NULL,
    "Stderr" TEXT NULL,
    "DurationMs" INTEGER NULL
);
CREATE TABLE "AudiobookDeletionIntents" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_AudiobookDeletionIntents" PRIMARY KEY,
    "AudiobookId" INTEGER NOT NULL,
    "DeleteFolder" INTEGER NOT NULL,
    "State" TEXT NOT NULL,
    "Error" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
);
CREATE TABLE "FileMutationJournals" (
    "OperationId" TEXT NOT NULL CONSTRAINT "PK_FileMutationJournals" PRIMARY KEY,
    "ProtocolVersion" INTEGER NOT NULL DEFAULT 1,
    "Action" TEXT NOT NULL,
    "SourcePath" TEXT NOT NULL,
    "DestinationPath" TEXT NOT NULL,
    "SourcePhysicalObjectIdentity" TEXT NOT NULL,
    "TargetPhysicalObjectIdentity" TEXT NULL,
    "SourceLength" INTEGER NOT NULL,
    "SourceSha256" TEXT NULL,
    "State" TEXT NOT NULL,
    "AudiobookId" INTEGER NULL,
    "AudiobookFileId" INTEGER NULL,
    "Error" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
, "DestinationParentDirectoryObjectIdentity" TEXT NOT NULL DEFAULT '', "SourceParentDirectoryObjectIdentity" TEXT NOT NULL DEFAULT '');
CREATE TABLE "LibraryDirectoryOwnerships" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_LibraryDirectoryOwnerships" PRIMARY KEY AUTOINCREMENT,
    "Path" TEXT NOT NULL,
    "CanonicalPath" TEXT NOT NULL,
    "PathSyntax" TEXT NOT NULL,
    "PathCaseSensitivity" TEXT NOT NULL,
    "PathCaseSensitivityMode" TEXT NOT NULL,
    "PathIdentityBoundary" TEXT NOT NULL,
    "PathIdentityLookupKey" TEXT NOT NULL,
    "PathOwnershipKey" TEXT NULL,
    "OwnershipToken" TEXT NOT NULL,
    "State" TEXT NOT NULL,
    "CreationWorkflow" TEXT NOT NULL,
    "CreationOperationId" TEXT NULL,
    "AudiobookId" INTEGER NULL,
    "ManagedRootFolderId" INTEGER NULL,
    "DirectoryObjectIdentityVersion" INTEGER NULL,
    "DirectoryObjectIdentity" TEXT NULL,
    "DirectoryObjectIdentityUnavailableReason" TEXT NULL,
    "StateReason" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_LibraryDirectoryOwnerships_RootFolders_ManagedRootFolderId" FOREIGN KEY ("ManagedRootFolderId") REFERENCES "RootFolders" ("Id") ON DELETE SET NULL
);
CREATE TABLE "MoveJobCreatedDirectories" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_MoveJobCreatedDirectories" PRIMARY KEY AUTOINCREMENT,
    "MoveJobId" TEXT NOT NULL,
    "Path" TEXT NOT NULL,
    "State" TEXT NOT NULL,
    "DirectoryObjectIdentity" TEXT NULL,
    CONSTRAINT "FK_MoveJobCreatedDirectories_MoveJobs_MoveJobId" FOREIGN KEY ("MoveJobId") REFERENCES "MoveJobs" ("Id") ON DELETE CASCADE
);
CREATE TABLE "MoveJobEntries" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_MoveJobEntries" PRIMARY KEY AUTOINCREMENT,
    "MoveJobId" TEXT NOT NULL,
    "RelativePath" TEXT NOT NULL,
    "EntryType" TEXT NOT NULL,
    "Length" INTEGER NOT NULL,
    "LastWriteTimeUtc" TEXT NOT NULL,
    "Sha256" TEXT NULL,
    "CopyState" TEXT NOT NULL,
    "CleanupState" TEXT NOT NULL,
    "CleanupProtectionVersion" INTEGER NOT NULL DEFAULT 0,
    "SourcePhysicalObjectIdentity" TEXT NULL,
    "TargetPhysicalObjectIdentity" TEXT NULL,
    CONSTRAINT "FK_MoveJobEntries_MoveJobs_MoveJobId" FOREIGN KEY ("MoveJobId") REFERENCES "MoveJobs" ("Id") ON DELETE CASCADE
);
CREATE TABLE "MoveScanHandoffs" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_MoveScanHandoffs" PRIMARY KEY,
    "MoveJobId" TEXT NOT NULL,
    "AudiobookId" INTEGER NOT NULL,
    "TargetPath" TEXT NOT NULL,
    "Status" TEXT NOT NULL,
    "AttemptGeneration" INTEGER NOT NULL,
    "LeaseOwner" TEXT NULL,
    "LeaseGeneration" INTEGER NOT NULL,
    "LeaseExpiresAt" TEXT NULL,
    "NextAttemptAt" TEXT NULL,
    "ActiveScanJobId" TEXT NULL,
    "LastError" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_MoveScanHandoffs_MoveJobs_MoveJobId" FOREIGN KEY ("MoveJobId") REFERENCES "MoveJobs" ("Id") ON DELETE CASCADE
);
CREATE TABLE "RootFolderRelocations" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_RootFolderRelocations" PRIMARY KEY,
    "RootFolderId" INTEGER NULL,
    "ActiveRootFolderId" INTEGER NULL,
    "SourcePath" TEXT NOT NULL,
    "SourceCaseSensitivityMode" TEXT NOT NULL DEFAULT 'Auto',
    "TargetPath" TEXT NOT NULL,
    "Mode" TEXT NOT NULL,
    "Status" TEXT NOT NULL,
    "DeleteEmptySource" INTEGER NOT NULL,
    "DesiredName" TEXT NOT NULL,
    "DesiredIsDefault" INTEGER NOT NULL,
    "TargetCaseSensitivityMode" TEXT NOT NULL,
    "TargetIdentityEnrollmentState" TEXT NOT NULL DEFAULT 'Authorized',
    "TargetDirectoryObjectIdentityVersion" INTEGER NULL,
    "TargetDirectoryObjectIdentity" TEXT NULL,
    "TargetDirectoryObjectIdentityUnavailableReason" TEXT NULL,
    "TotalJobs" INTEGER NOT NULL,
    "CompletedJobs" INTEGER NOT NULL,
    "Error" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NULL,
    "CompletedAt" TEXT NULL,
    CONSTRAINT "FK_RootFolderRelocations_RootFolders_RootFolderId" FOREIGN KEY ("RootFolderId") REFERENCES "RootFolders" ("Id") ON DELETE SET NULL
);
CREATE TABLE "LibraryDirectoryOwnershipPathMigrations" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_LibraryDirectoryOwnershipPathMigrations" PRIMARY KEY AUTOINCREMENT,
    "OwnershipId" INTEGER NOT NULL,
    "RelocationId" TEXT NOT NULL,
    "SourceCanonicalPath" TEXT NOT NULL,
    "SourcePathSyntax" TEXT NOT NULL,
    "SourceCaseSensitivity" TEXT NOT NULL,
    "SourceCaseSensitivityMode" TEXT NOT NULL,
    "SourceIdentityBoundary" TEXT NOT NULL,
    "SourceIdentityLookupKey" TEXT NOT NULL,
    "SourceOwnershipKey" TEXT NOT NULL,
    "TargetCanonicalPath" TEXT NOT NULL,
    "TargetPathSyntax" TEXT NOT NULL,
    "TargetCaseSensitivity" TEXT NOT NULL,
    "TargetCaseSensitivityMode" TEXT NOT NULL,
    "TargetIdentityBoundary" TEXT NOT NULL,
    "TargetIdentityLookupKey" TEXT NOT NULL,
    "TargetOwnershipKey" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_LibraryDirectoryOwnershipPathMigrations_LibraryDirectoryOwnerships_OwnershipId" FOREIGN KEY ("OwnershipId") REFERENCES "LibraryDirectoryOwnerships" ("Id") ON DELETE RESTRICT,
    CONSTRAINT "FK_LibraryDirectoryOwnershipPathMigrations_RootFolderRelocations_RelocationId" FOREIGN KEY ("RelocationId") REFERENCES "RootFolderRelocations" ("Id") ON DELETE RESTRICT
);
CREATE TABLE "RootFolderRelocationCreatedDirectories" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_RootFolderRelocationCreatedDirectories" PRIMARY KEY AUTOINCREMENT,
    "RelocationId" TEXT NOT NULL,
    "CanonicalPath" TEXT NOT NULL,
    "OwnershipToken" TEXT NOT NULL,
    "State" TEXT NOT NULL,
    "DirectoryObjectIdentityVersion" INTEGER NULL,
    "DirectoryObjectIdentity" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_RootFolderRelocationCreatedDirectories_RootFolderRelocations_RelocationId" FOREIGN KEY ("RelocationId") REFERENCES "RootFolderRelocations" ("Id") ON DELETE RESTRICT
);
CREATE TABLE "RootFolderRelocationSkippedItems" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_RootFolderRelocationSkippedItems" PRIMARY KEY,
    "RelocationId" TEXT NOT NULL,
    "AudiobookId" INTEGER NOT NULL,
    "Reason" TEXT NOT NULL,
    "CreatedAt" TEXT NOT NULL,
    CONSTRAINT "FK_RootFolderRelocationSkippedItems_RootFolderRelocations_RelocationId" FOREIGN KEY ("RelocationId") REFERENCES "RootFolderRelocations" ("Id") ON DELETE CASCADE
);
CREATE TABLE "MoveJobs" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_MoveJobs" PRIMARY KEY,
    "ActiveDeduplicationKey" TEXT NULL,
    "AttemptCount" INTEGER NOT NULL,
    "AudiobookId" INTEGER NOT NULL,
    "DeleteEmptySource" INTEGER NOT NULL,
    "EnqueuedAt" TEXT NOT NULL,
    "Error" TEXT NULL,
    "ExecutionProtocolVersion" INTEGER NOT NULL DEFAULT 0,
    "FailureKind" TEXT NOT NULL DEFAULT 'None',
    "IdentityKeyVersion" INTEGER NOT NULL,
    "LeaseExpiresAt" TEXT NULL,
    "LeaseGeneration" INTEGER NOT NULL DEFAULT 0,
    "LeaseOwner" TEXT NULL,
    "NextAttemptAt" TEXT NULL,
    "Phase" TEXT NOT NULL DEFAULT 'None',
    "RelocationId" TEXT NULL,
    "RequestedPath" TEXT NULL,
    "SourceCaseSensitivity" TEXT NULL,
    "SourceCaseSensitivityMode" TEXT NULL,
    "SourceCleanupBoundary" TEXT NULL,
    "SourceDirectoryCleanupState" TEXT NOT NULL DEFAULT 'Pending',
    "SourceDirectoryObjectIdentity" TEXT NULL,
    "SourceIdentityBoundary" TEXT NULL,
    "SourcePath" TEXT NULL,
    "SourcePathSyntax" TEXT NULL,
    "Status" TEXT NOT NULL,
    "TargetCaseSensitivity" TEXT NULL,
    "TargetCaseSensitivityMode" TEXT NULL,
    "TargetDirectoryObjectIdentity" TEXT NULL,
    "TargetIdentityBoundary" TEXT NULL,
    "TargetPathSyntax" TEXT NULL,
    "UpdatedAt" TEXT NULL, "ForceCopyAndRetainSource" INTEGER NOT NULL DEFAULT 0, "SourceCleanupMode" TEXT NOT NULL DEFAULT 'RetainSource', "SourcePolicyRevision" INTEGER NULL, "SourceRootFolderId" INTEGER NULL, "SourceStorageContractRevision" INTEGER NULL, "TargetPolicyRevision" INTEGER NULL, "TargetRootFolderId" INTEGER NULL, "TargetStorageContractRevision" INTEGER NULL, "PlacementSourcePath" TEXT NULL, "PlacementTargetPath" TEXT NULL,
    CONSTRAINT "FK_MoveJobs_RootFolderRelocations_RelocationId" FOREIGN KEY ("RelocationId") REFERENCES "RootFolderRelocations" ("Id") ON DELETE RESTRICT
);
CREATE TABLE "CompatibilityFilePublicationJournals" (
    "OperationId" TEXT NOT NULL CONSTRAINT "PK_CompatibilityFilePublicationJournals" PRIMARY KEY,
    "ProtocolVersion" INTEGER NOT NULL,
    "RequestedAction" INTEGER NOT NULL,
    "EffectiveAction" INTEGER NOT NULL,
    "SourceDisposition" INTEGER NOT NULL,
    "SourcePath" TEXT NOT NULL,
    "DestinationPath" TEXT NOT NULL,
    "SourceLength" INTEGER NOT NULL,
    "SourceSha256" TEXT NOT NULL,
    "TargetLength" INTEGER NULL,
    "TargetSha256" TEXT NULL,
    "State" INTEGER NOT NULL,
    "AudiobookId" INTEGER NULL,
    "IsCompanionFile" INTEGER NOT NULL,
    "Error" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
, "BatchId" TEXT NULL, "CleanupOwner" INTEGER NOT NULL DEFAULT 0, "DestinationPolicyRevision" INTEGER NULL, "DestinationRootFolderId" INTEGER NULL, "DestinationStorageContractRevision" INTEGER NULL, "QuarantinePath" TEXT NULL, "SourcePolicyRevision" INTEGER NULL, "SourceRootFolderId" INTEGER NULL, "SourceStorageContractRevision" INTEGER NULL, "ExpectedBatchMemberCount" INTEGER NULL, "ExpectedBatchSourceManifestSha256" TEXT NULL);
CREATE TABLE "WeakStorageScanCandidates" (
    "Id" TEXT NOT NULL CONSTRAINT "PK_WeakStorageScanCandidates" PRIMARY KEY,
    "ScanToken" TEXT NOT NULL,
    "AudiobookId" INTEGER NOT NULL,
    "AudiobookFileId" INTEGER NOT NULL,
    "ExpectedStoredPath" TEXT NOT NULL,
    "ExpectedResolvedPath" TEXT NOT NULL,
    "ExpectedPhysicalObjectIdentity" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "ExpiresAt" TEXT NOT NULL,
    "ConfirmedAt" TEXT NULL
);
CREATE TABLE "VerifiedFileRenameJournals" (
    "OperationId" TEXT NOT NULL CONSTRAINT "PK_VerifiedFileRenameJournals" PRIMARY KEY,
    "BatchId" TEXT NOT NULL,
    "ProtocolVersion" INTEGER NOT NULL,
    "AudiobookId" INTEGER NOT NULL,
    "AudiobookFileId" INTEGER NOT NULL,
    "ExpectedBatchMemberCount" INTEGER NOT NULL,
    "ExpectedBatchManifestSha256" TEXT NOT NULL,
    "SourcePath" TEXT NOT NULL,
    "DestinationPath" TEXT NOT NULL,
    "StagingPath" TEXT NOT NULL,
    "RetirementPath" TEXT NOT NULL,
    "SourceLength" INTEGER NOT NULL,
    "SourceSha256" TEXT NOT NULL,
    "SourceRootFolderId" INTEGER NOT NULL,
    "SourceStorageContractRevision" INTEGER NOT NULL,
    "DestinationRootFolderId" INTEGER NOT NULL,
    "DestinationStorageContractRevision" INTEGER NOT NULL,
    "State" INTEGER NOT NULL,
    "Error" TEXT NULL,
    "CreatedAt" TEXT NOT NULL,
    "UpdatedAt" TEXT NOT NULL
);
CREATE TABLE "BlockedReleases" (
    "Id" INTEGER NOT NULL CONSTRAINT "PK_BlockedReleases" PRIMARY KEY AUTOINCREMENT,
    "AudiobookId" INTEGER NOT NULL,
    "ReleaseIdentifier" TEXT NOT NULL,
    "Title" TEXT NOT NULL,
    "Size" INTEGER NULL,
    "BlockedAt" TEXT NOT NULL,
    "Reason" TEXT NOT NULL
);
CREATE UNIQUE INDEX "IX_AudiobookFiles_AudiobookId_Path" ON "AudiobookFiles" ("AudiobookId", "Path");
CREATE INDEX "IX_Audiobooks_QualityProfileId" ON "Audiobooks" ("QualityProfileId");
CREATE INDEX "IX_History_Timestamp" ON "History" ("Timestamp");
CREATE INDEX "IX_Downloads_CompletedAt" ON "Downloads" ("CompletedAt");
CREATE INDEX "IX_Downloads_DownloadClientId" ON "Downloads" ("DownloadClientId");
CREATE INDEX "IX_Downloads_Status" ON "Downloads" ("Status");
CREATE INDEX "IX_DownloadProcessingJobs_DownloadId_Status" ON "DownloadProcessingJobs" ("DownloadId", "Status");
CREATE INDEX "IX_DownloadProcessingJobs_Status" ON "DownloadProcessingJobs" ("Status");
CREATE INDEX "IX_Audiobooks_LastSearchTime" ON "Audiobooks" ("LastSearchTime");
CREATE INDEX "IX_Audiobooks_Monitored" ON "Audiobooks" ("Monitored");
CREATE INDEX "IX_RootFolders_Name" ON "RootFolders" ("Name");
CREATE UNIQUE INDEX "IX_RootFolders_Path" ON "RootFolders" ("Path");
CREATE INDEX "IX_DownloadHistories_AudiobookId" ON "DownloadHistories" ("AudiobookId");
CREATE INDEX "IX_DownloadHistories_DownloadId" ON "DownloadHistories" ("DownloadId");
CREATE INDEX "IX_DownloadHistories_DownloadId_EventType" ON "DownloadHistories" ("DownloadId", "EventType");
CREATE INDEX "IX_DownloadHistories_EventDate" ON "DownloadHistories" ("EventDate");
CREATE INDEX "IX_AudiobookExternalIdentifiers_AudiobookId" ON "AudiobookExternalIdentifiers" ("AudiobookId");
CREATE INDEX "IX_AudiobookExternalIdentifiers_AudiobookId_Type_IsPrimary" ON "AudiobookExternalIdentifiers" ("AudiobookId", "Type", "IsPrimary");
CREATE INDEX "IX_AudiobookExternalIdentifiers_Type_ValueNormalized" ON "AudiobookExternalIdentifiers" ("Type", "ValueNormalized");
CREATE INDEX "IX_AudiobookExternalIdentifiers_Type_ValueNormalized_Region" ON "AudiobookExternalIdentifiers" ("Type", "ValueNormalized", "Region");
CREATE INDEX "IX_UserSessions_ExpiresAt" ON "UserSessions" ("ExpiresAt");
CREATE UNIQUE INDEX "IX_UserSessions_TokenHash" ON "UserSessions" ("TokenHash");
CREATE INDEX "IX_UserSessions_Username" ON "UserSessions" ("Username");
CREATE UNIQUE INDEX "IX_MonitoredAuthors_AuthorNameNormalized_Region_Language" ON "MonitoredAuthors" ("AuthorNameNormalized", "Region", "Language");
CREATE INDEX "IX_MonitoredAuthors_LastCheckedAt" ON "MonitoredAuthors" ("LastCheckedAt");
CREATE INDEX "IX_AuthorCacheEntries_AuthorAsin_Region" ON "AuthorCacheEntries" ("AuthorAsin", "Region");
CREATE UNIQUE INDEX "IX_AuthorCacheEntries_AuthorNameNormalized_Region" ON "AuthorCacheEntries" ("AuthorNameNormalized", "Region");
CREATE INDEX "IX_SeriesCacheEntries_SeriesAsin_Region" ON "SeriesCacheEntries" ("SeriesAsin", "Region");
CREATE UNIQUE INDEX "IX_SeriesCacheEntries_SeriesNameNormalized_Region" ON "SeriesCacheEntries" ("SeriesNameNormalized", "Region");
CREATE INDEX "IX_MonitoredSeries_LastCheckedAt" ON "MonitoredSeries" ("LastCheckedAt");
CREATE UNIQUE INDEX "IX_MonitoredSeries_SeriesNameNormalized_Region_Language" ON "MonitoredSeries" ("SeriesNameNormalized", "Region", "Language");
CREATE INDEX "IX_AudiobookSeriesMemberships_AudiobookId" ON "AudiobookSeriesMemberships" ("AudiobookId");
CREATE INDEX "IX_AudiobookSeriesMemberships_AudiobookId_IsPrimary" ON "AudiobookSeriesMemberships" ("AudiobookId", "IsPrimary");
CREATE INDEX "IX_AudiobookSeriesMemberships_AudiobookId_SortOrder" ON "AudiobookSeriesMemberships" ("AudiobookId", "SortOrder");
CREATE INDEX "IX_History_CorrelationId" ON "History" ("CorrelationId");
CREATE INDEX "IX_History_DownloadClientId" ON "History" ("DownloadClientId");
CREATE INDEX "IX_History_DownloadId" ON "History" ("DownloadId");
CREATE INDEX "IX_History_EventType" ON "History" ("EventType");
CREATE INDEX "IX_History_Outcome" ON "History" ("Outcome");
CREATE INDEX "IX_History_AudiobookExternalId" ON "History" ("AudiobookExternalId");
CREATE UNIQUE INDEX "IX_DownloadProcessingJobs_ActiveDeduplicationKey" ON "DownloadProcessingJobs" ("ActiveDeduplicationKey") WHERE "ActiveDeduplicationKey" IS NOT NULL;
CREATE UNIQUE INDEX "IX_Downloads_ActiveAudiobookDeduplicationKey" ON "Downloads" ("ActiveAudiobookDeduplicationKey") WHERE "ActiveAudiobookDeduplicationKey" IS NOT NULL;
CREATE UNIQUE INDEX "IX_RootFolders_PathIdentityKey" ON "RootFolders" ("PathIdentityKey") WHERE "PathIdentityKey" IS NOT NULL;
CREATE UNIQUE INDEX "IX_RootFolders_SingleDefault" ON "RootFolders" ("IsDefault") WHERE "IsDefault" = 1;
CREATE UNIQUE INDEX "IX_History_IdempotencyKey" ON "History" ("IdempotencyKey") WHERE "IdempotencyKey" IS NOT NULL;
CREATE INDEX "IX_AudiobookFiles_PathIdentityLookupKey" ON "AudiobookFiles" ("PathIdentityLookupKey");
CREATE UNIQUE INDEX "IX_AudiobookFiles_PathOwnershipKey" ON "AudiobookFiles" ("PathOwnershipKey") WHERE "PathOwnershipKey" IS NOT NULL;
CREATE UNIQUE INDEX "IX_AudiobookDeletionIntents_AudiobookId" ON "AudiobookDeletionIntents" ("AudiobookId") WHERE "State" <> 'Completed';
CREATE INDEX "IX_AudiobookDeletionIntents_AudiobookId_State" ON "AudiobookDeletionIntents" ("AudiobookId", "State");
CREATE INDEX "IX_AudiobookDeletionIntents_UpdatedAt" ON "AudiobookDeletionIntents" ("UpdatedAt");
CREATE INDEX "IX_FileMutationJournals_State" ON "FileMutationJournals" ("State");
CREATE INDEX "IX_FileMutationJournals_UpdatedAt" ON "FileMutationJournals" ("UpdatedAt");
CREATE UNIQUE INDEX "IX_LibraryDirectoryOwnershipPathMigrations_OwnershipId_RelocationId" ON "LibraryDirectoryOwnershipPathMigrations" ("OwnershipId", "RelocationId");
CREATE INDEX "IX_LibraryDirectoryOwnershipPathMigrations_RelocationId" ON "LibraryDirectoryOwnershipPathMigrations" ("RelocationId");
CREATE UNIQUE INDEX "IX_LibraryDirectoryOwnershipPathMigrations_TargetOwnershipKey" ON "LibraryDirectoryOwnershipPathMigrations" ("TargetOwnershipKey");
CREATE INDEX "IX_LibraryDirectoryOwnerships_CreationOperationId_State" ON "LibraryDirectoryOwnerships" ("CreationOperationId", "State");
CREATE INDEX "IX_LibraryDirectoryOwnerships_ManagedRootFolderId" ON "LibraryDirectoryOwnerships" ("ManagedRootFolderId");
CREATE UNIQUE INDEX "IX_LibraryDirectoryOwnerships_OwnershipToken" ON "LibraryDirectoryOwnerships" ("OwnershipToken");
CREATE INDEX "IX_LibraryDirectoryOwnerships_PathIdentityLookupKey" ON "LibraryDirectoryOwnerships" ("PathIdentityLookupKey");
CREATE UNIQUE INDEX "IX_LibraryDirectoryOwnerships_PathOwnershipKey" ON "LibraryDirectoryOwnerships" ("PathOwnershipKey") WHERE "PathOwnershipKey" IS NOT NULL;
CREATE UNIQUE INDEX "IX_MoveJobCreatedDirectories_MoveJobId_Path" ON "MoveJobCreatedDirectories" ("MoveJobId", "Path");
CREATE UNIQUE INDEX "IX_MoveJobEntries_MoveJobId_RelativePath" ON "MoveJobEntries" ("MoveJobId", "RelativePath");
CREATE UNIQUE INDEX "IX_MoveScanHandoffs_MoveJobId" ON "MoveScanHandoffs" ("MoveJobId");
CREATE INDEX "IX_MoveScanHandoffs_Status_NextAttemptAt_LeaseExpiresAt" ON "MoveScanHandoffs" ("Status", "NextAttemptAt", "LeaseExpiresAt");
CREATE UNIQUE INDEX "IX_RootFolderRelocationCreatedDirectories_OwnershipToken" ON "RootFolderRelocationCreatedDirectories" ("OwnershipToken");
CREATE UNIQUE INDEX "IX_RootFolderRelocationCreatedDirectories_RelocationId_CanonicalPath" ON "RootFolderRelocationCreatedDirectories" ("RelocationId", "CanonicalPath");
CREATE UNIQUE INDEX "IX_RootFolderRelocations_ActiveRootFolderId" ON "RootFolderRelocations" ("ActiveRootFolderId") WHERE "ActiveRootFolderId" IS NOT NULL;
CREATE INDEX "IX_RootFolderRelocations_RootFolderId" ON "RootFolderRelocations" ("RootFolderId");
CREATE UNIQUE INDEX "IX_RootFolderRelocationSkippedItems_RelocationId_AudiobookId" ON "RootFolderRelocationSkippedItems" ("RelocationId", "AudiobookId");
CREATE UNIQUE INDEX "IX_MoveJobs_ActiveDeduplicationKey" ON "MoveJobs" ("ActiveDeduplicationKey") WHERE "ActiveDeduplicationKey" IS NOT NULL;
CREATE INDEX "IX_MoveJobs_AudiobookId_Status" ON "MoveJobs" ("AudiobookId", "Status");
CREATE INDEX "IX_MoveJobs_RelocationId" ON "MoveJobs" ("RelocationId");
CREATE INDEX "IX_MoveJobs_Status_NextAttemptAt_LeaseExpiresAt" ON "MoveJobs" ("Status", "NextAttemptAt", "LeaseExpiresAt");
CREATE INDEX "IX_CompatibilityFilePublicationJournals_AudiobookId" ON "CompatibilityFilePublicationJournals" ("AudiobookId");
CREATE INDEX "IX_CompatibilityFilePublicationJournals_State" ON "CompatibilityFilePublicationJournals" ("State");
CREATE INDEX "IX_CompatibilityFilePublicationJournals_BatchId" ON "CompatibilityFilePublicationJournals" ("BatchId");
CREATE INDEX "IX_WeakStorageScanCandidates_AudiobookId_ConfirmedAt_ExpiresAt" ON "WeakStorageScanCandidates" ("AudiobookId", "ConfirmedAt", "ExpiresAt");
CREATE INDEX "IX_WeakStorageScanCandidates_ScanToken" ON "WeakStorageScanCandidates" ("ScanToken");
CREATE INDEX "IX_VerifiedFileRenameJournals_AudiobookId" ON "VerifiedFileRenameJournals" ("AudiobookId");
CREATE INDEX "IX_VerifiedFileRenameJournals_BatchId" ON "VerifiedFileRenameJournals" ("BatchId");
CREATE INDEX "IX_VerifiedFileRenameJournals_State" ON "VerifiedFileRenameJournals" ("State");
CREATE UNIQUE INDEX "IX_BlockedReleases_AudiobookId_ReleaseIdentifier" ON "BlockedReleases" ("AudiobookId", "ReleaseIdentifier");
CREATE INDEX "IX_MonitoredSeries_QualityProfileId" ON "MonitoredSeries" ("QualityProfileId");
CREATE INDEX "IX_MonitoredAuthors_QualityProfileId" ON "MonitoredAuthors" ("QualityProfileId");
INSERT INTO __EFMigrationsHistory VALUES ('20251012170343_InitialCreate', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251015000542_AddCompletedFileActionToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251015125618_AddMetadataToDownloads', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251015144749_AddEnhancedDownloadMetadata', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251015151349_AddDownloadProcessingQueue', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251018034852_AddBasePathToAudiobook', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251026005556_AddShowCompletedExternalDownloadsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251102130544_AddNotificationSentToHistory', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251103142146_AddDefaultMetadataSources', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251105130425_AddPerformanceIndexes', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251105221549_AddWebhooksToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251109043000_AddDiscordSettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251116194359_AddMissingApplicationSettingsColumns', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251116200434_AddMissingApplicationSettingsColumnsClean', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251116202412_AddMissingApplicationSettingsColumns_Authoritative', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251116205536_AddMissingApplicationSettingsColumns_Final', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251119163508_AddOpenLibraryId', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251119231458_AddSearchSettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251119232018_AddOpenLibrarySettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251119234006_AddDefaultSearchSettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251123214747_AddMoveJobs', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251124102000_AddMoveJobSourcePath', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251125103000_AddDownloadFinalizationSettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251208001000_ConvertLegacyDelimitedToJsonArraysMigrationColumns', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251225220155_AddAuthorAsins', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20251231003000_AddExtractArchivesToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260101172733_AddRootFolders', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260103175654_AddRemoveCompletedDownloadsToClients', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260103235802_AddMinimumScoreToQualityProfile', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260202165205_AddCustomGroupNamesToQualityProfile', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260202200922_RemovePreferUsDomainFromApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260203144132_AddPublishedDateToAudiobook', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260204000000_AddFolderNamingPatternToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260206000000_AddMultiFileNamingPatternToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260211185425_AddDownloadHistory', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260211185500_AddDownloadErrorTrackingFields', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260213000000_AddFailedDownloadHandlingToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260222154541_SyncModelToCurrent', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260226003409_AddAudiobookExternalIdentifiers', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260301033814_AddPersistentUserSessions', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260305122006_AddUnmatchedScanConcurrency', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260317123000_AddImportBlacklistExtensionsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260318084500_AddDefaultSearchRegionAndLanguageToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260318113000_AddMonitoredAuthors', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260318173000_AddAuthorCacheEntries', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260319030715_AddSeriesCacheEntries', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260319034441_AddMonitoredSeries', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260319101500_RenameAudimetaMetadataSourceToAudible', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260321023426_AddProwlarrImportSettingsToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260321025509_AddProwlarrTagFilterToApplicationSettings', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260329191552_AddAudiobookEdition', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260330002447_AddAudiobookSeriesMemberships', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260503104240_UpdateFileAction', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260619191711_AddUnifiedActionHistory', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260619192820_AddHistoryExternalAudiobookId', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260620181440_AddActiveMoveJobDeduplication', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260620212842_AddActiveImportJobDeduplication', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260620213317_AddActiveDownloadDeduplication', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260621002226_AddApplicationSettingsConcurrency', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260809121006_AddProcessExecutionLogs', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260810160602_AddDurableFilesystemRecovery', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260810160640_AddMoveJobRelocationForeignKey', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260818132300_AddFileMutationParentGenerationProofs', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260821141235_AddCompatibilityFilePublication', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20260825021432_AddWeakStorageVerifiedCleanup', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261002210137_AddOperationEvidencePublications', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261021212418_AddAutomaticSearchTiming', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261029020400_AddReleaseBlocklist', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261112054132_AddQualityProfileUpgradeAllowed', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261119022628_AddAudiobookAddedDate', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261121052354_AddMonitoringQualityProfile', '10.0.8');
INSERT INTO __EFMigrationsHistory VALUES ('20261210142131_AddMovePlacementCoordinates', '10.0.8');
