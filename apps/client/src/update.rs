use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};

use nsh_updater::{Config, Download};
use serde::Deserialize;
use url::Url;

const MAX_METADATA: usize = 1024 * 1024;
const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    Unavailable,
    Network,
    Manifest,
    Download,
    Install,
    UnsafeInstallation,
    /// The latest published release is newer than this Desktop.
    DesktopOutdated,
    /// This Desktop is newer than the latest published release.
    DesktopAhead,
    /// The running daemon predates pre-update Profile export.
    ExportUnsupported,
    /// Pre-update Profile export failed because the daemon/Profile was unavailable.
    ExportUnavailable,
    /// Pre-update Profile export was refused (missing or invalid operator capability).
    ExportUnauthorized,
    /// Pre-update Profile export was refused because the daemon is busy (e.g. upgrading).
    ExportBusy,
    /// Pre-update Profile export failed during export write or response validation.
    ExportFailed,
}

#[derive(Debug, Clone)]
pub struct Update {
    version: String,
    notes: Option<String>,
    url: String,
    sha256: String,
    size: Option<u64>,
}

impl Update {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn notes(&self) -> Option<&str> {
        self.notes.as_deref()
    }

    pub fn size(&self) -> Option<u64> {
        self.size
    }
}

#[derive(Debug, Clone)]
pub struct DownloadedUpdate {
    version: String,
    archive: PathBuf,
    sha256: String,
    size: Option<u64>,
}

impl DownloadedUpdate {
    pub fn version(&self) -> &str {
        &self.version
    }
}

#[derive(Deserialize)]
struct AppConfig {
    id: String,
    name: String,
    version: String,
    build: u64,
    updater: SourceConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceConfig {
    github: Option<String>,
    url: Option<String>,
    #[serde(default)]
    channels: std::collections::BTreeMap<String, String>,
    public_key: Option<String>,
}

fn config_from(bytes: &[u8]) -> Result<Config, UpdateError> {
    let app: AppConfig = serde_json::from_slice(bytes).map_err(|_| UpdateError::Unavailable)?;
    let mut config = Config::default();
    config.id = app.id;
    config.name = Some(app.name);
    config.version = app.version;
    config.github = app.updater.github;
    config.url = app.updater.url;
    config.channels = app.updater.channels;
    config.public_key = app.updater.public_key;
    config.build = Some(app.build);
    config.validate().map_err(|_| UpdateError::Unavailable)?;
    Ok(config)
}

fn config() -> Result<Config, UpdateError> {
    config_from(include_bytes!("../../ui/nsh.json"))
}

fn secure_url(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => url
            .host_str()
            .is_some_and(|host| host == "127.0.0.1" || host == "localhost" || host == "::1"),
        _ => false,
    }
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, UpdateError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(180)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let mut current = Url::parse(url).map_err(|_| UpdateError::Network)?;
    let require_https = current.scheme() == "https";
    for _ in 0..=MAX_REDIRECTS {
        if !secure_url(&current) || (require_https && current.scheme() != "https") {
            return Err(UpdateError::Network);
        }
        let response = agent
            .get(current.as_str())
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| UpdateError::Network)?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get("Location")
                .and_then(|value| value.to_str().ok())
                .ok_or(UpdateError::Network)?;
            current = current.join(location).map_err(|_| UpdateError::Network)?;
            continue;
        }
        if response.status() != 200 {
            return Err(UpdateError::Network);
        }
        return Ok(response);
    }
    Err(UpdateError::Network)
}

fn read_all(url: &str) -> Result<Vec<u8>, UpdateError> {
    let mut response = get(url)?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_METADATA as u64)
        .read_to_vec()
        .map_err(|_| UpdateError::Network)
}

pub fn check() -> Result<Option<Update>, UpdateError> {
    if !cfg!(any(target_os = "windows", target_os = "linux")) {
        return Err(UpdateError::Unavailable);
    }
    // Check managed installation layout and writability before hitting the
    // network so system packages (.deb, pacman), dev runs and unsafe trees
    // report right away.
    let executable = std::env::current_exe().map_err(|_| UpdateError::Unavailable)?;
    let _ = installation_at(&executable)?;
    let config = config()?;
    let manifest = read_all(&config.manifest_url())?;
    let signature = match config.signature_url() {
        Some(url) => Some(read_all(&url)?),
        None => None,
    };
    let available = config
        .check(&manifest, signature.as_deref(), &nsh_updater::platform())
        .map_err(|_| UpdateError::Manifest)?;
    let Some(available) = available else {
        return Ok(None);
    };
    Ok(Some(Update {
        version: available.version,
        notes: available.notes,
        url: available.url,
        sha256: available.sha256.ok_or(UpdateError::Manifest)?,
        size: available.size,
    }))
}

