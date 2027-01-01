//! Putting new files into the library so that a crash at any moment leaves the old ones or the new ones, never a mix.
//!
//! 1. The new files are copied next to their places, under other names.
//! 2. What is going to happen is written into a journal.
//! 3. The old files get other names, and the new ones their own.
//! 4. The database is changed in one step.
//!
//! When Listenarr starts and finds a journal, step 4 tells whether everything is undone or only tidied up.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    App,
    error::{Error, Result},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct New {
    pub from: PathBuf,
    /// Next to where it goes, so that it only has to be renamed.
    pub temporary: PathBuf,
    pub to: PathBuf,
    pub length: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Old {
    pub id: i64,
    pub path: PathBuf,
    /// The name that it has until it goes to the recycle bin.
    pub temporary: PathBuf,
    pub length: u64,
    pub digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journal {
    pub download: String,
    pub new: Vec<New>,
    pub old: Vec<Old>,
}

fn folder(app: &App) -> PathBuf {
    app.config.in_config("imports")
}

impl Journal {
    fn path(&self, app: &App) -> PathBuf {
        folder(app).join(format!("{}.json", self.download))
    }

    fn save(&self, app: &App) -> Result<()> {
        crate::config::write_whole(&self.path(app), &serde_json::to_string(self)?)?;
        Ok(())
    }

    fn forget(&self, app: &App) {
        if let Err(error) = std::fs::remove_file(self.path(app)) {
            tracing::warn!("The journal of an import stays: {error}");
        }
    }

    /// Steps 1 to 3. After an error everything is as it was.
    pub async fn carry_out(&self, app: &App, as_link: bool) -> Result<()> {
        for new in &self.new {
            if let Err(error) = copy(&new.from, &new.temporary, as_link).await {
                // Nothing has its final name yet.
                for new in &self.new {
                    let _ = tokio::fs::remove_file(&new.temporary).await;
                }
                return Err(error);
            }
        }
        self.save(app)?;
        let result = self.swap().await;
        if result.is_err() {
            self.undo().await?;
            self.forget(app);
        }
        result
    }

    async fn swap(&self) -> Result<()> {
        for old in &self.old {
            tokio::fs::rename(&old.path, &old.temporary)
                .await
                .map_err(|error| in_use(&old.path, &error))?;
        }
        for new in &self.new {
            if tokio::fs::try_exists(&new.to).await? {
                return Err(Error::conflict(format!(
                    "\"{}\" is there already.",
                    new.to.display()
                )));
            }
            tokio::fs::rename(&new.temporary, &new.to)
                .await
                .map_err(|error| in_use(&new.to, &error))?;
        }
        Ok(())
    }

    /// Puts everything back. Can be done again and again until it works.
    pub async fn undo(&self) -> Result<()> {
        for new in &self.new {
            if tokio::fs::try_exists(&new.temporary).await? {
                tokio::fs::remove_file(&new.temporary).await?;
            } else if self.is_ours(new).await? {
                tokio::fs::remove_file(&new.to).await?;
            }
        }
        for old in &self.old {
            if tokio::fs::try_exists(&old.temporary).await? {
                if tokio::fs::try_exists(&old.path).await? {
                    return Err(Error::conflict(format!(
                        "\"{}\" cannot be put back, as another file is there.",
                        old.path.display()
                    )));
                }
                tokio::fs::rename(&old.temporary, &old.path).await?;
            }
        }
        Ok(())
    }

    /// Whether the file in the place of a new one is really the one that was put there. Every copy was complete before
    /// the first one got its name, so one without its other name has its final one.
    async fn is_ours(&self, new: &New) -> Result<bool> {
        let is_old = self
            .old
            .iter()
            .any(|old| old.path == new.to && !old.temporary.exists());
        Ok(!is_old
            && tokio::fs::metadata(&new.to)
                .await
                .is_ok_and(|placed| placed.len() == new.length))
    }

    /// After the database knows the new files.
    pub fn done(&self, app: &App) {
        self.forget(app);
    }
}

fn in_use(path: &Path, error: &std::io::Error) -> Error {
    Error::conflict(format!(
        "\"{}\" could not be changed. Another program may be using it. ({error})",
        path.display()
    ))
}

/// Copies a file completely, or makes it appear in a second place without using more room.
pub async fn copy(from: &Path, to: &Path, as_link: bool) -> Result<()> {
    if let Some(folder) = to.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    if as_link && tokio::fs::hard_link(from, to).await.is_ok() {
        return Ok(());
    }
    let expected = tokio::fs::metadata(from).await?.len();
    if let Some((free, _)) = to.parent().and_then(crate::disk::room)
        && free < expected + (64 << 20)
    {
        return Err(Error::conflict(format!(
            "There is not enough room for it on the drive of \"{}\".",
            to.display()
        )));
    }
    let copied = async {
        tokio::fs::copy(from, to).await?;
        let file = tokio::fs::OpenOptions::new().write(true).open(to).await?;
        file.sync_all().await?;
        Ok::<_, std::io::Error>(file.metadata().await?.len())
    }
    .await;
    match copied {
        Ok(length) if length == expected => Ok(()),
        Ok(_) => Err(Error::conflict(format!(
            "\"{}\" was not copied completely.",
            from.display()
        ))),
        Err(error) => Err(Error::conflict(format!(
            "\"{}\" could not be copied: {error}",
            from.display()
        ))),
    }
}

pub async fn digest(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(path)?;
        let mut sum = Sha256::new();
        std::io::copy(&mut file, &mut sum)?;
        Ok(sum
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect())
    })
    .await?
}

/// Finishes or undoes what was interrupted. Runs before anything else touches the library.
pub async fn recover(app: &App) -> Result<()> {
    let Ok(mut all) = tokio::fs::read_dir(folder(app)).await else {
        return Ok(());
    };
    while let Some(entry) = all.next_entry().await? {
        let path = entry.path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let Ok(journal) = serde_json::from_str::<Journal>(&tokio::fs::read_to_string(&path).await?)
        else {
            tracing::error!("The journal {} cannot be read", path.display());
            continue;
        };
        let status: Option<i64> = sqlx::query_scalar("SELECT Status FROM Downloads WHERE Id = ?")
            .bind(&journal.download)
            .fetch_optional(&app.db)
            .await?;
        // Files that were chosen by hand belong to no download. There the database knows the files themselves.
        let mut is_written = status == Some(crate::downloads::status::MOVED);
        if status.is_none() && !journal.new.is_empty() && journal.old.is_empty() {
            let known: i64 =
                sqlx::query_scalar("SELECT count(*) FROM AudiobookFiles WHERE Path = ?")
                    .bind(journal.new[0].to.to_string_lossy())
                    .fetch_one(&app.db)
                    .await?;
            is_written = known > 0;
        }
        if is_written {
            journal.forget(app);
            continue;
        }
        match journal.undo().await {
            Ok(()) => {
                tracing::info!("Undid an import that was interrupted");
                journal.forget(app);
            }
            Err(error) => tracing::error!(
                "An interrupted import cannot be undone yet: {}",
                error.message()
            ),
        }
    }
    Ok(())
}

/// Whether the files of a download are still on their way back.
pub fn is_open(app: &App, download: &str) -> bool {
    folder(app).join(format!("{download}.json")).exists()
}
