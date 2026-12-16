//! Update from GitHub releases: find a newer release, download, verify, replace the binary.
//!
//! No egui here. The app runs the network calls on background threads.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Release asset with the Linux binary.
pub const ASSET_NAME: &str = "knitting-punch-cards-x86_64-linux";
/// Release asset with the SHA-256 checksum of the binary (`sha256sum` format).
pub const CHECKSUM_NAME: &str = "knitting-punch-cards-x86_64-linux.sha256";

/// GitHub API: the latest release (not drafts or pre-releases).
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/flauschke/toyota-ks858-punch-cards/releases/latest";

const USER_AGENT: &str = concat!("knitting-punch-cards/", env!("CARGO_PKG_VERSION"));
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The download has no total time limit (slow lines must finish); it stops only when the
/// connection cannot be made or no data arrives for this long.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest binary we accept (the binary is about 30 MB; ureq's default limit is 10 MB).
const MAX_BINARY: u64 = 200 * 1024 * 1024;

/// `true` in release builds made by the release workflow (`KPC_UPDATER=1` at build time).
pub fn enabled() -> bool {
    option_env!("KPC_UPDATER") == Some("1")
}

/// The fields of a GitHub release that the updater uses.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}

/// A newer release that has both assets.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: semver::Version,
    pub html_url: String,
    pub binary_url: String,
    pub checksum_url: String,
}

/// Reads the JSON of the GitHub "latest release" API.
pub fn parse_release(json: &str) -> Result<Release, String> {
    serde_json::from_str(json).map_err(|e| format!("unexpected release data: {e}"))
}

/// The update, if the release is newer than `current` and has the binary and its checksum.
pub fn find_update(release: &Release, current: &str) -> Option<Update> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let version = semver::Version::parse(tag).ok()?;
    let current = semver::Version::parse(current).ok()?;
    if version <= current {
        return None;
    }
    let url = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.url.clone())
    };
    Some(Update {
        version,
        html_url: release.html_url.clone(),
        binary_url: url(ASSET_NAME)?,
        checksum_url: url(CHECKSUM_NAME)?,
    })
}

/// Asks `api_url` for the latest release. `Ok(None)`: no newer release.
pub fn check(api_url: &str, current: &str) -> Result<Option<Update>, String> {
    let json = agent(CHECK_TIMEOUT)
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| format!("update check failed: {e}"))?;
    Ok(find_update(&parse_release(&json)?, current))
}

/// Downloads the checksum and the binary, verifies the binary, then replaces `exe` with it.
/// `exe` is not touched unless the checksum matches.
pub fn download_and_install(update: &Update, exe: &Path) -> Result<(), String> {
    let agent = download_agent();
    let checksum = agent
        .get(&update.checksum_url)
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| format!("download failed: {e}"))?;
    let binary = agent
        .get(&update.binary_url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(MAX_BINARY).read_to_vec())
        .map_err(|e| format!("download failed: {e}"))?;
    verify_checksum(&binary, &checksum, ASSET_NAME)?;
    install_binary(&binary, exe)
}

/// Runs `job` on a new thread. The result arrives on the returned channel; then `wake` runs
/// (the app passes a repaint request).
pub fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The receiver may be gone (window closed); nothing to do then.
        let _ = tx.send(job());
        wake();
    });
    rx
}

/// Checks `bytes` against a `sha256sum` line `<hex>  <name>` (or `<hex> *<name>`).
pub fn verify_checksum(bytes: &[u8], checksum_file: &str, asset_name: &str) -> Result<(), String> {
    let line = checksum_file
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or("checksum file is empty")?;
    let mut parts = line.split_whitespace();
    let (Some(digest), Some(name)) = (parts.next(), parts.next()) else {
        return Err("checksum file has an unexpected format".into());
    };
    let name = name.strip_prefix('*').unwrap_or(name);
    if name != asset_name {
        return Err(format!("checksum file is for {name}, not {asset_name}"));
    }
    if !digest.eq_ignore_ascii_case(&sha256_hex(bytes)) {
        return Err("checksum does not match".into());
    }
    Ok(())
}

