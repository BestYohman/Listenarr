//! The settings in the database, and the ones for upgrades in `config/upgrades.json`.

use std::path::{Path, PathBuf};

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    App, Shared,
    config::{HIDDEN, write_whole},
    db::get,
    error::{Error, Result},
    folders, paths,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub triggers: Vec<String>,
    pub is_enabled: bool,
}

impl Default for Webhook {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: String::new(),
            url: String::new(),
            kind: "Zapier".to_owned(),
            triggers: Vec::new(),
            is_enabled: true,
        }
    }
}

/// A random id in the form that .NET gives them.
pub fn new_id() -> String {
    let mut bytes = rand::random::<[u8; 16]>();
    bytes[6] = bytes[6] & 0x0F | 0x40;
    bytes[8] = bytes[8] & 0x3F | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// What happens with the files of a finished download.
pub const ACTIONS: [(&str, &str); 4] = [
    ("copy", "Copy"),
    ("move", "Move"),
    (
        "hardlink/copy",
        "Hardlink, or copy when that cannot be done",
    ),
    ("none", "Nothing"),
];

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: i64,
    pub id: i64,
    pub output_path: String,
    pub folder_naming_pattern: String,
    pub file_naming_pattern: String,
    pub multi_file_naming_pattern: String,
    pub enable_metadata_processing: bool,
    pub enable_cover_art_download: bool,
    pub audnexus_api_url: String,
    pub max_concurrent_downloads: i64,
    pub polling_interval_seconds: i64,
    pub enable_notifications: bool,
    pub allowed_file_extensions: Vec<String>,
    pub download_completion_stability_seconds: i64,
    pub missing_source_retry_initial_delay_seconds: i64,
    pub missing_source_max_retries: i64,
    pub completed_file_action: String,
    pub extract_archives: bool,
    pub unmatched_scan_concurrency: i64,
    pub show_completed_external_downloads: bool,
    pub history_retention_days: i64,
    pub failed_download_handling_enabled: bool,
    pub failed_download_auto_search: bool,
    pub import_blacklist_extensions: Vec<String>,
    pub webhook_url: String,
    pub enabled_notification_triggers: Vec<String>,
    pub webhooks: Option<Vec<Webhook>>,
    pub discord_bot_enabled: bool,
    pub discord_application_id: Option<String>,
    pub discord_guild_id: Option<String>,
    pub discord_channel_id: Option<String>,
    pub discord_bot_token: Option<String>,
    pub prowlarr_url: Option<String>,
    pub prowlarr_port: Option<i64>,
    #[serde(skip_serializing)]
    pub prowlarr_api_key_encrypted: Option<String>,
    pub prowlarr_tag_filter: Option<String>,
    pub discord_command_group_name: Option<String>,
    pub discord_command_subcommand_name: Option<String>,
    pub discord_bot_username: Option<String>,
    pub discord_bot_avatar: Option<String>,
    pub enable_amazon_search: bool,
    pub enable_audible_search: bool,
    pub enable_open_library_search: bool,
    pub default_search_region: String,
    pub default_search_language: String,
    pub automatic_search_interval_hours: i64,
    pub automatic_search_cooldown_hours: i64,
    pub automatic_search_book_delay_seconds: i64,
}

