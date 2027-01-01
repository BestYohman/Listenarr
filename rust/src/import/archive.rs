//! Unpacking archives that hold a book.

use std::path::{Path, PathBuf};

use crate::{
    error::{Error, Result},
    paths::extension,
};

pub fn is_archive(path: &Path) -> bool {
    ["zip", "rar", "7z", "tar", "gz", "tgz"].contains(&extension(path).as_str())
}

/// Puts everything of an archive into a new folder.
pub async fn unpack(archive: &Path, into: &Path) -> Result<()> {
    tokio::fs::create_dir_all(into).await?;
    if extension(archive) == "zip" {
        let (archive, into) = (archive.to_path_buf(), into.to_path_buf());
        return tokio::task::spawn_blocking(move || unzip(&archive, &into)).await?;
    }
    let failed = |why: String| {
        Error::bad(format!(
            "\"{}\" could not be unpacked: {why}",
            archive.file_name().unwrap_or_default().to_string_lossy()
        ))
    };
    // Windows has this program since 2018. It knows all of these, and never writes outside of the folder.
    let program = if cfg!(windows) {
        std::env::var_os("SystemRoot").map_or_else(
            || PathBuf::from("tar"),
            |root| Path::new(&root).join("System32").join("tar.exe"),
        )
    } else {
        PathBuf::from("bsdtar")
    };
    let mut command = tokio::process::Command::new(program);
    command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(3600), command.output())
        .await
        .map_err(|_| failed("it took too long".into()))?
        .map_err(|_| {
            failed("there is no program for it on this computer. Unpack it by hand".into())
        })?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        return Err(failed(
            text.lines()
                .next()
                .unwrap_or("the archive may be broken")
                .to_owned(),
        ));
    }
    Ok(())
}

fn unzip(archive: &Path, into: &Path) -> Result<()> {
    let broken = |error: zip::result::ZipError| {
        Error::bad(format!("The archive could not be read: {error}"))
    };
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(archive)?))
        .map_err(broken)?;
    for place in 0..zip.len() {
        let mut entry = zip.by_index(place).map_err(broken)?;
        // Names that lead out of the folder are left out.
        let Some(name) = entry.enclosed_name().filter(|_| !entry.is_dir()) else {
            continue;
        };
        let path = into.join(name);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = std::fs::File::create(&path)?;
        std::io::copy(&mut entry, &mut file)?;
    }
    Ok(())
}
