//! New builds: finding them in the releases of this version, and putting them in place of the running program.
//!
//! The program that is replaced watches the new one start. When the new one stops before it is ready, the old one and
//! the database from before come back.

use std::{
    io::Read as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    App, Shared,
    config::write_whole,
    dates::Moment,
    error::{Error, Result},
    http,
    system::VERSION,
};

const REPOSITORY: &str = "BestYohman/Listenarr";
const FILE: &str = "listenarr-rust-win-x64.exe";
pub const FINISH: &str = "--finish-update";
/// Only for the test of updating, and only from this computer.
const TEST_FEED: &str = "LISTENARR_UPDATE_TEST_FEED";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub build: u32,
    pub notes: String,
}

#[derive(Clone, Debug, Default)]
pub struct Known {
    pub latest: Option<Release>,
    pub checked: Option<Moment>,
    pub doing: Option<String>,
    pub problem: Option<String>,
}

#[derive(Default)]
pub struct Updates {
    state: Mutex<Known>,
    turn: tokio::sync::Mutex<()>,
    /// Rings when the program has to end, so that the new one can start.
    pub end: tokio::sync::Notify,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Wish {
    automatic: bool,
}

impl Default for Wish {
    fn default() -> Self {
        Self { automatic: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Plan {
    from: String,
    to: String,
    /// "swapped", "started" or "restored".
    state: String,
    program: PathBuf,
    arguments: Vec<String>,
    folder: PathBuf,
    database: PathBuf,
    is_hidden: bool,
}

pub fn build() -> Option<u32> {
    VERSION.parse().ok()
}

fn program() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// Everything of an update is in a folder beside the program.
fn place(program: &Path) -> PathBuf {
    program
        .parent()
        .map_or_else(|| PathBuf::from("update"), |folder| folder.join("update"))
}

fn read_plan(place: &Path) -> Option<Plan> {
    serde_json::from_str(&std::fs::read_to_string(place.join("plan.json")).ok()?).ok()
}

fn write_plan(place: &Path, plan: &Plan) -> anyhow::Result<()> {
    write_whole(
        &place.join("plan.json"),
        &serde_json::to_string_pretty(plan)?,
    )
}

pub fn can_install() -> bool {
    cfg!(windows) && cfg!(target_arch = "x86_64") && build().is_some()
}

impl Updates {
    pub fn state(&self) -> Known {
        self.state.lock().unwrap().clone()
    }

    fn change(&self, change: impl FnOnce(&mut Known)) {
        change(&mut self.state.lock().unwrap());
    }
}

/// A newer build than this one.
pub fn newer(state: &Known) -> Option<&Release> {
    let own = build()?;
    state.latest.as_ref().filter(|latest| latest.build > own)
}

fn wish(app: &App) -> Wish {
    std::fs::read_to_string(app.config.in_config("updates.json")).map_or_else(
        |_| Wish::default(),
        |text| serde_json::from_str(&text).unwrap_or(Wish { automatic: false }),
    )
}

pub fn is_automatic(app: &App) -> bool {
    wish(app).automatic
}

pub fn set_automatic(app: &App, automatic: bool) -> Result<()> {
    Ok(write_whole(
        &app.config.in_config("updates.json"),
        &serde_json::to_string_pretty(&Wish { automatic })?,
    )?)
}

fn feed() -> Option<String> {
    let feed = std::env::var(TEST_FEED).ok()?;
    let url = url::Url::parse(&feed).ok()?;
    (url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
        .then(|| feed.trim_end_matches('/').to_owned())
}

fn read_releases(answer: &Value) -> Option<Release> {
    answer
        .as_array()?
        .iter()
        .filter(|release| release["draft"] != true)
        .filter_map(|release| {
            let build = release["tag_name"]
                .as_str()?
                .strip_prefix("rust-")?
                .parse()
                .ok()?;
            let has = |name: &str| {
                release["assets"]
                    .as_array()
                    .is_some_and(|assets| assets.iter().any(|asset| asset["name"] == name))
            };
            (has(FILE) && has(&format!("{FILE}.sha256"))).then(|| Release {
                build,
                notes: release["body"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .max_by_key(|release| release.build)
}

/// The releases of the C# version are in the same list, so there can be more than one page.
async fn newest() -> Result<Option<Release>> {
    const PAGE: usize = 100;
    let address = feed().map_or_else(
        || format!("https://api.github.com/repos/{REPOSITORY}/releases"),
        |feed| format!("{feed}/releases.json"),
    );
    let mut newest: Option<Release> = None;
    for page in 1..=5 {
        let response = http::CLIENT
            .get(format!("{address}?per_page={PAGE}&page={page}"))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await?
            .error_for_status()?;
        let answer: Value = serde_json::from_slice(&http::read(response, 16 << 20).await?)?;
        let found = read_releases(&answer);
        if found.as_ref().map(|release| release.build)
            > newest.as_ref().map(|release| release.build)
        {
            newest = found;
        }
        if answer.as_array().is_none_or(|all| all.len() < PAGE) {
            break;
        }
    }
    Ok(newest)
}

pub async fn check(app: &App) -> Result<()> {
    let result = newest().await;
    match result {
        Ok(latest) => {
            app.updates.change(|state| {
                state.latest = latest;
                state.checked = Some(Moment::now());
                state.problem = None;
            });
            Ok(())
        }
        Err(error) => {
            app.updates.change(|state| state.problem = Some("GitHub could not be reached, so Listenarr does not know if there is a new build.".to_owned()));
            tracing::warn!("New builds could not be looked for: {}", error.message());
            Err(Error::bad("GitHub could not be reached."))
        }
    }
}

async fn download(build: u32, to: &Path) -> Result<()> {
    let base = feed().map_or_else(
        || format!("https://github.com/{REPOSITORY}/releases/download/rust-{build}"),
        |feed| format!("{feed}/rust-{build}"),
    );
    let get = |name: String| {
        let address = format!("{base}/{name}");
        async move {
            http::CLIENT
                .get(address)
                .timeout(Duration::from_secs(1800))
                .send()
                .await?
                .error_for_status()
        }
    };
    let sum = http::read(get(format!("{FILE}.sha256")).await?, 1 << 16).await?;
    let expected = String::from_utf8_lossy(&sum)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let bytes = http::read(get(FILE.to_owned()).await?, 200 << 20).await?;
    let actual: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if expected.len() != 64 || actual != expected {
        return Err(Error::bad(
            "The download does not match its published checksum, so it was not used.",
        ));
    }
    if let Some(folder) = to.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    Ok(tokio::fs::write(to, &bytes).await?)
}

fn start(
    program: &Path,
    arguments: &[String],
    folder: &Path,
    is_hidden: bool,
) -> std::io::Result<Child> {
    let mut command = Command::new(program);
    command.args(arguments).current_dir(folder);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NEW_CONSOLE: u32 = 0x10;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(if is_hidden { NO_WINDOW } else { NEW_CONSOLE });
    }
    #[cfg(not(windows))]
    let _ = is_hidden;
    command.spawn()
}

#[cfg(windows)]
fn has_hidden_window() -> bool {
    use windows_sys::Win32::{
        System::Console::GetConsoleWindow, UI::WindowsAndMessaging::IsWindowVisible,
    };
    // SAFETY: both only look at the window of this program.
    unsafe {
        let window = GetConsoleWindow();
        window.is_null() || IsWindowVisible(window) == 0
    }
}

#[cfg(not(windows))]
fn has_hidden_window() -> bool {
    true
}

/// Downloads the newest build, waits until nothing is going on, and changes over to it.
pub async fn install(app: &Shared) -> Result<()> {
    let _turn = app
        .updates
        .turn
        .try_lock()
        .map_err(|_| Error::conflict("An update is going on already."))?;
    let (Some(program), true) = (program(), can_install()) else {
        return Err(Error::bad("This copy cannot update itself."));
    };
    let Some(release) = newer(&app.updates.state()).cloned() else {
        return Err(Error::bad("There is no newer build."));
    };
    let result = change_over(app, &program, release.build).await;
    app.updates.change(|state| {
        state.doing = result.as_ref().ok().map(|()| {
            format!(
                "Restarting with build {}. This takes a few seconds.",
                release.build
            )
        });
        state.problem = result.as_ref().err().map(|error| {
            format!(
                "Build {} could not be installed. {}",
                release.build,
                error.message()
            )
        });
    });
    result
}

async fn change_over(app: &Shared, program: &Path, build: u32) -> Result<()> {
    let place = place(program);
    let new = place.join("new.exe");
    app.updates
        .change(|state| state.doing = Some(format!("Downloading build {build}.")));
    download(build, &new).await?;
    app.updates.change(|state| {
        state.doing = Some(format!(
            "Build {build} is ready. It is installed as soon as nothing is being imported."
        ))
    });
    // Held until this program has ended.
    let turn = loop {
        let turn = app.files_turn.lock().await;
        if !app.direct.is_busy() {
            break turn;
        }
        // Imports go on while a download of its own is running.
        drop(turn);
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    let before = place.join("before.db");
    let _ = tokio::fs::remove_file(&before).await;
    sqlx::query("VACUUM INTO ?")
        .bind(before.to_string_lossy())
        .execute(&app.db)
        .await?;
    let plan = Plan {
        from: VERSION.to_owned(),
        to: build.to_string(),
        state: "swapped".to_owned(),
        program: program.to_path_buf(),
        arguments: std::env::args()
            .skip(1)
            .filter(|word| word != "--new")
            .collect(),
        folder: std::env::current_dir()?,
        database: app.config.database(),
        is_hidden: has_hidden_window(),
    };
    write_plan(&place, &plan)?;
    // Windows lets a running program be renamed, but not deleted.
    let previous = place.join("previous.exe");
    let _ = std::fs::remove_file(&previous);
    std::fs::rename(program, &previous)?;
    if let Err(error) = std::fs::rename(&new, program) {
        std::fs::rename(&previous, program)?;
        return Err(Error::bad(format!(
            "The program could not be replaced: {error}"
        )));
    }
    let mut helper = Command::new(&previous);
    helper
        .arg(FINISH)
        .arg(&place)
        .current_dir(&place)
        .stdin(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        helper.creation_flags(0x0800_0000);
    }
    match helper.spawn() {
        // The pipe stays open until this program ends, which is how the helper knows.
        Ok(helper) => std::mem::forget(helper),
        Err(error) => {
            std::fs::rename(program, &new)?;
            std::fs::rename(&previous, program)?;
            return Err(Error::bad(format!(
                "The update could not be started: {error}"
            )));
        }
    }
    std::mem::forget(turn);
    tracing::info!("Changing over to build {build}");
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        app.updates.end.notify_one();
        // Open pages can keep the server from ending.
        tokio::time::sleep(Duration::from_secs(10)).await;
        std::process::exit(0);
    });
    Ok(())
}

fn log(place: &Path, text: &str) {
    use std::io::Write as _;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(place.join("update.log"))
    {
        let _ = writeln!(
            file,
            "{} {text}",
            crate::dates::now().get(..19).unwrap_or_default()
        );
    }
}

/// Runs in the old program, after it has made room: starts the new one and sees to it that one of them works.
pub fn finish(place: &Path) -> anyhow::Result<()> {
    let mut nothing = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut nothing);
    std::thread::sleep(Duration::from_secs(1));
    let plan = read_plan(place).ok_or_else(|| anyhow::anyhow!("There is no update to finish"))?;
    let mut child = start(&plan.program, &plan.arguments, &plan.folder, plan.is_hidden)?;
    log(place, &format!("Started build {}", plan.to));
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(300) {
        if read_plan(place).is_some_and(|plan| plan.state == "started") {
            log(place, &format!("Build {} is ready", plan.to));
            return Ok(());
        }
        if let Some(code) = child.try_wait()? {
            log(
                place,
                &format!(
                    "Build {} stopped ({code}), so build {} comes back",
                    plan.to, plan.from
                ),
            );
            return go_back(place, &plan);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    log(
        place,
        &format!("Build {} takes long to start and was left running", plan.to),
    );
    Ok(())
}

fn go_back(place: &Path, plan: &Plan) -> anyhow::Result<()> {
    std::thread::sleep(Duration::from_secs(1));
    let failed = place.join("failed.exe");
    let _ = std::fs::remove_file(&failed);
    std::fs::rename(&plan.program, &failed)?;
    std::fs::copy(place.join("previous.exe"), &plan.program)?;
    let before = place.join("before.db");
    if before.is_file() {
        std::fs::copy(&before, &plan.database)?;
        for end in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", plan.database.display()));
        }
    }
    write_plan(
        place,
        &Plan {
            state: "restored".to_owned(),
            ..plan.clone()
        },
    )?;
    start(&plan.program, &plan.arguments, &plan.folder, plan.is_hidden)?;
    log(place, &format!("Started build {} again", plan.from));
    Ok(())
}

/// The new program is ready. Tells the old one, which then ends.
pub fn confirm() {
    let Some(place) = program().map(|program| place(&program)) else {
        return;
    };
    if let Some(plan) =
        read_plan(&place).filter(|plan| plan.state == "swapped" && plan.to == VERSION)
        && let Err(error) = write_plan(
            &place,
            &Plan {
                state: "started".to_owned(),
                ..plan
            },
        )
    {
        tracing::error!("The update could not be finished: {error}");
    }
}

/// What happened the last time.
pub fn last() -> Option<(String, bool)> {
    let plan = read_plan(&place(&program()?))?;
    match plan.state.as_str() {
        "restored" if plan.from == VERSION => Some((
            format!(
                "Build {} did not start, so build {} was put back. It is not tried again by itself. The next build will be.",
                plan.to, plan.from
            ),
            true,
        )),
        "started" if plan.to == VERSION => {
            Some((format!("Updated from build {}.", plan.from), false))
        }
        _ => None,
    }
}

/// Looks for a new build, and installs it when that is wanted.
pub async fn run(app: &Shared) -> Result<()> {
    if build().is_none() {
        return Ok(());
    }
    check(app).await?;
    let failed = program()
        .and_then(|program| read_plan(&place(&program)))
        .filter(|plan| plan.state == "restored")
        .map(|plan| plan.to);
    let newest = newer(&app.updates.state()).map(|release| release.build.to_string());
    if can_install() && is_automatic(app) && newest.is_some() && newest != failed {
        install(app).await?;
    }
    Ok(())
}

fn answer(app: &App) -> Value {
    let state = app.updates.state();
    let newer = newer(&state);
    let last = last();
    json!({
        "currentVersion": VERSION,
        "currentBuild": build(),
        "latestBuild": state.latest.as_ref().map(|latest| latest.build),
        "releaseUrl": state.latest.as_ref().map(|latest| page_of(latest.build)),
        "updateAvailable": newer.is_some(),
        "canInstall": can_install(),
        "automatic": is_automatic(app),
        "state": if state.doing.is_some() { "installing" } else { "idle" },
        "message": state.doing.or_else(|| state.problem.clone()).or_else(|| last.as_ref().map(|(text, _)| text.clone())),
        "isProblem": state.problem.is_some() || last.is_some_and(|(_, is_problem)| is_problem),
        "lastCheckedAt": state.checked,
    })
}

pub fn page_of(build: u32) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/rust-{build}")
}

pub async fn show(State(app): State<Shared>) -> Json<Value> {
    Json(answer(&app))
}

pub async fn look(State(app): State<Shared>) -> Json<Value> {
    // What went wrong is in the answer.
    let _ = check(&app).await;
    Json(answer(&app))
}

pub async fn install_now(State(app): State<Shared>) -> Json<Value> {
    let own = app.clone();
    tokio::spawn(async move {
        if let Err(error) = install(&own).await {
            tracing::error!("The update did not work: {}", error.message());
        }
    });
    Json(answer(&app))
}

pub async fn choose(State(app): State<Shared>, Json(wish): Json<Value>) -> Result<Json<Value>> {
    set_automatic(
        &app,
        wish["automatic"]
            .as_bool()
            .ok_or_else(|| Error::bad("Say whether it is automatic."))?,
    )?;
    Ok(Json(answer(&app)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_takes_its_own_releases() {
        let assets = json!([{ "name": FILE }, { "name": format!("{FILE}.sha256") }]);
        let all = json!([
            { "tag_name": "upgrades-98", "assets": assets },
            { "tag_name": "rust-7", "assets": assets, "body": "New" },
            { "tag_name": "rust-9", "assets": [{ "name": FILE }] },
            { "tag_name": "rust-8", "draft": true, "assets": assets },
            { "tag_name": "rust-6", "assets": assets },
        ]);
        assert_eq!(
            read_releases(&all),
            Some(Release {
                build: 7,
                notes: "New".into()
            })
        );
    }

    #[test]
    fn goes_back_when_the_new_one_stops() {
        let folder =
            std::env::temp_dir().join(format!("listenarr-update-{:x}", rand::random::<u64>()));
        let place = folder.join("update");
        std::fs::create_dir_all(&place).unwrap();
        let program = folder.join("program");
        std::fs::write(&program, "new").unwrap();
        std::fs::write(place.join("previous.exe"), "old").unwrap();
        std::fs::write(place.join("before.db"), "before").unwrap();
        let database = folder.join("listenarr.db");
        std::fs::write(&database, "after").unwrap();
        let plan = Plan {
            from: "1".into(),
            to: "2".into(),
            state: "swapped".into(),
            program: program.clone(),
            arguments: Vec::new(),
            folder: folder.clone(),
            database: database.clone(),
            is_hidden: true,
        };
        // It is no program that could be started, which is the last thing that is tried.
        assert!(go_back(&place, &plan).is_err());
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(&database).unwrap(), "before");
        assert_eq!(read_plan(&place).unwrap().state, "restored");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