impl Default for Settings {
    fn default() -> Self {
        let words = |words: &[&str]| {
            words
                .iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>()
        };
        Self {
            version: 0,
            id: 1,
            output_path: String::new(),
            folder_naming_pattern: "{Author}/{Series}/{Title}".to_owned(),
            file_naming_pattern: "{Title}".to_owned(),
            multi_file_naming_pattern: "{Title}-{DiskNumber:00}-{ChapterNumber:00}".to_owned(),
            enable_metadata_processing: true,
            enable_cover_art_download: true,
            audnexus_api_url: "https://api.audnex.us".to_owned(),
            max_concurrent_downloads: 3,
            polling_interval_seconds: 30,
            enable_notifications: false,
            allowed_file_extensions: words(&[".mp3", ".flac", ".m4a", ".m4b", ".ogg"]),
            download_completion_stability_seconds: 10,
            missing_source_retry_initial_delay_seconds: 30,
            missing_source_max_retries: 3,
            completed_file_action: "copy".to_owned(),
            extract_archives: true,
            unmatched_scan_concurrency: 2,
            show_completed_external_downloads: false,
            history_retention_days: 0,
            failed_download_handling_enabled: true,
            failed_download_auto_search: false,
            import_blacklist_extensions: Vec::new(),
            webhook_url: String::new(),
            enabled_notification_triggers: words(&[
                "book-added",
                "book-downloading",
                "book-available",
                "book-completed",
            ]),
            webhooks: None,
            discord_bot_enabled: false,
            discord_application_id: None,
            discord_guild_id: None,
            discord_channel_id: None,
            discord_bot_token: None,
            prowlarr_url: None,
            prowlarr_port: None,
            prowlarr_api_key_encrypted: None,
            prowlarr_tag_filter: None,
            discord_command_group_name: Some("request".to_owned()),
            discord_command_subcommand_name: Some("audiobook".to_owned()),
            discord_bot_username: None,
            discord_bot_avatar: None,
            enable_amazon_search: true,
            enable_audible_search: true,
            enable_open_library_search: true,
            default_search_region: "us".to_owned(),
            default_search_language: "english".to_owned(),
            automatic_search_interval_hours: 1,
            automatic_search_cooldown_hours: 24,
            automatic_search_book_delay_seconds: 5,
        }
    }
}

/// The columns as they are in the database: the plain ones, and the ones that are kept in another form.
macro_rules! columns {
    ($use:ident) => {
        $use! {
            OutputPath output_path, FolderNamingPattern folder_naming_pattern, FileNamingPattern file_naming_pattern,
            MultiFileNamingPattern multi_file_naming_pattern, EnableMetadataProcessing enable_metadata_processing,
            EnableCoverArtDownload enable_cover_art_download, AudnexusApiUrl audnexus_api_url,
            MaxConcurrentDownloads max_concurrent_downloads, PollingIntervalSeconds polling_interval_seconds,
            EnableNotifications enable_notifications,
            DownloadCompletionStabilitySeconds download_completion_stability_seconds,
            MissingSourceRetryInitialDelaySeconds missing_source_retry_initial_delay_seconds,
            MissingSourceMaxRetries missing_source_max_retries, ExtractArchives extract_archives,
            UnmatchedScanConcurrency unmatched_scan_concurrency,
            ShowCompletedExternalDownloads show_completed_external_downloads,
            HistoryRetentionDays history_retention_days,
            FailedDownloadHandlingEnabled failed_download_handling_enabled,
            FailedDownloadAutoSearch failed_download_auto_search, WebhookUrl webhook_url,
            DiscordBotEnabled discord_bot_enabled, DiscordApplicationId discord_application_id,
            DiscordGuildId discord_guild_id, DiscordChannelId discord_channel_id, DiscordBotToken discord_bot_token,
            ProwlarrUrl prowlarr_url, ProwlarrPort prowlarr_port, ProwlarrApiKeyEncrypted prowlarr_api_key_encrypted,
            ProwlarrTagFilter prowlarr_tag_filter, DiscordCommandGroupName discord_command_group_name,
            DiscordCommandSubcommandName discord_command_subcommand_name, DiscordBotUsername discord_bot_username,
            DiscordBotAvatar discord_bot_avatar, EnableAmazonSearch enable_amazon_search,
            EnableAudibleSearch enable_audible_search, EnableOpenLibrarySearch enable_open_library_search,
            DefaultSearchRegion default_search_region, DefaultSearchLanguage default_search_language,
            AutomaticSearchIntervalHours automatic_search_interval_hours,
            AutomaticSearchCooldownHours automatic_search_cooldown_hours,
            AutomaticSearchBookDelaySeconds automatic_search_book_delay_seconds
        }
    };
}

