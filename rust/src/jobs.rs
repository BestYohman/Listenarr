//! What happens without anybody asking, and when.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::sync::Notify;

use crate::{
    Shared, abook,
    catalog::{follow, shelf::Kind},
    dates::Moment,
    downloads::{cleanup, monitor},
    error::Result,
    history, import, scan,
    search::automatic,
    settings::Settings,
    update,
    watched::{self, Which},
};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Search,
    Abook,
    Authors,
    Series,
    Monitor,
    Import,
    Cleanup,
    Recycle,
    Scan,
    Watched,
    Dropped,
    History,
    Update,
}

pub const ALL: [Job; 13] = [
    Job::Monitor,
    Job::Import,
    Job::Cleanup,
    Job::Search,
    Job::Abook,
    Job::Watched,
    Job::Dropped,
    Job::Authors,
    Job::Series,
    Job::Recycle,
    Job::Scan,
    Job::History,
    Job::Update,
];

impl Job {
    pub fn key(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Abook => "abook",
            Self::Authors => "authors",
            Self::Series => "series",
            Self::Monitor => "monitor",
            Self::Import => "import",
            Self::Cleanup => "cleanup",
            Self::Recycle => "recycle",
            Self::Scan => "scan",
            Self::Watched => "watched",
            Self::Dropped => "dropped",
            Self::History => "history",
            Self::Update => "update",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "Search for wanted books",
            Self::Abook => "Look the next book up on abook.link",
            Self::Authors => "Add new books of followed authors",
            Self::Series => "Add new books of followed series",
            Self::Monitor => "Follow the downloads",
            Self::Import => "Import finished downloads",
            Self::Cleanup => "Clean up after imports",
            Self::Recycle => "Put replaced copies into the recycle bin",
            Self::Scan => "Look through the library folders",
            Self::Watched => "Look into the folder for failed books",
            Self::Dropped => "Look into the automatic import folder",
            Self::History => "Forget old history",
            Self::Update => "Look for a new build",
        }
    }

    /// Nobody has to start these by hand, or nothing would come of it.
    pub fn is_quiet(self) -> bool {
        matches!(self, Self::Abook)
    }

    /// How long it waits after Listenarr started, so that not everything happens at once.
    fn first(self) -> Duration {
        match self {
            Self::Monitor | Self::Import => Duration::from_secs(10),
            Self::Cleanup | Self::Watched | Self::Dropped => MINUTE,
            Self::Abook | Self::Recycle | Self::Update => 2 * MINUTE,
            Self::Search => 5 * MINUTE,
            Self::Authors | Self::History => 10 * MINUTE,
            Self::Series => 15 * MINUTE,
            Self::Scan => 30 * MINUTE,
        }
    }

    async fn every(self, app: &Shared) -> Duration {
        let settings = Settings::load(&app.db).await.unwrap_or_default();
        match self {
            Self::Search => automatic::interval(&settings),
            Self::Monitor => monitor::interval(&settings),
            Self::Import => Duration::from_secs(20),
            Self::Abook | Self::Dropped => MINUTE,
            Self::Recycle | Self::Watched => 2 * MINUTE,
            Self::Cleanup => 5 * MINUTE,
            // Each author and series is looked at once a day. This only finds the ones whose day is over.
            Self::Authors | Self::Series => HOUR,
            Self::History | Self::Scan => 24 * HOUR,
            Self::Update => 12 * HOUR,
        }
    }

    async fn run(self, app: &Shared) -> Result<()> {
        match self {
            Self::Search => automatic::run(app).await,
            Self::Abook => abook::lookup::run(app).await,
            Self::Authors => follow::run(app, Kind::Author).await,
            Self::Series => follow::run(app, Kind::Series).await,
            Self::Monitor => monitor::run(app).await,
            Self::Import => import::run(app).await,
            Self::Cleanup => cleanup::run(app).await,
            Self::Recycle => import::recycle::run(app).await,
            Self::Scan => scan::run(app).await,
            Self::Update => update::run(app).await,
            Self::Watched => watched::run(app, Which::Failed).await,
            Self::Dropped => watched::run(app, Which::Drop).await,
            Self::History => {
                let days = Settings::load(&app.db).await?.history_retention_days;
                if let Some(days) = u64::try_from(days).ok().filter(|days| *days > 0) {
                    history::forget_older(&app.db, days).await?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub last: Option<Moment>,
    pub took: Option<Duration>,
    pub next: Option<Moment>,
    pub is_running: bool,
    pub problem: Option<String>,
}

pub struct Jobs {
    states: Mutex<[State; ALL.len()]>,
    bells: [Notify; ALL.len()],
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            states: Mutex::default(),
            bells: std::array::from_fn(|_| Notify::new()),
        }
    }
}

fn place(job: Job) -> usize {
    ALL.iter().position(|known| *known == job).unwrap_or(0)
}

impl Jobs {
    pub fn state(&self, job: Job) -> State {
        self.states.lock().unwrap()[place(job)].clone()
    }

    fn change(&self, job: Job, change: impl FnOnce(&mut State)) {
        change(&mut self.states.lock().unwrap()[place(job)]);
    }

    /// Starts it now instead of at its time.
    pub fn ring(&self, job: Job) {
        self.bells[place(job)].notify_one();
    }
}

async fn turn(app: Shared, job: Job) {
    let mut wait = job.first();
    loop {
        app.jobs
            .change(job, |state| state.next = Some(Moment::now() + wait));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = app.jobs.bells[place(job)].notified() => {}
            () = app.imports.notified(), if job == Job::Import => {}
            () = app.cleanups.notified(), if job == Job::Cleanup => {}
        }
        app.jobs.change(job, |state| state.is_running = true);
        let started = Instant::now();
        let own = app.clone();
        // One that breaks does not take the others with it.
        let problem = match tokio::spawn(async move { job.run(&own).await }).await {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error.message().to_owned()),
            Err(_) => Some(
                "It stopped because of a mistake in Listenarr. The log has the details.".to_owned(),
            ),
        };
        if let Some(problem) = &problem {
            tracing::error!("\"{}\" did not work: {problem}", job.name());
        }
        app.jobs.change(job, |state| {
            *state = State {
                last: Some(Moment::now()),
                took: Some(started.elapsed()),
                next: None,
                is_running: false,
                problem,
            };
        });
        wait = job.every(&app).await;
    }
}

pub fn start(app: &Shared) {
    for job in ALL {
        tokio::spawn(turn(app.clone(), job));
    }
}
