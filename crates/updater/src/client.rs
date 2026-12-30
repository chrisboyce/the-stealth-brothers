//! Fetching: the background thread, the download and the decision to update.

use crate::install::{fresh_work_dir, install_archive};
use crate::{Error, MANIFEST_NAME, Manifest, Result, SIGNATURE_NAME, err, hex};
use ed25519_dalek::VerifyingKey;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tsb_launcher::Install;

/// Far larger than any manifest; stops a bad server filling memory.
const MAX_SMALL_FILE: usize = 64 * 1024;

const CHECK_AGAIN: Duration = Duration::from_secs(30 * 60);
const FIRST_RETRY: Duration = Duration::from_secs(30);
const MAX_RETRY: Duration = Duration::from_secs(10 * 60);

pub struct Config {
    /// Where `manifest.json`, its signature and the archive are.
    pub base_url: String,
    pub key: VerifyingKey,
    pub install: Install,
    /// Build number of the running game.
    pub running: u32,
    pub connect_timeout: Duration,
    /// Give up when nothing arrives for this long. There is no limit on the
    /// whole download, because a slow one is still fine.
    pub stall_timeout: Duration,
}

impl Config {
    pub fn new(
        base_url: impl Into<String>,
        key: VerifyingKey,
        install: Install,
        running: u32,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            key,
            install,
            running,
            connect_timeout: Duration::from_secs(15),
            stall_timeout: Duration::from_secs(30),
        }
    }
}

/// What the updater is doing, for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Checking,
    UpToDate,
    Downloading { build: u32, percent: u8 },
    Ready { build: u32 },
    Failed { reason: String },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// Installed, and starts on the next launch.
    Ready {
        build: u32,
    },
}

/// The updater running in the background.
pub struct Updater {
    status: Arc<Mutex<Status>>,
}

impl Updater {
    pub fn spawn(config: Config) -> std::io::Result<Self> {
        let status = Arc::new(Mutex::new(Status::Checking));
        let shared = status.clone();
        std::thread::Builder::new()
            .name("updater".into())
            .spawn(move || {
                let set = |s| *shared.lock().unwrap_or_else(|e| e.into_inner()) = s;
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(rt) => rt.block_on(run(&config, set)),
                    Err(e) => set(Status::Failed {
                        reason: format!("cannot start the updater: {e}"),
                    }),
                }
            })?;
        Ok(Self { status })
    }

    pub fn status(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// Check now and then for as long as the game runs.
async fn run(config: &Config, set: impl Fn(Status)) {
    let mut retry = FIRST_RETRY;
    let mut ready = None;
    loop {
        let result = check_and_install(config, |build, percent| {
            set(Status::Downloading { build, percent });
        })
        .await;
        let wait = match result {
            Ok(outcome) => {
                if let Outcome::Ready { build } = outcome {
                    ready = Some(build);
                }
                retry = FIRST_RETRY;
                set(ready.map_or(Status::UpToDate, |build| Status::Ready { build }));
                CHECK_AGAIN
            }
            Err(e) => {
                // An update that is already installed stays on offer.
                set(match ready {
                    Some(build) => Status::Ready { build },
                    None => Status::Failed { reason: e.0 },
                });
                let wait = retry;
                retry = (retry * 2).min(MAX_RETRY);
                wait
            }
        };
        tokio::time::sleep(wait).await;
    }
}

/// One complete check. `progress` gets the build number and percent done.
pub async fn check_and_install(
    config: &Config,
    mut progress: impl FnMut(u32, u8),
) -> Result<Outcome> {
    install_tls_provider();
    let client = reqwest::Client::builder()
        .user_agent("tsb-updater")
        .connect_timeout(config.connect_timeout)
        .read_timeout(config.stall_timeout)
        .build()
        .map_err(net)?;
    let url = |name: &str| format!("{}/{name}", config.base_url.trim_end_matches('/'));

    let bytes = fetch_small(&client, &url(MANIFEST_NAME)).await?;
    let signature = fetch_small(&client, &url(SIGNATURE_NAME)).await?;
    let manifest = Manifest::verify(&bytes, &String::from_utf8_lossy(&signature), &config.key)?;

    let build = manifest.build;
    let name = build.to_string();
    let installed = config.install.link("current");
    if build > config.running && installed.as_deref() == Some(name.as_str()) {
        return Ok(Outcome::Ready { build });
    }
    let newest = installed
        .and_then(|b| b.parse().ok())
        .unwrap_or(0)
        .max(config.running);
    if build <= newest || config.install.load_state().bad.contains(&name) {
        return Ok(Outcome::UpToDate);
    }

    progress(build, 0);
    let archive = fresh_work_dir(&config.install)?.join("archive.part");
    download(
        &client,
        &url(&manifest.archive),
        &manifest,
        &archive,
        |percent| {
            progress(build, percent);
        },
    )
    .await?;
    install_archive(
        &config.install,
        &archive,
        &name,
        &config.running.to_string(),
    )?;
    Ok(Outcome::Ready { build })
}

#[expect(
    deprecated,
    reason = "deprecated for lacking post-quantum key exchange, which public, signed files do not need"
)]
fn install_tls_provider() {
    // Fails if a provider is already set, which is just as good.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn net(e: reqwest::Error) -> Error {
    // The top-level message hides the cause ("error sending request").
    let mut msg = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(s) = source {
        msg += &format!(": {s}");
        source = s.source();
    }
    Error(msg)
}

async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response> {
    client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)
}

async fn fetch_small(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let mut response = get(client, url).await?;
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(net)? {
        out.extend_from_slice(&chunk);
        if out.len() > MAX_SMALL_FILE {
            return err(format!("{url} is too large"));
        }
    }
    Ok(out)
}

/// Download the archive and check its size and hash.
async fn download(
    client: &reqwest::Client,
    url: &str,
    manifest: &Manifest,
    dest: &Path,
    mut progress: impl FnMut(u8),
) -> Result<()> {
    let mut response = get(client, url).await?;
    let mut file = BufWriter::new(File::create(dest)?);
    let mut hash = Sha256::new();
    let mut done = 0u64;
    let mut shown = 0;
    while let Some(chunk) = response.chunk().await.map_err(net)? {
        done += chunk.len() as u64;
        if done > manifest.size {
            return err("the archive is larger than the manifest says");
        }
        hash.update(&chunk);
        file.write_all(&chunk)?;
        let percent = (done * 100 / manifest.size) as u8;
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    if done != manifest.size {
        return err(format!(
            "the archive is incomplete ({done} of {} bytes)",
            manifest.size
        ));
    }
    if hex::encode(&hash.finalize()) != manifest.sha256 {
        return err("the archive does not match its hash");
    }
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}