/// These lists are kept with a bar between the words.
fn split(text: &str) -> Vec<String> {
    text.split('|')
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `MP3` and `mp3` as `.mp3`, each once.
pub fn extensions(words: &[String]) -> Vec<String> {
    let mut kinds: Vec<String> = Vec::new();
    for word in words {
        let kind = format!(
            ".{}",
            word.trim().trim_start_matches(['*', '.']).to_lowercase()
        );
        if kind.len() > 1 && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

/// Numbers that the C# version gives to the actions.
const ACTION_NUMBERS: [(&str, i64); 4] =
    [("none", 0), ("move", 1), ("copy", 2), ("hardlink/copy", 3)];

impl Settings {
    pub async fn load(db: &SqlitePool) -> Result<Self> {
        let Some(row) = sqlx::query("SELECT * FROM ApplicationSettings WHERE Id = 1")
            .fetch_optional(db)
            .await?
        else {
            return Ok(Self::default());
        };
        macro_rules! read {
            ($($column:ident $field:ident),*) => {
                Self {
                    version: get(&row, "Version"),
                    id: 1,
                    allowed_file_extensions: extensions(&split(&get::<String>(&row, "AllowedFileExtensions"))),
                    import_blacklist_extensions: extensions(&split(&get::<String>(&row, "ImportBlacklistExtensions"))),
                    enabled_notification_triggers: split(&get::<String>(&row, "EnabledNotificationTriggers")),
                    completed_file_action: action_name(get(&row, "CompletedFileAction")),
                    webhooks: Some(
                        get::<Option<String>>(&row, "Webhooks")
                            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                            .and_then(|hooks| serde_json::from_value(crate::json::camel_case(hooks)).ok())
                            .unwrap_or_default(),
                    ),
                    $($field: get(&row, stringify!($column)),)*
                }
            };
        }
        Ok(columns!(read))
    }

    /// Fails when somebody else changed the settings after these were read.
    pub async fn save(&mut self, db: &SqlitePool) -> Result<()> {
        let expected = self.version;
        self.check()?;
        sqlx::query(
            "INSERT OR IGNORE INTO ApplicationSettings (Id, AllowedFileExtensions, AudnexusApiUrl, CompletedFileAction,
                DefaultSearchLanguage, DefaultSearchRegion, DiscordBotEnabled, DownloadCompletionStabilitySeconds,
                EnableAmazonSearch, EnableAudibleSearch, EnableCoverArtDownload, EnableMetadataProcessing,
                EnableNotifications, EnableOpenLibrarySearch, EnabledNotificationTriggers, ExtractArchives,
                FailedDownloadAutoSearch, FailedDownloadHandlingEnabled, FileNamingPattern, FolderNamingPattern,
                ImportBlacklistExtensions, MaxConcurrentDownloads, MissingSourceMaxRetries,
                MissingSourceRetryInitialDelaySeconds, MultiFileNamingPattern, OutputPath, PollingIntervalSeconds,
                ShowCompletedExternalDownloads, UnmatchedScanConcurrency, WebhookUrl, Version)
             VALUES (1, '', '', 2, '', '', 0, 10, 1, 1, 1, 1, 0, 1, '', 1, 0, 1, '', '', '', 3, 3, 30, '', '', 30, 0, 2,
                '', 0)",
        )
        .execute(db)
        .await?;
        macro_rules! write {
            ($($column:ident $field:ident),*) => {
                sqlx::query(concat!(
                    "UPDATE ApplicationSettings SET ",
                    $(stringify!($column), " = ?, ",)*
                    "AllowedFileExtensions = ?, ImportBlacklistExtensions = ?, EnabledNotificationTriggers = ?,
                     CompletedFileAction = ?, Webhooks = ?, Version = Version + 1 WHERE Id = 1 AND Version = ?"
                ))
                $(.bind(&self.$field))*
            };
        }
        let hooks: Vec<Value> = self
            .webhooks
            .iter()
            .flatten()
            .map(|hook| {
                json!({ "Id": hook.id, "Name": hook.name, "Url": hook.url, "Type": hook.kind,
                        "Triggers": hook.triggers, "IsEnabled": hook.is_enabled })
            })
            .collect();
        let changed = columns!(write)
            .bind(self.allowed_file_extensions.join("|"))
            .bind(self.import_blacklist_extensions.join("|"))
            .bind(self.enabled_notification_triggers.join("|"))
            .bind(action_number(&self.completed_file_action))
            .bind(json!(hooks).to_string())
            .bind(expected)
            .execute(db)
            .await?;
        if changed.rows_affected() == 0 {
            return Err(Error::conflict(
                "The settings were changed somewhere else. Load the page again and try once more.",
            ));
        }
        self.version = expected + 1;
        Ok(())
    }

    /// Puts what was sent in order, and says what cannot be.
    fn check(&mut self) -> Result<()> {
        self.allowed_file_extensions = extensions(&self.allowed_file_extensions);
        self.import_blacklist_extensions = extensions(&self.import_blacklist_extensions);
        if self.allowed_file_extensions.is_empty() {
            return Err(Error::bad("Name at least one kind of audio file."));
        }
        if !ACTION_NUMBERS
            .iter()
            .any(|(name, _)| *name == self.completed_file_action)
        {
            return Err(Error::bad(
                "That is not something to do with finished downloads.",
            ));
        }
        for (pattern, name) in [
            (&self.folder_naming_pattern, "folders"),
            (&self.file_naming_pattern, "files"),
            (&self.multi_file_naming_pattern, "books with many files"),
        ] {
            if let Some(problem) = crate::naming::problem(pattern) {
                return Err(Error::bad(format!("The names for {name}: {problem}")));
            }
        }
        for (number, name, most) in [
            (&mut self.max_concurrent_downloads, "Downloads at once", 100),
            (
                &mut self.polling_interval_seconds,
                "Seconds between looks at the downloads",
                86_400,
            ),
            (
                &mut self.history_retention_days,
                "Days to keep the history",
                36_500,
            ),
            (
                &mut self.automatic_search_interval_hours,
                "Hours between searches",
                8_760,
            ),
            (
                &mut self.automatic_search_cooldown_hours,
                "Hours before a book is searched again",
                8_760,
            ),
            (
                &mut self.automatic_search_book_delay_seconds,
                "Seconds between books",
                3_600,
            ),
        ] {
            if !(0..=most).contains(number) {
                return Err(Error::bad(format!("{name} must be between 0 and {most}.")));
            }
        }
        Ok(())
    }

    /// For the API: everything except the secrets.
    pub fn answer(&self) -> Value {
        let mut shown = self.clone();
        let hide = |text: &mut String| {
            if !text.trim().is_empty() {
                HIDDEN.clone_into(text);
            }
        };
        hide(&mut shown.webhook_url);
        shown.discord_bot_token.iter_mut().for_each(hide);
        shown
            .webhooks
            .iter_mut()
            .flatten()
            .for_each(|hook| hide(&mut hook.url));
        json!(shown)
    }

    /// Brings back the secrets that came back hidden, and what was left out.
    pub fn restore(&mut self, known: &Self) {
        if self.webhook_url == HIDDEN {
            self.webhook_url.clone_from(&known.webhook_url);
        }
        if self.discord_bot_token.as_deref() == Some(HIDDEN) {
            self.discord_bot_token.clone_from(&known.discord_bot_token);
        }
        for hook in self
            .webhooks
            .iter_mut()
            .flatten()
            .filter(|hook| hook.url == HIDDEN)
        {
            if let Some(known) = known
                .webhooks
                .iter()
                .flatten()
                .find(|known| known.id == hook.id)
            {
                hook.url.clone_from(&known.url);
            }
        }
        if self.webhooks.is_none() {
            self.webhooks.clone_from(&known.webhooks);
        }
        self.prowlarr_url = self
            .prowlarr_url
            .take()
            .or_else(|| known.prowlarr_url.clone());
        self.prowlarr_port = self.prowlarr_port.or(known.prowlarr_port);
        self.prowlarr_tag_filter = self
            .prowlarr_tag_filter
            .take()
            .or_else(|| known.prowlarr_tag_filter.clone());
        self.prowlarr_api_key_encrypted
            .clone_from(&known.prowlarr_api_key_encrypted);
    }
}

fn action_name(number: i64) -> String {
    ACTION_NUMBERS
        .iter()
        .find(|(_, known)| *known == number)
        .map_or("copy", |(name, _)| name)
        .to_owned()
}

fn action_number(name: &str) -> i64 {
    ACTION_NUMBERS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(2, |(_, number)| *number)
}

pub async fn show(State(app): State<Shared>) -> Result<Json<Value>> {
    Ok(Json(Settings::load(&app.db).await?.answer()))
}

pub async fn change(State(app): State<Shared>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let known = Settings::load(&app.db).await?;
    let mut settings: Settings =
        serde_json::from_value(body.clone()).map_err(|error| Error::bad(error.to_string()))?;
    if settings.version <= 0 {
        return Err(Error::conflict(
            "The settings must come with their version. Read them again first.",
        ));
    }
    settings.restore(&known);
    settings.save(&app.db).await?;
    let word = |name: &str| {
        body.get(name)
            .and_then(Value::as_str)
            .filter(|word| !word.trim().is_empty())
    };
    if let (Some(name), Some(password)) = (word("adminUsername"), word("adminPassword")) {
        crate::auth::set_password(&app.db, name, password).await?;
    }
    Ok(Json(settings.answer()))
}

/// What is set for upgrades and for the folders that are watched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Upgrades {
    pub recycle_bin_paths: Vec<String>,
    pub recycle_bin_cleanup_days: i64,
    pub max_active_downloads: i64,
    pub max_active_missing_downloads: i64,
    pub stalled_give_up_hours: i64,
    pub stalled_partial_give_up_hours: i64,
    pub watched_folder: String,
    pub delete_imported_from_watched_folder: bool,
    pub auto_import_folder: String,
    pub auto_import_library: String,
    pub delete_imported_from_auto_import_folder: bool,
}

impl Default for Upgrades {
    fn default() -> Self {
        Self {
            recycle_bin_paths: Vec::new(),
            recycle_bin_cleanup_days: 0,
            max_active_downloads: 5,
            max_active_missing_downloads: 10,
            stalled_give_up_hours: 6,
            stalled_partial_give_up_hours: 24,
            watched_folder: String::new(),
            delete_imported_from_watched_folder: false,
            auto_import_folder: String::new(),
            auto_import_library: String::new(),
            delete_imported_from_auto_import_folder: true,
        }
    }
}

const MOST_DAYS: i64 = 3650;
const MOST_DOWNLOADS: i64 = 100;
const MOST_HOURS: i64 = 720;

impl Upgrades {
    pub fn load(app: &App) -> Self {
        let path = app.config.in_config("upgrades.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(text.trim_start_matches('\u{feff}')).map_or_else(
            |error| {
                tracing::warn!("{} could not be read: {error}", path.display());
                Self::default()
            },
            Self::clean,
        )
    }

    fn clean(mut self) -> Self {
        let mut bins: Vec<String> = Vec::new();
        for bin in self
            .recycle_bin_paths
            .iter()
            .map(|bin| bin.trim())
            .filter(|bin| !bin.is_empty())
        {
            if !bins.iter().any(|known| known.eq_ignore_ascii_case(bin)) {
                bins.push(bin.to_owned());
            }
        }
        self.recycle_bin_paths = bins;
        for folder in [
            &mut self.watched_folder,
            &mut self.auto_import_folder,
            &mut self.auto_import_library,
        ] {
            *folder = folder.trim().to_owned();
        }
        self
    }

    pub fn bins(&self) -> impl Iterator<Item = &Path> {
        self.recycle_bin_paths.iter().map(Path::new)
    }

    /// Folders that are already saved may be away for now, such as on a drive that is switched off.
    async fn problem(&self, known: &Self, db: &SqlitePool) -> Result<Option<String>> {
        for (number, name, most) in [
            (
                self.recycle_bin_cleanup_days,
                "Days to keep replaced copies",
                MOST_DAYS,
            ),
            (
                self.max_active_downloads,
                "Upgrades at once",
                MOST_DOWNLOADS,
            ),
            (
                self.max_active_missing_downloads,
                "Missing books at once",
                MOST_DOWNLOADS,
            ),
            (
                self.stalled_give_up_hours,
                "Hours before giving up on a torrent that never started",
                MOST_HOURS,
            ),
            (
                self.stalled_partial_give_up_hours,
                "Hours before giving up on a torrent that stopped",
                MOST_HOURS,
            ),
        ] {
            if !(0..=most).contains(&number) {
                return Ok(Some(format!("{name} must be between 0 and {most}.")));
            }
        }
        let roots = folders::all(db).await?;
        let library = |path: &Path| {
            roots
                .iter()
                .any(|root| paths::overlap(path, Path::new(&root.path)))
        };
        for bin in &self.recycle_bin_paths {
            let path = match paths::typed_folder(bin) {
                Ok(path) => path,
                Err(problem) => return Ok(Some(problem)),
            };
            if !known.recycle_bin_paths.contains(bin) && !path.is_dir() {
                return Ok(Some(format!(
                    "\"{bin}\" does not exist or cannot be reached."
                )));
            }
            if roots
                .iter()
                .any(|root| paths::bin_overlaps(&path, Path::new(&root.path)))
            {
                return Ok(Some(format!(
                    "\"{bin}\" overlaps a library folder. Choose a folder outside your library."
                )));
            }
        }
        for (folder, saved) in [
            (&self.watched_folder, &known.watched_folder),
            (&self.auto_import_folder, &known.auto_import_folder),
        ] {
            if folder.is_empty() || folder.eq_ignore_ascii_case(saved) {
                continue;
            }
            let path = match paths::typed_folder(folder) {
                Ok(path) => path,
                Err(problem) => return Ok(Some(problem)),
            };
            let problem = if !path.is_dir() {
                "does not exist or cannot be reached."
            } else if paths::is_whole_drive(&path) {
                "is a whole drive. Choose a folder on it."
            } else if library(&path) {
                "overlaps a library folder. Choose a folder outside your library."
            } else {
                continue;
            };
            return Ok(Some(format!("\"{folder}\" {problem}")));
        }
        if !self.watched_folder.is_empty()
            && !self.auto_import_folder.is_empty()
            && paths::overlap(
                Path::new(&self.watched_folder),
                Path::new(&self.auto_import_folder),
            )
        {
            return Ok(Some("The watched folder and the automatic import folder must be apart, not one in the other.".to_owned()));
        }
        if !self.auto_import_library.is_empty()
            && self.auto_import_library != known.auto_import_library
            && !roots.iter().any(|root| {
                paths::is_same(Path::new(&root.path), Path::new(&self.auto_import_library))
            })
        {
            return Ok(Some(format!(
                "\"{}\" is not one of your library folders.",
                self.auto_import_library
            )));
        }
        Ok(None)
    }

    pub async fn save(self, app: &App) -> Result<Self> {
        let new = self.clean();
        if let Some(problem) = new.problem(&Self::load(app), &app.db).await? {
            return Err(Error::bad(problem));
        }
        write_whole(
            &app.config.in_config("upgrades.json"),
            &serde_json::to_string_pretty(&new)?,
        )?;
        Ok(new)
    }

    pub fn watched(&self) -> Option<PathBuf> {
        (!self.watched_folder.is_empty()).then(|| PathBuf::from(&self.watched_folder))
    }

    pub fn auto_import(&self) -> Option<PathBuf> {
        (!self.auto_import_folder.is_empty()).then(|| PathBuf::from(&self.auto_import_folder))
    }
}

pub async fn upgrades(State(app): State<Shared>) -> Json<Upgrades> {
    Json(Upgrades::load(&app))
}

pub async fn change_upgrades(
    State(app): State<Shared>,
    Json(new): Json<Upgrades>,
) -> Result<Json<Upgrades>> {
    Ok(Json(new.save(&app).await?))
}
