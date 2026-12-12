use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, bail};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

use crate::storage::UpdateChannel;

const API_BASE: &str = "https://api.github.com/repos/abdullah-binmadhi/sportui/releases";
const RELEASE_ASSET_ORIGIN: &str =
    "https://github.com/abdullah-binmadhi/sportui/releases/download/";
const MAX_UPDATE_BYTES: usize = 100 * 1024 * 1024;
const OWNERSHIP_MARKER: &str = ".sportui-installed";
const PENDING_MARKER: &str = ".sportui-update-pending.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub version: String,
    pub channel: UpdateChannel,
    pub commit: Option<String>,
    pub notes: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpdateCheckResult {
    pub generation: u64,
    pub channel: UpdateChannel,
    pub checked_at: chrono::DateTime<chrono::Utc>,
    pub result: Result<Option<AvailableUpdate>, String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
    #[serde(default)]
    body: Option<String>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct RollingMetadata {
    commit: String,
    version: String,
    channel: String,
    target: String,
    build_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallState {
    Downloading,
    Verification,
    RestartRequired,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub enum InstallEvent {
    State(InstallState),
    Progress {
        received: usize,
        total: Option<usize>,
    },
    Ready(InstallPlan),
}

#[derive(Clone, Debug)]
pub struct InstallPlan {
    pub executable: PathBuf,
    pub staged: PathBuf,
    pub version: String,
    pub commit: Option<String>,
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct PendingUpdate {
    version: String,
    commit: Option<String>,
    notes: Option<String>,
    backup: String,
}

pub fn current_target() -> String {
    option_env!("SPORTUI_TARGET")
        .map(str::to_owned)
        .unwrap_or_else(|| match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => "x86_64-unknown-linux-gnu".to_owned(),
            ("macos", "aarch64") => "aarch64-apple-darwin".to_owned(),
            ("windows", "x86_64") => "x86_64-pc-windows-msvc".to_owned(),
            (os, arch) => format!("{arch}-{os}"),
        })
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn current_channel() -> &'static str {
    option_env!("SPORTUI_BUILD_CHANNEL").unwrap_or("source")
}

pub fn current_commit() -> Option<&'static str> {
    option_env!("SPORTUI_COMMIT_SHA")
}

pub fn current_build_date() -> Option<&'static str> {
    option_env!("SPORTUI_BUILD_DATE")
}

fn metadata_asset_name(target: &str) -> Option<&'static str> {
    match target {
        "x86_64-unknown-linux-gnu" => Some("sportui-linux-x86_64.metadata.json"),
        "aarch64-apple-darwin" => Some("sportui-macos-aarch64.metadata.json"),
        "x86_64-pc-windows-msvc" => Some("sportui-windows-x86_64.exe.metadata.json"),
        _ => None,
    }
}

pub fn start_check(
    generation: u64,
    channel: UpdateChannel,
    current_version: String,
    current_commit: Option<String>,
    current_build_date: Option<String>,
    target: String,
    updates: mpsc::Sender<UpdateCheckResult>,
) {
    tokio::spawn(async move {
        let result = check(
            channel,
            &current_version,
            current_commit.as_deref(),
            current_build_date.as_deref(),
            &target,
        )
        .await
        .map_err(|error| format!("{error:#}"));
        let _ = updates
            .send(UpdateCheckResult {
                generation,
                channel,
                checked_at: chrono::Utc::now(),
                result,
            })
            .await;
    });
}