/// Replaces `exe` with `bytes`: writes a temporary file in the same directory, then renames it
/// over `exe` (atomic on Linux; a running program keeps its old file).
pub fn install_binary(bytes: &[u8], exe: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("the program path has no directory")?;
    let name = exe
        .file_name()
        .ok_or("the program path has no file name")?
        .to_string_lossy();
    let temp = dir.join(format!(".{name}.update"));
    let result = write_executable(&temp, bytes).and_then(|()| fs::rename(&temp, exe));
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        if e.kind() == ErrorKind::PermissionDenied {
            format!("no write access to {}", dir.display())
        } else {
            format!("cannot replace {}: {e}", exe.display())
        }
    })
}

/// Path of the running program. If another instance already replaced the file, Linux adds
/// " (deleted)"; the file to replace is the one at the path without it.
pub fn running_exe() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map(strip_deleted)
        .map_err(|e| format!("cannot find the program file: {e}"))
}

fn strip_deleted(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(p) => PathBuf::from(p),
        None => path,
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(STALL_TIMEOUT))
        .timeout_per_read(Some(STALL_TIMEOUT))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn write_executable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o755)
        .open(path)?;
    // The umask may have removed bits from the mode above.
    file.set_permissions(fs::Permissions::from_mode(0o755))?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, assets: &[&str]) -> Release {
        Release {
            tag_name: tag.into(),
            html_url: format!("https://example.invalid/{tag}"),
            assets: assets
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    url: format!("https://example.invalid/{n}"),
                })
                .collect(),
        }
    }

    fn running_as_root() -> bool {
        std::fs::metadata("/proc/self")
            .map(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0)
            .unwrap_or(false)
    }

    #[test]
    fn parses_github_release_json() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/x/y/releases/tag/v0.2.0",
            "draft":false,"assets":[{"name":"knitting-punch-cards-x86_64-linux","size":1,
            "browser_download_url":"https://github.com/x/y/releases/download/v0.2.0/knitting-punch-cards-x86_64-linux"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.tag_name, "v0.2.0");
        assert_eq!(r.assets[0].name, ASSET_NAME);
        assert!(
            r.assets[0]
                .url
                .ends_with("/v0.2.0/knitting-punch-cards-x86_64-linux")
        );
        assert!(parse_release("{}").is_err());
    }

    #[test]
    fn version_comparison() {
        let both = [ASSET_NAME, CHECKSUM_NAME];
        let u = find_update(&release("v0.2.0", &both), "0.1.0").unwrap();
        assert_eq!(u.version, semver::Version::new(0, 2, 0));
        assert!(u.binary_url.ends_with(ASSET_NAME) && u.checksum_url.ends_with(CHECKSUM_NAME));
        assert!(find_update(&release("0.2.0", &both), "0.1.0").is_some()); // no "v"
        assert!(find_update(&release("v0.2.0-beta.1", &both), "0.1.0").is_some());
        assert!(find_update(&release("v0.1.0", &both), "0.1.0").is_none());
        assert!(find_update(&release("v0.0.9", &both), "0.1.0").is_none());
        assert!(find_update(&release("latest", &both), "0.1.0").is_none());
    }

    #[test]
    fn release_without_both_assets_is_no_update() {
        assert!(find_update(&release("v0.2.0", &[]), "0.1.0").is_none());
        assert!(find_update(&release("v0.2.0", &[ASSET_NAME]), "0.1.0").is_none());
        assert!(find_update(&release("v0.2.0", &[CHECKSUM_NAME]), "0.1.0").is_none());
    }

    // SHA-256 of "hello".
    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn checksum_matches() {
        let file = format!("{HELLO_SHA256}  {ASSET_NAME}\n");
        assert_eq!(verify_checksum(b"hello", &file, ASSET_NAME), Ok(()));
        let upper = format!("{}  *{ASSET_NAME}\n", HELLO_SHA256.to_uppercase());
        assert_eq!(verify_checksum(b"hello", &upper, ASSET_NAME), Ok(()));
    }

    #[test]
    fn checksum_mismatch_and_wrong_name_fail() {
        let file = format!("{HELLO_SHA256}  {ASSET_NAME}\n");
        assert!(verify_checksum(b"hellO", &file, ASSET_NAME).is_err());
        assert!(
            verify_checksum(b"hello", &format!("{HELLO_SHA256}  other\n"), ASSET_NAME).is_err()
        );
        assert!(verify_checksum(b"hello", "", ASSET_NAME).is_err());
    }

    #[test]
    fn install_replaces_file_atomically_with_exec_bit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("app");
        std::fs::write(&exe, b"old").unwrap();
        install_binary(b"new", &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(
            std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1); // no temp file left
    }

    #[test]
    fn install_into_read_only_dir_fails_and_keeps_old_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("app");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        let result = install_binary(b"new", &exe);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        if running_as_root() {
            return; // root ignores the directory mode
        }
        assert!(result.unwrap_err().contains("no write access"));
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn deleted_suffix_is_removed() {
        assert_eq!(
            strip_deleted("/home/u/.local/bin/app (deleted)".into()),
            PathBuf::from("/home/u/.local/bin/app")
        );
        assert_eq!(
            strip_deleted("/home/u/.local/bin/app".into()),
            PathBuf::from("/home/u/.local/bin/app")
        );
    }

    /// A tiny HTTP server on 127.0.0.1 for the tests: answers each path from `routes`
    /// (unknown path: 404). Returns the base URL.
    fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = routes.len() + 2;
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                // Read the headers up to the empty line.
                let mut line = String::new();
                while reader.read_line(&mut line).map(|n| n > 2).unwrap_or(false) {
                    line.clear();
                }
                let path = request_line.split_whitespace().nth(1).unwrap_or("");
                let (status, body) = routes
                    .iter()
                    .find(|(p, _, _)| *p == path)
                    .map(|(_, s, b)| (*s, b.clone()))
                    .unwrap_or((404, b"not found".to_vec()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        base
    }

    fn release_json(base: &str, tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"{base}/page","assets":[
            {{"name":"{ASSET_NAME}","browser_download_url":"{base}/bin"}},
            {{"name":"{CHECKSUM_NAME}","browser_download_url":"{base}/sum"}}]}}"#
        )
    }

    fn update_from(base: &str) -> Update {
        Update {
            version: semver::Version::new(9, 0, 0),
            html_url: String::new(),
            binary_url: format!("{base}/bin"),
            checksum_url: format!("{base}/sum"),
        }
    }

    #[test]
    fn check_finds_a_newer_release() {
        // `check` does not follow the asset URLs, so they need not point at the server.
        let base = serve(vec![(
            "/latest",
            200,
            release_json("http://unused", "v9.0.0").into_bytes(),
        )]);
        let update = check(&format!("{base}/latest"), "0.1.0").unwrap().unwrap();
        assert_eq!(update.version, semver::Version::new(9, 0, 0));
        let same = serve(vec![(
            "/latest",
            200,
            release_json("http://unused", "v0.1.0").into_bytes(),
        )]);
        assert_eq!(check(&format!("{same}/latest"), "0.1.0"), Ok(None));
    }

    #[test]
    fn check_http_error_is_an_error() {
        let base = serve(vec![("/latest", 403, b"rate limit".to_vec())]);
        assert!(check(&format!("{base}/latest"), "0.1.0").is_err());
        let base = serve(vec![]);
        assert!(check(&format!("{base}/latest"), "0.1.0").is_err()); // 404: no release yet
    }

    #[test]
    fn download_installs_verified_binary() {
        let body = b"new binary".to_vec();
        let sum = format!("{}  {ASSET_NAME}\n", sha256_hex(&body));
        let base = serve(vec![
            ("/bin", 200, body.clone()),
            ("/sum", 200, sum.into_bytes()),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("app");
        std::fs::write(&exe, b"old").unwrap();
        download_and_install(&update_from(&base), &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), body);
    }

    #[test]
    fn bad_download_keeps_old_binary() {
        let sum = format!("{}  {ASSET_NAME}\n", sha256_hex(b"the real binary"));
        let base = serve(vec![
            ("/bin", 200, b"the real bin".to_vec()),
            ("/sum", 200, sum.into_bytes()),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("app");
        std::fs::write(&exe, b"old").unwrap();
        let err = download_and_install(&update_from(&base), &exe).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn spawn_sends_result_and_wakes() {
        let (tx, woke) = std::sync::mpsc::channel();
        let rx = spawn(|| 42, move || tx.send(()).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(42));
        woke.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    }

    #[test]
    fn download_has_no_total_time_limit_but_stops_when_stalled() {
        let agent = download_agent();
        let config = agent.config();
        assert_eq!(config.timeouts().global, None);
        assert_eq!(config.timeouts().connect, Some(STALL_TIMEOUT));
        assert_eq!(config.timeout_per_read(), Some(STALL_TIMEOUT));
    }
}