/// The manifest platform of the Linux daemon archive (static musl).
pub const DAEMON_PLATFORM: &str = "linux-x86_64-musl";

/// The Linux daemon archive of this Desktop's own version, from the signed
/// update manifest: its absolute URL and SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonArchive {
    pub url: String,
    pub sha256: String,
}

fn compare_semver(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    fn parts(version: &str) -> Option<[u64; 3]> {
        let mut parts = version.split('.');
        let parsed = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        parts.next().is_none().then_some(parsed)
    }
    Some(parts(a)?.cmp(&parts(b)?))
}

/// What the signed `manifest` offers as the daemon for this Desktop: only the
/// archive of exactly `version` (a newer release needs the Desktop updated
/// first; daemon and Desktop share one protocol version).
fn daemon_from(
    config: &Config,
    manifest: &[u8],
    signature: Option<&[u8]>,
    version: &str,
) -> Result<DaemonArchive, UpdateError> {
    // `check` offers only versions newer than the configured one.
    let mut any = config.clone();
    any.version = "0.0.0".into();
    let available = any
        .check(manifest, signature, DAEMON_PLATFORM)
        .map_err(|_| UpdateError::Manifest)?
        .ok_or(UpdateError::Manifest)?;
    if available.version != version {
        return Err(match compare_semver(&available.version, version) {
            Some(std::cmp::Ordering::Less) => UpdateError::DesktopAhead,
            _ => UpdateError::DesktopOutdated,
        });
    }
    Ok(DaemonArchive {
        url: available.url,
        sha256: available.sha256.ok_or(UpdateError::Manifest)?,
    })
}

/// The daemon archive matching this Desktop, verified against the app's key.
pub fn daemon_archive() -> Result<DaemonArchive, UpdateError> {
    let config = config()?;
    let manifest = read_all(&config.manifest_url())?;
    let signature = match config.signature_url() {
        Some(url) => Some(read_all(&url)?),
        None => return Err(UpdateError::Unavailable),
    };
    daemon_from(
        &config,
        &manifest,
        signature.as_deref(),
        env!("CARGO_PKG_VERSION"),
    )
}

fn updates_dir() -> Result<PathBuf, UpdateError> {
    let state = crate::paths::state_dir().ok_or(UpdateError::Unavailable)?;
    if let Some(parent) = state.parent() {
        precept_ipc::transport::private_dir(parent, true).map_err(|_| UpdateError::Unavailable)?;
    }
    precept_ipc::transport::private_dir(&state, true).map_err(|_| UpdateError::Unavailable)?;
    let updates = state.join("updates");
    precept_ipc::transport::private_dir(&updates, true).map_err(|_| UpdateError::Unavailable)?;
    Ok(updates)
}

fn verify_archive(path: &Path, sha256: &str, size: Option<u64>) -> Result<(), UpdateError> {
    let mut file = fs::File::open(path).map_err(|_| UpdateError::Download)?;
    let mut download = Download::new(sha256, size);
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|_| UpdateError::Download)?;
        if read == 0 {
            break;
        }
        download
            .update(&buffer[..read])
            .map_err(|_| UpdateError::Download)?;
    }
    download.finish().map_err(|_| UpdateError::Download)
}