async fn check(
    channel: UpdateChannel,
    installed_version: &str,
    installed_commit: Option<&str>,
    installed_build_date: Option<&str>,
    target: &str,
) -> anyhow::Result<Option<AvailableUpdate>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("SportUI/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .context("creating release-check client")?;
    let endpoint = match channel {
        UpdateChannel::Stable => format!("{API_BASE}/latest"),
        UpdateChannel::Rolling => format!("{API_BASE}/tags/rolling"),
    };
    let release = client
        .get(endpoint)
        .send()
        .await
        .context("requesting the selected SportUI release channel")?
        .error_for_status()
        .context("GitHub Releases returned an error")?
        .json::<Release>()
        .await
        .context("decoding the SportUI release response")?;

    if release.draft {
        bail!("the selected release is still a draft");
    }

    match channel {
        UpdateChannel::Stable => {
            if release.prerelease {
                bail!("the stable release endpoint returned a prerelease");
            }
            let newer = stable_is_newer(&release.tag_name, installed_version)
                .context("release or installed version is not vMAJOR.MINOR.PATCH")?;
            if newer {
                Ok(Some(AvailableUpdate {
                    version: release.tag_name.trim_start_matches('v').to_owned(),
                    channel,
                    commit: None,
                    notes: release.body,
                }))
            } else {
                Ok(None)
            }
        }
        UpdateChannel::Rolling => {
            if release.tag_name != "rolling" {
                bail!("rolling release response has an unexpected tag");
            }
            if !release.prerelease {
                bail!("the rolling release is not marked as a prerelease");
            }
            let asset_name = metadata_asset_name(target).with_context(|| {
                format!("no rolling release metadata asset is defined for {target}")
            })?;
            let asset = release
                .assets
                .iter()
                .find(|asset| asset.name == asset_name)
                .with_context(|| format!("rolling release is missing {asset_name}"))?;
            if !asset.browser_download_url.starts_with(RELEASE_ASSET_ORIGIN) {
                bail!("release metadata is not hosted by the official SportUI release origin");
            }
            let metadata = client
                .get(&asset.browser_download_url)
                .send()
                .await
                .context("downloading rolling release metadata")?
                .error_for_status()
                .context("rolling release metadata request failed")?
                .json::<RollingMetadata>()
                .await
                .context("decoding rolling release metadata")?;
            if metadata.channel != "rolling" || metadata.target != target {
                bail!("rolling release metadata does not match this channel and platform");
            }
            if version_tuple(&metadata.version).is_none() {
                bail!("rolling release metadata has an invalid package version");
            }
            let installed_commit = installed_commit
                .filter(|commit| !commit.is_empty() && *commit != "unknown commit")
                .context("this build has no commit metadata; update it manually")?;
            if metadata.commit.is_empty() || metadata.commit == "unknown" {
                bail!("rolling release metadata has no commit SHA");
            }
            if metadata.commit.eq_ignore_ascii_case(installed_commit) {
                Ok(None)
            } else {
                let installed_build_date = installed_build_date
                    .context("this build has no timestamp metadata; update it manually")?;
                if rolling_is_newer(&metadata.build_date, installed_build_date)? {
                    Ok(Some(AvailableUpdate {
                        version: metadata.version,
                        channel,
                        commit: Some(metadata.commit),
                        notes: release.body,
                    }))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

fn stable_version(tag: &str) -> Option<(u64, u64, u64)> {
    version_tuple(tag.strip_prefix('v')?)
}

fn stable_is_newer(tag: &str, installed: &str) -> Option<bool> {
    Some(stable_version(tag)? > version_tuple(installed)?)
}

fn rolling_is_newer(latest: &str, installed: &str) -> anyhow::Result<bool> {
    let latest = chrono::DateTime::parse_from_rfc3339(latest)
        .context("rolling release metadata has no valid build timestamp")?;
    let installed = chrono::DateTime::parse_from_rfc3339(installed)
        .context("installed build timestamp is invalid")?;
    Ok(latest > installed)
}

fn version_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let major = version_component(parts.next()?)?;
    let minor = version_component(parts.next()?)?;
    let patch = version_component(parts.next()?)?;
    parts.next().is_none().then_some((major, minor, patch))
}

fn version_component(component: &str) -> Option<u64> {
    if component.len() > 1 && component.starts_with('0') {
        return None;
    }
    component.parse().ok()
}

pub fn start_install(
    update: AvailableUpdate,
    target: String,
    events: mpsc::UnboundedSender<InstallEvent>,
) -> oneshot::Sender<()> {
    let (cancel, mut cancelled) = oneshot::channel();
    tokio::spawn(async move {
        let _ = events.send(InstallEvent::State(InstallState::Downloading));
        let result = download_and_stage(update, &target, &events, &mut cancelled).await;
        match result {
            Ok(plan) => {
                let _ = events.send(InstallEvent::State(InstallState::RestartRequired));
                let _ = events.send(InstallEvent::Ready(plan));
            }
            Err(error) if error.to_string() == "update cancelled" => {
                let _ = events.send(InstallEvent::State(InstallState::Cancelled));
            }
            Err(error) => {
                let _ = events.send(InstallEvent::State(InstallState::Failed(format!(
                    "{error:#}"
                ))));
            }
        }
    });
    cancel
}

async fn download_and_stage(
    update: AvailableUpdate,
    target: &str,
    events: &mpsc::UnboundedSender<InstallEvent>,
    cancelled: &mut oneshot::Receiver<()>,
) -> anyhow::Result<InstallPlan> {
    let executable = owned_install_path(target)?;
    let target_asset = executable
        .file_name()
        .and_then(|value| value.to_str())
        .context("installed executable has an unknown asset name")?;
    let tag = match update.channel {
        UpdateChannel::Stable => format!("v{}", update.version),
        UpdateChannel::Rolling => "rolling".to_owned(),
    };
    if update.channel == UpdateChannel::Stable && stable_version(&tag).is_none() {
        bail!("refusing an invalid stable release tag");
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("SportUI/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .build()
        .context("creating update download client")?;
    let endpoint = match update.channel {
        UpdateChannel::Stable => format!("{API_BASE}/latest"),
        UpdateChannel::Rolling => format!("{API_BASE}/tags/rolling"),
    };
    let release = tokio::select! {
        _ = &mut *cancelled => bail!("update cancelled"),
        response = client.get(endpoint).send() => response
            .context("requesting the selected SportUI release")?
            .error_for_status()
            .context("GitHub Releases returned an error")?
            .json::<Release>()
            .await
            .context("decoding the selected SportUI release")?,
    };
    if release.draft || release.tag_name != tag {
        bail!("the selected release is unavailable or has an unexpected tag");
    }
    match update.channel {
        UpdateChannel::Stable if release.prerelease => {
            bail!("refusing to install a prerelease as stable")
        }
        UpdateChannel::Rolling if !release.prerelease => {
            bail!("refusing to install a non-prerelease as rolling")
        }
        _ => {}
    }

    let metadata_name = metadata_asset_name(target)
        .with_context(|| format!("no official release asset is defined for {target}"))?;
    let metadata_url = expected_asset_url(&tag, metadata_name);
    let metadata_asset = unique_asset(&release, metadata_name)?;
    verify_release_asset_url(metadata_asset, &metadata_url)?;
    let metadata = tokio::select! {
        _ = &mut *cancelled => bail!("update cancelled"),
        response = client.get(&metadata_url).send() => response
            .context("downloading release metadata")?
            .error_for_status()
            .context("release metadata request failed")?
            .json::<RollingMetadata>()
            .await
            .context("decoding release metadata")?,
    };
    if metadata.channel != update.channel.label().to_lowercase()
        || metadata.target != target
        || metadata.version != update.version
        || update
            .commit
            .as_deref()
            .is_some_and(|commit| !metadata.commit.eq_ignore_ascii_case(commit))
    {
        bail!("release metadata does not match the selected version, channel, and platform");
    }

    let binary_url = expected_asset_url(&tag, target_asset);
    verify_release_asset_url(unique_asset(&release, target_asset)?, &binary_url)?;
    let checksum_url = expected_asset_url(&tag, "SHA256SUMS.txt");
    verify_release_asset_url(unique_asset(&release, "SHA256SUMS.txt")?, &checksum_url)?;
    let checksum_bytes = tokio::select! {
        _ = &mut *cancelled => bail!("update cancelled"),
        response = client.get(checksum_url).send() => response
            .context("downloading checksum manifest")?
            .error_for_status()
            .context("checksum manifest request failed")?
            .bytes()
            .await
            .context("reading checksum manifest")?,
    };
    if checksum_bytes.len() > 1024 * 1024 {
        bail!("checksum manifest is unexpectedly large");
    }
    let expected_hash = checksum_for_asset(&checksum_bytes, target_asset)?;

    let response = tokio::select! {
        _ = &mut *cancelled => bail!("update cancelled"),
        response = client.get(binary_url).send() => response
            .context("downloading the selected binary")?
            .error_for_status()
            .context("binary download request failed")?,
    };
    let total = response
        .content_length()
        .and_then(|value| usize::try_from(value).ok());
    if total.is_some_and(|size| size > MAX_UPDATE_BYTES) {
        bail!("release asset exceeds the maximum supported size");
    }
    let directory = executable
        .parent()
        .context("installed executable has no parent directory")?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let staged = directory.join(format!(".sportui-update-{}-{nonce}", std::process::id()));
    let mut output =
        create_staging_file(&staged).context("creating a same-directory update staging file")?;
    let mut stream = response.bytes_stream();
    let mut received = 0usize;
    let mut hasher = Sha256::new();
    let download_result: anyhow::Result<()> = async {
        while let Some(chunk) = tokio::select! {
            _ = &mut *cancelled => bail!("update cancelled"),
            chunk = stream.next() => chunk,
        } {
            let chunk = chunk.context("downloading release asset")?;
            received = received
                .checked_add(chunk.len())
                .context("release asset size overflow")?;
            if received > MAX_UPDATE_BYTES || total.is_some_and(|size| received > size) {
                bail!("release asset exceeded its declared or maximum size");
            }
            hasher.update(&chunk);
            output
                .write_all(&chunk)
                .context("writing update staging file")?;
            let _ = events.send(InstallEvent::Progress { received, total });
        }
        output.sync_all().context("flushing update staging file")?;
        Ok(())
    }
    .await;
    if let Err(error) = download_result {
        drop(output);
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    drop(output);
    if matches!(cancelled.try_recv(), Ok(())) {
        let _ = fs::remove_file(&staged);
        bail!("update cancelled");
    }
    if let Err(error) = verify_download_length(total, received) {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }

    let _ = events.send(InstallEvent::State(InstallState::Verification));
    let actual_hash = hex_digest(hasher.finalize().as_slice());
    if let Err(error) = verify_digest(&expected_hash, &actual_hash) {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    let validation = (|| -> anyhow::Result<()> {
        let bytes = fs::read(&staged).context("reading verified staged executable")?;
        validate_executable(&bytes, target)?;
        set_executable_permissions(&staged)?;
        Ok(())
    })();
    if let Err(error) = validation {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    if matches!(cancelled.try_recv(), Ok(())) {
        let _ = fs::remove_file(&staged);
        bail!("update cancelled");
    }

    Ok(InstallPlan {
        executable,
        staged,
        version: update.version,
        commit: update.commit,
        notes: update.notes,
    })
}

fn expected_asset_url(tag: &str, name: &str) -> String {
    format!("{RELEASE_ASSET_ORIGIN}{tag}/{name}")
}

fn unique_asset<'a>(release: &'a Release, name: &str) -> anyhow::Result<&'a ReleaseAsset> {
    let mut matching = release.assets.iter().filter(|asset| asset.name == name);
    let asset = matching
        .next()
        .with_context(|| format!("release is missing the exact {name} asset"))?;
    if matching.next().is_some() {
        bail!("release contains duplicate {name} assets");
    }
    Ok(asset)
}

fn verify_release_asset_url(asset: &ReleaseAsset, expected: &str) -> anyhow::Result<()> {
    if asset.browser_download_url != expected {
        bail!("release asset is not hosted at the exact official SportUI URL");
    }
    Ok(())
}

fn checksum_for_asset(manifest: &[u8], asset: &str) -> anyhow::Result<String> {
    let manifest = std::str::from_utf8(manifest).context("checksum manifest is not UTF-8")?;
    let mut found = None;
    for line in manifest.lines() {
        let mut columns = line.split_whitespace();
        let Some(hash) = columns.next() else {
            continue;
        };
        let Some(name) = columns.next() else {
            continue;
        };
        if name.trim_start_matches('*') == asset {
            if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                bail!("checksum manifest contains an invalid digest for {asset}");
            }
            if found.replace(hash.to_ascii_lowercase()).is_some() {
                bail!("checksum manifest contains duplicate entries for {asset}");
            }
        }
    }
    found.with_context(|| format!("checksum manifest has no exact {asset} entry"))
}

fn verify_download_length(total: Option<usize>, received: usize) -> anyhow::Result<()> {
    if total.is_some_and(|size| size != received) {
        bail!("release asset was truncated");
    }
    Ok(())
}

fn verify_digest(expected: &str, actual: &str) -> anyhow::Result<()> {
    if !expected.eq_ignore_ascii_case(actual) {
        bail!("SHA-256 verification failed; installed binary was not changed");
    }
    Ok(())
}

fn create_staging_file(path: &Path) -> anyhow::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .context("staging directory is not writable")
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn validate_executable(bytes: &[u8], target: &str) -> anyhow::Result<()> {
    let valid = match target {
        "x86_64-unknown-linux-gnu" => {
            bytes.len() > 20
                && bytes.starts_with(b"\x7fELF")
                && bytes[4] == 2
                && bytes[5] == 1
                && u16::from_le_bytes([bytes[18], bytes[19]]) == 62
        }
        "aarch64-apple-darwin" => {
            bytes.len() > 8
                && bytes.starts_with(b"\xcf\xfa\xed\xfe")
                && u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) == 0x0100000c
        }
        "x86_64-pc-windows-msvc" => {
            if bytes.len() < 64 || !bytes.starts_with(b"MZ") {
                false
            } else {
                let offset =
                    u32::from_le_bytes([bytes[60], bytes[61], bytes[62], bytes[63]]) as usize;
                bytes
                    .get(offset..offset.saturating_add(6))
                    .is_some_and(|header| {
                        header.starts_with(b"PE\0\0") && header[4..6] == [0x64, 0x86]
                    })
            }
        }
        _ => bail!("automatic update is not supported for target {target}"),
    };
    if !valid {
        bail!("downloaded asset has the wrong executable format or architecture");
    }
    Ok(())
}

fn set_executable_permissions(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .context("setting executable permissions on verified update")?;
    }
    Ok(())
}

pub fn owned_install_path(target: &str) -> anyhow::Result<PathBuf> {
    if current_channel() == "source" {
        bail!("source builds must be updated using their original build or package manager");
    }
    let asset = match target {
        "x86_64-unknown-linux-gnu" => "sportui-linux-x86_64",
        "aarch64-apple-darwin" => "sportui-macos-aarch64",
        "x86_64-pc-windows-msvc" => "sportui-windows-x86_64.exe",
        _ => bail!("automatic updates are supported only for official installer targets"),
    };
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not configured")?)
            .join("Programs")
            .join("SportUI")
    } else {
        PathBuf::from(std::env::var_os("HOME").context("HOME is not configured")?)
            .join(".local")
            .join("opt")
            .join("sportui")
    };
    let expected = base.join(asset);
    if fs::symlink_metadata(&expected)
        .map(|metadata| !metadata.is_file() || metadata.file_type().is_symlink())
        .unwrap_or(true)
    {
        bail!("installed executable is missing or is not a regular file");
    }
    if let Some(parent) = base.parent()
        && fs::symlink_metadata(parent)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
    {
        bail!("SportUI install parent is missing or unsafe");
    }
    let running = std::env::current_exe().context("locating the running executable")?;
    let expected_canonical = expected
        .canonicalize()
        .context("this executable is not at the SportUI installer location")?;
    let running_canonical = running
        .canonicalize()
        .context("canonicalizing the running executable")?;
    if expected_canonical != running_canonical {
        bail!("updates are unavailable for source or package-manager installations");
    }
    let marker = base.join(OWNERSHIP_MARKER);
    if fs::symlink_metadata(&base)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(true)
        || fs::symlink_metadata(&marker)
            .map(|metadata| !metadata.is_file() || metadata.file_type().is_symlink())
            .unwrap_or(true)
    {
        bail!("SportUI ownership marker is missing or unsafe; install updates manually");
    }
    if cfg!(windows) {
        let marker_text = fs::read_to_string(marker).context("reading SportUI ownership marker")?;
        if marker_text != "sportui-installer-v1" {
            bail!("SportUI ownership marker is invalid; install updates manually");
        }
    } else {
        let marker_text = fs::read_to_string(marker).context("reading SportUI ownership marker")?;
        if marker_text.trim() != "rolling" && stable_version(marker_text.trim()).is_none() {
            bail!("SportUI ownership marker is invalid; install updates manually");
        }
    }
    Ok(expected_canonical)
}

pub fn restart_with_update(plan: &InstallPlan) -> anyhow::Result<()> {
    let executable = owned_install_path(&current_target())?;
    if executable != plan.executable || plan.staged.parent() != executable.parent() {
        bail!("staged update no longer matches this installer-owned executable");
    }
    let directory = executable
        .parent()
        .context("install directory is missing")?;
    let backup_name = if cfg!(windows) {
        ".sportui-rollback.exe"
    } else {
        ".sportui-rollback"
    };
    let backup = directory.join(backup_name);
    let pending = directory.join(PENDING_MARKER);
    for path in [&executable, &plan.staged, &backup, &pending] {
        if path.to_str().is_none() {
            bail!("update paths containing non-Unicode characters are unsupported");
        }
    }
    if backup.exists() || pending.exists() {
        bail!("another update or rollback is already pending");
    }

    let receipt = PendingUpdate {
        version: plan.version.clone(),
        commit: plan.commit.clone(),
        notes: plan.notes.clone(),
        backup: backup_name.to_owned(),
    };
    let result = (|| -> anyhow::Result<()> {
        let mut receipt_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pending)
            .context("creating post-update rollback receipt")?;
        receipt_file
            .write_all(&serde_json::to_vec(&receipt).context("encoding update receipt")?)
            .context("writing update receipt")?;
        receipt_file.sync_all().context("flushing update receipt")?;

        #[cfg(unix)]
        {
            let permissions = fs::metadata(&executable)
                .context("reading current executable permissions")?
                .permissions();
            fs::copy(&executable, &backup).context("creating rollback copy")?;
            fs::set_permissions(&backup, permissions)
                .context("preserving rollback executable permissions")?;
            let helper = directory.join(format!(".sportui-restart-{}.sh", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&helper)
                .context("creating update restart helper")?;
            let script = unix_restart_script(
                std::process::id(),
                &plan.staged,
                &executable,
                &backup,
                &pending,
                30,
            );
            file.write_all(script.as_bytes())
                .context("writing update restart helper")?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o700))
                .context("making update restart helper executable")?;
            std::process::Command::new("/bin/sh")
                .arg(&helper)
                .spawn()
                .context("starting update restart helper")?;
        }
        #[cfg(windows)]
        {
            let helper = directory.join(format!(".sportui-restart-{}.ps1", std::process::id()));
            let script = windows_restart_script(&plan.staged, &executable, &backup, &pending);
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&helper)
                .and_then(|mut file| file.write_all(script.as_bytes()))
                .context("writing Windows update helper")?;
            let system_root = PathBuf::from(
                std::env::var_os("SystemRoot").context("SystemRoot is not configured")?,
            );
            std::process::Command::new(
                system_root
                    .join("System32")
                    .join("WindowsPowerShell")
                    .join("v1.0")
                    .join("powershell.exe"),
            )
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&helper)
            .spawn()
            .context("starting Windows update helper")?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(pending);
        let _ = fs::remove_file(backup);
        let _ = fs::remove_file(&plan.staged);
    }
    result
}

#[cfg(unix)]
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

#[cfg(unix)]
fn unix_restart_script(
    pid: u32,
    staged: &Path,
    executable: &Path,
    backup: &Path,
    pending: &Path,
    first_launch_seconds: u8,
) -> String {
    format!(
        "#!/bin/sh\nset -eu\nhelper=$0\ntrap 'rm -f \"$helper\"' EXIT\nwhile kill -0 {pid} 2>/dev/null; do sleep 0.2; done\nif ! mv -f {staged} {executable}; then rm -f {staged} {backup} {pending}; exit 1; fi\n{executable} &\nchild=$!\nelapsed=0\nwhile [ -f {pending} ] && kill -0 \"$child\" 2>/dev/null && [ \"$elapsed\" -lt {first_launch_seconds} ]; do sleep 1; elapsed=$((elapsed + 1)); done\nif [ ! -f {pending} ]; then exit 0; fi\nif kill -0 \"$child\" 2>/dev/null; then kill \"$child\" || true; wait \"$child\" 2>/dev/null || true; fi\nif [ -f {backup} ]; then mv -f {backup} {executable}; fi\nrm -f {pending}\n",
        staged = shell_quote(staged),
        executable = shell_quote(executable),
        backup = shell_quote(backup),
        pending = shell_quote(pending),
    )
}

#[cfg(any(windows, test))]
fn windows_restart_script(
    staged: &Path,
    executable: &Path,
    backup: &Path,
    pending: &Path,
) -> String {
    fn quote(path: &Path) -> String {
        format!("'{}'", path.to_string_lossy().replace('\'', "''"))
    }
    format!(
        "$ErrorActionPreference='Stop'\n$helper=$MyInvocation.MyCommand.Path\n$exe={}\nwhile (@(Get-Process | Where-Object {{ try {{ $_.Path -eq $exe }} catch {{ $false }} }}).Count -gt 0) {{ Start-Sleep -Milliseconds 200 }}\ntry {{ [IO.File]::Replace({}, $exe, {}, $true) }} catch {{ if (Test-Path {}) {{ [IO.File]::Replace({}, $exe, $null, $true) }}; Remove-Item -Force {} -ErrorAction SilentlyContinue; Remove-Item -Force {} -ErrorAction SilentlyContinue; Remove-Item -Force $helper -ErrorAction SilentlyContinue; exit 1 }}\n$child=Start-Process -FilePath $exe -PassThru\nfor ($i=0; $i -lt 30 -and (Test-Path {}); $i++) {{ Start-Sleep -Seconds 1; $child.Refresh(); if ($child.HasExited) {{ break }} }}\nif (Test-Path {}) {{ $child.Refresh(); if (-not $child.HasExited) {{ Stop-Process -Id $child.Id -Force }}; if (Test-Path {}) {{ [IO.File]::Replace({}, $exe, $null, $true) }}; Remove-Item -Force {} -ErrorAction SilentlyContinue }}\nRemove-Item -Force $helper -ErrorAction SilentlyContinue\n",
        quote(executable),
        quote(staged),
        quote(backup),
        quote(backup),
        quote(backup),
        quote(pending),
        quote(staged),
        quote(pending),
        quote(pending),
        quote(backup),
        quote(backup),
        quote(pending)
    )
}

pub fn acknowledge_pending_update() -> Option<Option<String>> {
    let target = current_target();
    let executable = owned_install_path(&target).ok()?;
    let directory = executable.parent()?;
    let pending = directory.join(PENDING_MARKER);
    let receipt: PendingUpdate = serde_json::from_slice(&fs::read(&pending).ok()?).ok()?;
    let installed_matches = pending_update_matches(&receipt, current_version(), current_commit());
    if !installed_matches {
        return None;
    }
    let backup = directory.join(receipt.backup);
    let _ = fs::remove_file(backup);
    let _ = fs::remove_file(pending);
    Some(receipt.notes)
}

fn pending_update_matches(receipt: &PendingUpdate, version: &str, commit: Option<&str>) -> bool {
    receipt.version == version
        && receipt.commit.as_deref().is_none_or(|expected| {
            commit.is_some_and(|running| running.eq_ignore_ascii_case(expected))
        })
}

#[cfg(test)]
mod tests {
    use super::{
        PendingUpdate, checksum_for_asset, expected_asset_url, metadata_asset_name,
        pending_update_matches, rolling_is_newer, stable_is_newer, stable_version,
        validate_executable, verify_digest, verify_download_length, version_tuple,
    };

    #[test]
    fn compares_only_plain_three_part_release_versions() {
        assert_eq!(stable_version("v2.10.3"), Some((2, 10, 3)));
        assert!(stable_version("2.1.0").is_none());
        assert!(version_tuple("2.1.0-rc.1").is_none());
        assert!(version_tuple("2.1").is_none());
        assert!(version_tuple("2.1.0.4").is_none());
        assert!(version_tuple("02.1.0").is_none());
    }

    #[test]
    fn stable_discovery_only_reports_strictly_newer_versions() {
        assert_eq!(stable_is_newer("v1.0.1", "1.0.0"), Some(true));
        assert_eq!(stable_is_newer("v1.0.0", "1.0.0"), Some(false));
        assert_eq!(stable_is_newer("v0.9.9", "1.0.0"), Some(false));
        assert_eq!(stable_is_newer("v1.0.0-rc.1", "1.0.0"), None);
    }

    #[test]
    fn rolling_discovery_handles_newer_equal_and_older_builds() {
        let installed = "2026-01-01T10:00:00Z";
        assert!(rolling_is_newer("2026-01-01T10:00:01Z", installed).expect("newer"));
        assert!(!rolling_is_newer(installed, installed).expect("equal"));
        assert!(!rolling_is_newer("2025-12-31T23:59:59Z", installed).expect("older"));
        assert!(rolling_is_newer("missing", installed).is_err());
    }

    #[test]
    fn rolling_metadata_asset_names_match_all_release_artifacts() {
        assert_eq!(
            metadata_asset_name("x86_64-unknown-linux-gnu"),
            Some("sportui-linux-x86_64.metadata.json")
        );
        assert_eq!(
            metadata_asset_name("aarch64-apple-darwin"),
            Some("sportui-macos-aarch64.metadata.json")
        );
        assert_eq!(
            metadata_asset_name("x86_64-pc-windows-msvc"),
            Some("sportui-windows-x86_64.exe.metadata.json")
        );
        assert_eq!(metadata_asset_name("aarch64-unknown-linux-gnu"), None);
    }

    #[test]
    fn checksum_lookup_requires_one_exact_asset_entry() {
        let digest = "a".repeat(64);
        let manifest = format!("{digest}  sportui-linux-x86_64\n{digest}  SHA256SUMS.txt\n");
        assert_eq!(
            checksum_for_asset(manifest.as_bytes(), "sportui-linux-x86_64").expect("exact digest"),
            digest
        );
        assert!(checksum_for_asset(manifest.as_bytes(), "sportui-macos-aarch64").is_err());
        let duplicate = format!("{digest}  app\n{digest}  app\n");
        assert!(checksum_for_asset(duplicate.as_bytes(), "app").is_err());
        assert!(checksum_for_asset(b"not-a-digest  app\n", "app").is_err());
    }

    #[test]
    fn executable_validation_rejects_wrong_architecture_and_format() {
        let mut linux = vec![0; 21];
        linux[..4].copy_from_slice(b"\x7fELF");
        linux[4] = 2;
        linux[5] = 1;
        linux[18..20].copy_from_slice(&62u16.to_le_bytes());
        assert!(validate_executable(&linux, "x86_64-unknown-linux-gnu").is_ok());
        linux[18..20].copy_from_slice(&183u16.to_le_bytes());
        assert!(validate_executable(&linux, "x86_64-unknown-linux-gnu").is_err());
        assert!(validate_executable(b"not an executable", "x86_64-unknown-linux-gnu").is_err());

        let mut windows = vec![0; 70];
        windows[..2].copy_from_slice(b"MZ");
        windows[60..64].copy_from_slice(&64u32.to_le_bytes());
        windows[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        assert!(validate_executable(&windows, "x86_64-pc-windows-msvc").is_ok());
        assert!(validate_executable(&linux, "x86_64-pc-windows-msvc").is_err());
    }

    #[test]
    fn release_asset_url_is_bound_to_sportui_release_tag_and_asset() {
        assert_eq!(
            expected_asset_url("v1.2.3", "sportui-linux-x86_64"),
            "https://github.com/abdullah-binmadhi/sportui/releases/download/v1.2.3/sportui-linux-x86_64"
        );
        assert_eq!(
            expected_asset_url("rolling", "SHA256SUMS.txt"),
            "https://github.com/abdullah-binmadhi/sportui/releases/download/rolling/SHA256SUMS.txt"
        );
    }

    #[test]
    fn windows_helper_waits_for_exit_and_rolls_back_failed_first_launch() {
        let script = super::windows_restart_script(
            std::path::Path::new(r"C:\SportUI\staged.exe"),
            std::path::Path::new(r"C:\SportUI\sportui.exe"),
            std::path::Path::new(r"C:\SportUI\rollback.exe"),
            std::path::Path::new(r"C:\SportUI\pending.json"),
        );
        assert!(script.contains("[IO.File]::Replace"));
        assert!(script.contains("Get-Process"));
        assert!(script.contains("Stop-Process"));
        assert!(script.contains(r"C:\SportUI\pending.json"));
        assert!(script.contains(r"C:\SportUI\rollback.exe"));
    }

    #[test]
    fn interrupted_asset_download_is_rejected_as_truncated() {
        assert!(verify_download_length(Some(100), 99).is_err());
        assert!(verify_download_length(Some(100), 100).is_ok());
        assert!(verify_download_length(None, 100).is_ok());
    }

    #[test]
    fn binary_hash_must_match_the_release_manifest() {
        assert!(verify_digest(&"a".repeat(64), &"a".repeat(64)).is_ok());
        assert!(verify_digest(&"a".repeat(64), &"b".repeat(64)).is_err());
    }

    #[test]
    fn unwritable_or_missing_install_directory_fails_before_replacement() {
        let stage = std::path::PathBuf::from("Cargo.toml/sportui-stage");
        assert!(super::create_staging_file(&stage).is_err());
        assert!(!stage.exists());
    }

    #[test]
    fn pending_update_is_acknowledged_only_for_the_expected_build() {
        let receipt = PendingUpdate {
            version: "1.2.3".to_owned(),
            commit: Some("abcdef".to_owned()),
            notes: Some("release notes".to_owned()),
            backup: ".sportui-rollback".to_owned(),
        };
        assert!(pending_update_matches(&receipt, "1.2.3", Some("ABCDEF")));
        assert!(!pending_update_matches(&receipt, "1.2.2", Some("abcdef")));
        assert!(!pending_update_matches(&receipt, "1.2.3", None));
    }

    #[cfg(unix)]
    #[test]
    fn restart_helper_restores_previous_binary_when_first_launch_fails() {
        use std::{
            fs,
            os::unix::fs::PermissionsExt,
            process::{Command, Stdio},
        };

        let directory = tempfile::tempdir().expect("local helper test directory");
        let executable = directory.path().join("sportui");
        let staged = directory.path().join("staged");
        let backup = directory.path().join("rollback");
        let pending = directory.path().join("pending");
        fs::write(&executable, b"old executable").expect("old binary");
        fs::write(&backup, b"old executable").expect("rollback copy");
        fs::write(&pending, b"pending update").expect("pending receipt");
        fs::write(&staged, b"#!/bin/sh\nexit 1\n").expect("failing new binary");
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o700))
            .expect("executable staged file");

        let script =
            super::unix_restart_script(99_999_999, &staged, &executable, &backup, &pending, 1);
        let helper = directory.path().join("restart.sh");
        fs::write(&helper, script).expect("restart helper script");
        let status = Command::new("sh")
            .arg(&helper)
            .stderr(Stdio::null())
            .status()
            .expect("run update helper");

        assert!(status.success());
        assert_eq!(
            fs::read(&executable).expect("restored executable"),
            b"old executable"
        );
        assert!(!backup.exists());
        assert!(!pending.exists());
    }

    #[cfg(unix)]
    #[test]
    fn restart_helper_leaves_original_binary_when_atomic_rename_fails() {
        use std::{
            fs,
            process::{Command, Stdio},
        };

        let directory = tempfile::tempdir().expect("local helper test directory");
        let executable = directory.path().join("sportui");
        let staged = directory.path().join("missing-stage");
        let backup = directory.path().join("rollback");
        let pending = directory.path().join("pending");
        fs::write(&executable, b"old executable").expect("old binary");
        fs::write(&backup, b"rollback copy").expect("rollback copy");
        fs::write(&pending, b"pending update").expect("pending receipt");

        let script =
            super::unix_restart_script(99_999_999, &staged, &executable, &backup, &pending, 1);
        let helper = directory.path().join("restart.sh");
        fs::write(&helper, script).expect("restart helper script");
        let status = Command::new("sh")
            .arg(&helper)
            .stderr(Stdio::null())
            .status()
            .expect("run update helper");

        assert!(!status.success());
        assert_eq!(
            fs::read(&executable).expect("original remains"),
            b"old executable"
        );
        assert!(!backup.exists());
        assert!(!pending.exists());
    }
}