pub fn download(
    update: &Update,
    mut progress: impl FnMut(u64),
) -> Result<DownloadedUpdate, UpdateError> {
    if update.size.is_some_and(|size| size > MAX_ARCHIVE) {
        return Err(UpdateError::Download);
    }
    let directory = updates_dir().map_err(|_| UpdateError::Download)?;
    let archive = directory.join(format!("precept-update-{}", update.sha256));
    if archive.is_file() && verify_archive(&archive, &update.sha256, update.size).is_ok() {
        progress(update.size.unwrap_or_default());
        return Ok(DownloadedUpdate {
            version: update.version.clone(),
            archive,
            sha256: update.sha256.clone(),
            size: update.size,
        });
    }
    if archive.exists() {
        fs::remove_file(&archive).map_err(|_| UpdateError::Download)?;
    }
    let partial = directory.join(format!("precept-update-{}.part", update.sha256));
    let result = (|| {
        let mut response = get(&update.url).map_err(|_| UpdateError::Download)?;
        let mut file = fs::File::create(&partial).map_err(|_| UpdateError::Download)?;
        let mut download = Download::new(&update.sha256, update.size);
        let mut reader = response.body_mut().as_reader().take(MAX_ARCHIVE + 1);
        let mut buffer = [0_u8; 64 * 1024];
        progress(0);
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|_| UpdateError::Download)?;
            if read == 0 {
                break;
            }
            let received = download
                .update(&buffer[..read])
                .map_err(|_| UpdateError::Download)?;
            if received > MAX_ARCHIVE {
                return Err(UpdateError::Download);
            }
            file.write_all(&buffer[..read])
                .map_err(|_| UpdateError::Download)?;
            progress(received);
        }
        download.finish().map_err(|_| UpdateError::Download)?;
        file.sync_all().map_err(|_| UpdateError::Download)?;
        drop(file);
        fs::rename(&partial, &archive).map_err(|_| UpdateError::Download)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result?;
    Ok(DownloadedUpdate {
        version: update.version.clone(),
        archive,
        sha256: update.sha256.clone(),
        size: update.size,
    })
}

#[derive(Deserialize)]
struct Inventory {
    files: Vec<InventoryFile>,
}

#[derive(Deserialize)]
struct InventoryFile {
    file: String,
}

fn relative_path(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if path.is_absolute()
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(path.to_owned())
}

/// Inno Setup uninstaller files (`unins000.exe`, `.dat`, `.msg`) placed at
/// the installation root by the per-user Windows installer (`nsh-updater`
/// keeps them during directory-entry swaps).
fn is_inno_uninstaller(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(extension, "exe" | "dat" | "msg")
        && stem.len() == 8
        && stem.starts_with("unins")
        && stem[5..].bytes().all(|b| b.is_ascii_digit())
}

fn verify_managed_root(root: &Path) -> Result<(), UpdateError> {
    verify_managed_root_with_installer(root, cfg!(windows))
}

fn verify_managed_root_with_installer(
    root: &Path,
    allow_inno_uninstaller: bool,
) -> Result<(), UpdateError> {
    let manifest_path = root.join("runtime/manifest.json");
    if !fs::symlink_metadata(&manifest_path)
        .map_err(|_| UpdateError::Unavailable)?
        .file_type()
        .is_file()
    {
        return Err(UpdateError::UnsafeInstallation);
    }
    let inventory: Inventory =
        serde_json::from_slice(&fs::read(&manifest_path).map_err(|_| UpdateError::Unavailable)?)
            .map_err(|_| UpdateError::UnsafeInstallation)?;
    let mut files = BTreeSet::new();
    let mut directories = BTreeSet::new();
    for entry in inventory.files {
        let path = relative_path(&entry.file).ok_or(UpdateError::UnsafeInstallation)?;
        let mut parent = path.parent();
        while let Some(directory) = parent {
            if directory.as_os_str().is_empty() {
                break;
            }
            directories.insert(directory.to_owned());
            parent = directory.parent();
        }
        files.insert(path);
    }
    files.insert(PathBuf::from("runtime/manifest.json"));
    directories.insert(PathBuf::from("runtime"));
    let mut pending = vec![root.to_owned()];
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).map_err(|_| UpdateError::UnsafeInstallation)? {
            let entry = entry.map_err(|_| UpdateError::UnsafeInstallation)?;
            visited += 1;
            if visited > 4096 {
                return Err(UpdateError::UnsafeInstallation);
            }
            let metadata =
                fs::symlink_metadata(entry.path()).map_err(|_| UpdateError::UnsafeInstallation)?;
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|_| UpdateError::UnsafeInstallation)?
                .to_owned();
            if metadata.file_type().is_symlink() {
                return Err(UpdateError::UnsafeInstallation);
            }
            if metadata.is_dir() {
                if !directories.contains(&relative) {
                    return Err(UpdateError::UnsafeInstallation);
                }
                pending.push(entry.path());
            } else if !metadata.is_file() {
                return Err(UpdateError::UnsafeInstallation);
            } else if !files.contains(&relative) {
                let allowed_uninstaller = allow_inno_uninstaller
                    && relative.parent().is_none_or(|p| p.as_os_str().is_empty())
                    && is_inno_uninstaller(relative.as_os_str());
                if !allowed_uninstaller {
                    return Err(UpdateError::UnsafeInstallation);
                }
            }
        }
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
fn normalize_windows_path(raw: &str) -> String {
    let slash_normalized = raw.trim().replace('/', "\\");
    let without_prefix = slash_normalized
        .strip_prefix(r"\\?\")
        .unwrap_or(&slash_normalized);
    without_prefix.trim_end_matches('\\').to_owned()
}

#[cfg(any(target_os = "windows", test))]
fn same_windows_install_location(registered: &str, root: &Path) -> bool {
    let a = normalize_windows_path(registered);
    let b = normalize_windows_path(&root.to_string_lossy());
    !a.is_empty() && a.eq_ignore_ascii_case(&b)
}

#[cfg(target_os = "windows")]
fn sync_windows_uninstall_version(root: &Path, version: &str) {
    use std::os::windows::ffi::OsStrExt;

    type Hkey = isize;
    type Dword = u32;
    type Lstatus = i32;

    const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as isize;
    const KEY_QUERY_VALUE: Dword = 0x0001;
    const KEY_SET_VALUE: Dword = 0x0002;
    const REG_SZ: Dword = 1;
    const ERROR_SUCCESS: Lstatus = 0;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: Hkey,
            subkey: *const u16,
            options: Dword,
            sam: Dword,
            result: *mut Hkey,
        ) -> Lstatus;
        fn RegQueryValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: *const Dword,
            kind: *mut Dword,
            data: *mut u8,
            cb_data: *mut Dword,
        ) -> Lstatus;
        fn RegSetValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: Dword,
            kind: Dword,
            data: *const u8,
            cb_data: Dword,
        ) -> Lstatus;
        fn RegCloseKey(hkey: Hkey) -> Lstatus;
    }

    fn wide_nul(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    let subkey =
        wide_nul(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\org.precept.operator_is1");
    let mut hkey: Hkey = 0;
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS || hkey == 0 {
        return;
    }

    let install_location_name = wide_nul("InstallLocation");
    let mut kind: Dword = 0;
    let mut buf = vec![0u16; 4096];
    let mut cb_data: Dword = (buf.len() * std::mem::size_of::<u16>()) as Dword;
    let query_status = unsafe {
        RegQueryValueExW(
            hkey,
            install_location_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            buf.as_mut_ptr().cast::<u8>(),
            &mut cb_data,
        )
    };
    if query_status == ERROR_SUCCESS && kind == REG_SZ && cb_data >= 2 {
        let units = (cb_data as usize / 2).min(buf.len());
        let len = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
        let registered = String::from_utf16_lossy(&buf[..len]);
        if same_windows_install_location(&registered, root) {
            let value_name = wide_nul("DisplayVersion");
            let version_wide = wide_nul(version);
            let bytes = (version_wide.len() * std::mem::size_of::<u16>()) as Dword;
            unsafe {
                let _ = RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    version_wide.as_ptr().cast::<u8>(),
                    bytes,
                );
            }
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

fn installation_at(executable: &Path) -> Result<nsh_updater::install::Installation, UpdateError> {
    let root = executable
        .parent()
        .and_then(Path::parent)
        .ok_or(UpdateError::Unavailable)?;
    let installation = nsh_updater::install::Installation::directory(root, executable)
        .ok_or(UpdateError::Unavailable)?;
    if !installation.can_install() {
        return Err(UpdateError::Unavailable);
    }
    installation.remove_leftovers();
    verify_managed_root(root)?;
    Ok(installation)
}

fn export_error(inputs: &crate::native::Inputs, code: &'static str) -> UpdateError {
    match code {
        "Unauthorized" => {
            if inputs.wsl_distribution.is_none()
                && let (Some(runtime_dir), Some(endpoint)) = (&inputs.runtime_dir, &inputs.endpoint)
            {
                let location = precept_ipc::Location {
                    runtime_dir: runtime_dir.clone(),
                    endpoint: endpoint.clone(),
                };
                if crate::native::daemon_absent(&location) {
                    return UpdateError::ExportUnavailable;
                }
            }
            UpdateError::ExportUnauthorized
        }
        "Unsupported" => UpdateError::ExportUnsupported,
        "Busy" => UpdateError::ExportBusy,
        "Unavailable" => UpdateError::ExportUnavailable,
        _ => UpdateError::ExportFailed,
    }
}

/// Asks the running daemon to write a versioned Profile export into its private
/// state directory before an in-app update replaces binaries.
pub fn export_before_update(
    inputs: &crate::native::Inputs,
) -> Result<precept_core::operator::export::ExportReceipt, UpdateError> {
    let reply = inputs
        .project_call("profile.export", serde_json::json!({}))
        .map_err(|code| export_error(inputs, code))?;
    serde_json::from_value(reply).map_err(|_| UpdateError::ExportFailed)
}

fn install_into<F>(
    update: &DownloadedUpdate,
    executable: &Path,
    export_profile: F,
) -> Result<(), UpdateError>
where
    F: FnOnce() -> Result<(), UpdateError>,
{
    verify_archive(&update.archive, &update.sha256, update.size)
        .map_err(|_| UpdateError::Install)?;
    let installation = installation_at(executable)?;
    export_profile()?;
    installation
        .install(&update.archive)
        .map_err(|_| UpdateError::Install)?;
    #[cfg(target_os = "windows")]
    if let Some(root) = executable.parent().and_then(Path::parent) {
        sync_windows_uninstall_version(root, &update.version);
    }
    let _ = fs::remove_file(&update.archive);
    Ok(())
}

pub fn install(
    update: &DownloadedUpdate,
    inputs: &crate::native::Inputs,
) -> Result<(), UpdateError> {
    let executable = std::env::current_exe().map_err(|_| UpdateError::Unavailable)?;
    install_into(update, &executable, || {
        export_before_update(inputs).map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_is_numeric_and_rejects_malformed_versions() {
        assert_eq!(
            compare_semver("0.7.2", "0.7.1"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(
            compare_semver("0.7.0", "0.7.1"),
            Some(std::cmp::Ordering::Less)
        );
        assert_eq!(
            compare_semver("0.10.0", "0.9.9"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(
            compare_semver("1.2.3", "1.2.3"),
            Some(std::cmp::Ordering::Equal)
        );
        for malformed in ["1.2", "1.2.3.4", "v1.2.3", "1.2.x", ""] {
            assert_eq!(compare_semver(malformed, "1.2.3"), None);
        }
    }

    #[test]
    fn packaged_configuration_is_fixed_and_matches_the_product_version() {
        let config = config().unwrap();
        assert_eq!(config.id, "org.precept.operator");
        assert_eq!(config.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(config.github.as_deref(), Some("ybakiame/precept"));
        assert!(config.public_key.is_some());
        assert!(config.url.is_none());
    }

    #[test]
    #[ignore = "requires live GitHub access"]
    fn live_update_manifest_is_reachable() {
        let config = config().unwrap();
        let manifest = read_all(&config.manifest_url()).unwrap();
        let signature = config.signature_url().map(|url| read_all(&url).unwrap());
        let _ = config
            .check(&manifest, signature.as_deref(), &nsh_updater::platform())
            .unwrap();
    }

    #[test]
    fn the_daemon_archive_comes_only_from_a_signed_manifest_of_this_version() {
        // A key pair for this test only (it signs nothing anywhere else).
        let secret = "lphK1iQwLNEvsKZSoj2WV+OrLIYPCb/F1H3/fJl7YXY=";
        let public = "JbN/jR582oamAInt9GlG44z3y3fZtTb3kNaAZ6jdR2c=".to_owned();
        let mut config = config().unwrap();
        config.public_key = Some(public);
        let manifest = |version: &str| {
            format!(
                r#"{{"id":"org.precept.operator","version":"{version}","platforms":{{
                "{DAEMON_PLATFORM}":{{"url":"precept-{version}-linux-x86_64-musl.tar.gz","sha256":"{}","size":2}},
                "windows-x86_64":{{"url":"precept-{version}-windows-x86_64.zip","sha256":"{}","size":2}}}}}}"#,
                "a".repeat(64),
                "b".repeat(64)
            )
        };
        let signed = manifest("0.9.1");
        let signature = nsh_updater::sign(secret, signed.as_bytes()).unwrap();
        let archive = daemon_from(
            &config,
            signed.as_bytes(),
            Some(signature.as_bytes()),
            "0.9.1",
        )
        .unwrap();
        assert_eq!(archive.sha256, "a".repeat(64));
        assert!(
            archive
                .url
                .starts_with("https://github.com/ybakiame/precept/")
        );
        assert!(
            archive
                .url
                .ends_with("/precept-0.9.1-linux-x86_64-musl.tar.gz")
        );
        // The direction of another version determines the corrective action.
        assert_eq!(
            daemon_from(
                &config,
                signed.as_bytes(),
                Some(signature.as_bytes()),
                "0.9.0"
            ),
            Err(UpdateError::DesktopOutdated)
        );
        assert_eq!(
            daemon_from(
                &config,
                signed.as_bytes(),
                Some(signature.as_bytes()),
                "0.9.2"
            ),
            Err(UpdateError::DesktopAhead)
        );
        // A changed manifest, or none signed, is refused.
        let changed = signed.replace(&"a".repeat(64), &"c".repeat(64));
        assert_eq!(
            daemon_from(
                &config,
                changed.as_bytes(),
                Some(signature.as_bytes()),
                "0.9.1"
            ),
            Err(UpdateError::Manifest)
        );
        assert_eq!(
            daemon_from(&config, signed.as_bytes(), None, "0.9.1"),
            Err(UpdateError::Manifest)
        );
    }

    #[test]
    fn archive_verification_checks_size_and_hash() {
        let directory = precept_test_support::tempdir().unwrap();
        let file = directory.path().join("archive");
        fs::write(&file, b"abc").unwrap();
        verify_archive(
            &file,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            Some(3),
        )
        .unwrap();
        fs::write(&file, b"abd").unwrap();
        assert_eq!(
            verify_archive(
                &file,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                Some(3),
            ),
            Err(UpdateError::Download)
        );
    }

    #[test]
    fn managed_installations_refuse_unknown_files_and_links() {
        let directory = precept_test_support::tempdir().unwrap();
        let root = directory.path().join("Precept");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("runtime")).unwrap();
        fs::write(root.join("bin/precept-desktop.exe"), b"app").unwrap();
        fs::write(
            root.join("runtime/manifest.json"),
            r#"{"files":[{"file":"bin/precept-desktop.exe"}]}"#,
        )
        .unwrap();
        verify_managed_root(&root).unwrap();
        fs::write(root.join("notes.txt"), b"keep").unwrap();
        assert_eq!(
            verify_managed_root(&root),
            Err(UpdateError::UnsafeInstallation)
        );
        fs::remove_file(root.join("notes.txt")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("bin/precept-desktop.exe", root.join("link")).unwrap();
            assert_eq!(
                verify_managed_root(&root),
                Err(UpdateError::UnsafeInstallation)
            );
        }
    }

    #[test]
    fn nsh_installation_replaces_a_managed_multi_binary_directory() {
        let directory = precept_test_support::tempdir().unwrap();
        let desktop = if cfg!(windows) {
            "precept-desktop.exe"
        } else {
            "precept-desktop"
        };
        let daemon = if cfg!(windows) {
            "preceptd.exe"
        } else {
            "preceptd"
        };
        let make_root = |root: &Path, version: &[u8]| {
            fs::create_dir_all(root.join("bin")).unwrap();
            fs::create_dir_all(root.join("runtime")).unwrap();
            fs::write(root.join("bin").join(desktop), version).unwrap();
            fs::write(root.join("bin").join(daemon), version).unwrap();
            #[cfg(unix)]
            for name in [desktop, daemon] {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    root.join("bin").join(name),
                    fs::Permissions::from_mode(0o755),
                )
                .unwrap();
            }
            fs::write(
                root.join("runtime/manifest.json"),
                format!(r#"{{"files":[{{"file":"bin/{desktop}"}},{{"file":"bin/{daemon}"}}]}}"#),
            )
            .unwrap();
        };
        let installed = directory.path().join("installed/Precept");
        let replacement_parent = directory.path().join("replacement");
        let replacement = replacement_parent.join("Precept");
        make_root(&installed, b"old");
        make_root(&replacement, b"new");
        let archive = directory.path().join("update.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&replacement_parent)
            .arg("Precept")
            .status()
            .unwrap();
        assert!(status.success());
        let installation = installation_at(&installed.join("bin").join(desktop)).unwrap();
        installation.install(&archive).unwrap();
        assert_eq!(
            fs::read(installed.join("bin").join(desktop)).unwrap(),
            b"new"
        );
        assert_eq!(
            fs::read(installed.join("bin").join(daemon)).unwrap(),
            b"new"
        );
    }

    #[test]
    fn inno_uninstaller_files_are_accepted_only_at_root_when_allowed() {
        let directory = precept_test_support::tempdir().unwrap();
        let root = directory.path().join("Precept");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("runtime")).unwrap();
        fs::write(root.join("bin/precept-desktop.exe"), b"app").unwrap();
        fs::write(
            root.join("runtime/manifest.json"),
            r#"{"files":[{"file":"bin/precept-desktop.exe"}]}"#,
        )
        .unwrap();

        for name in [
            "unins000.exe",
            "unins000.dat",
            "unins000.msg",
            "unins001.exe",
        ] {
            fs::write(root.join(name), b"uninstaller").unwrap();
        }
        verify_managed_root_with_installer(&root, true).unwrap();
        assert_eq!(
            verify_managed_root_with_installer(&root, false),
            Err(UpdateError::UnsafeInstallation)
        );
        for name in [
            "unins000.exe",
            "unins000.dat",
            "unins000.msg",
            "unins001.exe",
        ] {
            fs::remove_file(root.join(name)).unwrap();
        }

        // Nested or misnamed files must still be refused even when Inno files are allowed.
        for bad in [
            "bin/unins000.exe",
            "unins00.exe",
            "unins0000.exe",
            "uninsabc.exe",
            "unins000.txt",
        ] {
            let path = root.join(bad);
            fs::write(&path, b"bad").unwrap();
            assert_eq!(
                verify_managed_root_with_installer(&root, true),
                Err(UpdateError::UnsafeInstallation),
                "unexpectedly allowed {bad}"
            );
            fs::remove_file(&path).unwrap();
        }

        // A directory or symlink carrying an uninstaller name is refused.
        fs::create_dir(root.join("unins000.exe")).unwrap();
        assert_eq!(
            verify_managed_root_with_installer(&root, true),
            Err(UpdateError::UnsafeInstallation)
        );
        fs::remove_dir(root.join("unins000.exe")).unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("bin/precept-desktop.exe", root.join("unins000.exe"))
                .unwrap();
            assert_eq!(
                verify_managed_root_with_installer(&root, true),
                Err(UpdateError::UnsafeInstallation)
            );
        }
    }

    #[test]
    fn same_windows_install_location_matches_normalized_paths() {
        let root = Path::new(r"C:\Users\Dev\AppData\Local\Programs\Precept");
        assert!(same_windows_install_location(
            r"C:\Users\Dev\AppData\Local\Programs\Precept",
            root
        ));
        assert!(same_windows_install_location(
            r"c:\users\dev\appdata\local\programs\precept\",
            root
        ));
        assert!(same_windows_install_location(
            r"\\?\C:/Users/Dev/AppData/Local/Programs/Precept/",
            root
        ));
        assert!(!same_windows_install_location(
            r"C:\Users\Dev\AppData\Local\Programs\Other",
            root
        ));
        assert!(!same_windows_install_location("", root));
    }

    #[test]
    fn manifest_selects_windows_linux_desktop_and_musl_independently() {
        let secret = "lphK1iQwLNEvsKZSoj2WV+OrLIYPCb/F1H3/fJl7YXY=";
        let public = "JbN/jR582oamAInt9GlG44z3y3fZtTb3kNaAZ6jdR2c=".to_owned();
        let mut config = config().unwrap();
        config.version = "0.7.0".into();
        config.public_key = Some(public);
        let version = "0.8.0";
        let manifest = format!(
            r#"{{"id":"org.precept.operator","version":"{version}","platforms":{{
            "windows-x86_64":{{"url":"precept-{version}-windows-x86_64.zip","sha256":"{}","size":2}},
            "linux-x86_64":{{"url":"precept-{version}-linux-x86_64.tar.gz","sha256":"{}","size":3}},
            "{DAEMON_PLATFORM}":{{"url":"precept-{version}-linux-x86_64-musl.tar.gz","sha256":"{}","size":4}}}}}}"#,
            "a".repeat(64),
            "b".repeat(64),
            "c".repeat(64),
        );
        let signature = nsh_updater::sign(secret, manifest.as_bytes()).unwrap();

        let win = config
            .check(
                manifest.as_bytes(),
                Some(signature.as_bytes()),
                "windows-x86_64",
            )
            .unwrap()
            .unwrap();
        assert!(win.url.ends_with("/precept-0.8.0-windows-x86_64.zip"));

        let linux = config
            .check(
                manifest.as_bytes(),
                Some(signature.as_bytes()),
                "linux-x86_64",
            )
            .unwrap()
            .unwrap();
        assert!(linux.url.ends_with("/precept-0.8.0-linux-x86_64.tar.gz"));

        let musl = daemon_from(
            &config,
            manifest.as_bytes(),
            Some(signature.as_bytes()),
            version,
        )
        .unwrap();
        assert!(
            musl.url
                .ends_with("/precept-0.8.0-linux-x86_64-musl.tar.gz")
        );
    }

    fn make_managed_archive(
        directory: &Path,
        desktop_bytes: &[u8],
    ) -> (PathBuf, PathBuf, DownloadedUpdate) {
        let desktop = if cfg!(windows) {
            "precept-desktop.exe"
        } else {
            "precept-desktop"
        };
        let make_root = |root: &Path, payload: &[u8]| {
            fs::create_dir_all(root.join("bin")).unwrap();
            fs::create_dir_all(root.join("runtime")).unwrap();
            fs::write(root.join("bin").join(desktop), payload).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    root.join("bin").join(desktop),
                    fs::Permissions::from_mode(0o755),
                )
                .unwrap();
            }
            fs::write(
                root.join("runtime/manifest.json"),
                format!(r#"{{"files":[{{"file":"bin/{desktop}"}}]}}"#),
            )
            .unwrap();
        };
        let installed = directory.join("installed/Precept");
        let replacement_parent = directory.join("replacement");
        let replacement = replacement_parent.join("Precept");
        make_root(&installed, b"old");
        make_root(&replacement, desktop_bytes);
        let archive = directory.join("update.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&replacement_parent)
            .arg("Precept")
            .status()
            .unwrap();
        assert!(status.success());
        let archive_bytes = fs::read(&archive).unwrap();
        let sha256 = precept_core::pointer::digest(&archive_bytes);
        let downloaded = DownloadedUpdate {
            version: "0.7.1".into(),
            archive: archive.clone(),
            sha256,
            size: Some(archive_bytes.len() as u64),
        };
        (installed.join("bin").join(desktop), archive, downloaded)
    }

    #[test]
    fn export_errors_keep_their_specific_classification() {
        let inputs = crate::native::Inputs::default();
        assert_eq!(
            export_error(&inputs, "Unsupported"),
            UpdateError::ExportUnsupported
        );
        assert_eq!(
            export_error(&inputs, "Unauthorized"),
            UpdateError::ExportUnauthorized
        );
        assert_eq!(export_error(&inputs, "Busy"), UpdateError::ExportBusy);
        assert_eq!(
            export_error(&inputs, "Unavailable"),
            UpdateError::ExportUnavailable
        );
        assert_eq!(export_error(&inputs, "Conflict"), UpdateError::ExportFailed);
    }

    #[test]
    fn install_exports_before_replacing_binaries() {
        let directory = precept_test_support::tempdir().unwrap();
        let (exe_path, archive, downloaded) = make_managed_archive(directory.path(), b"new");
        let mut saw_old_during_export = false;
        install_into(&downloaded, &exe_path, || {
            saw_old_during_export = fs::read(&exe_path).unwrap() == b"old";
            Ok(())
        })
        .unwrap();
        assert!(
            saw_old_during_export,
            "export must execute before binaries are replaced"
        );
        assert_eq!(fs::read(&exe_path).unwrap(), b"new");
        assert!(!archive.exists());
    }

    #[test]
    fn install_refuses_update_when_export_fails() {
        let directory = precept_test_support::tempdir().unwrap();
        let (exe_path, archive, downloaded) = make_managed_archive(directory.path(), b"new");
        let err = install_into(&downloaded, &exe_path, || {
            Err(UpdateError::ExportUnavailable)
        })
        .unwrap_err();
        assert_eq!(err, UpdateError::ExportUnavailable);
        assert_eq!(
            fs::read(&exe_path).unwrap(),
            b"old",
            "existing binaries must remain untouched when export fails"
        );
        assert!(archive.exists());

        // Offline/unconfigured Inputs fails export_before_update cleanly.
        assert_eq!(
            export_before_update(&crate::native::Inputs::default()),
            Err(UpdateError::ExportUnauthorized)
        );
    }
}
