//! Self-update (happypaint v0.214.0/v0.215.0, which uses
//! tauri-plugin-updater): the release feed, signature checks, unpacking and
//! swapping the running app for the new one. The state machine and the card
//! are in `update_ui.rs`.
//!
//! Feed: `latest.json` on the latest GitHub Release, written by the
//! `release` job in `.github/workflows/build.yml`:
//!
//! ```json
//! { "version": "0.2.0", "notes": "…", "pub_date": "…",
//!   "platforms": { "linux-x86_64":   { "url": "…tar.gz", "signature": "<.minisig text>" },
//!                  "windows-x86_64": { "url": "…zip",    "signature": "…" },
//!                  "macos-universal": { "url": "…zip",   "signature": "…" } } }
//! ```
//!
//! Every download is checked against the minisign public key built into the
//! app (`packaging/update-key.pub`) before anything is unpacked.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const FEED_URL: &str = "https://github.com/algorisys-oss/onepaint/releases/latest/download/latest.json";
pub const RELEASES_URL: &str = "https://github.com/algorisys-oss/onepaint/releases/latest";
/// The release signing key (minisign `.pub` file). Without a key line, this
/// build does not update itself.
const PUBLIC_KEY: &str = include_str!("../../../packaging/update-key.pub");
/// A release archive is ~20 MB; refuse anything absurd.
pub const MAX_DOWNLOAD: u64 = 400 * 1024 * 1024;
/// The staging folder, next to what it replaces (one filesystem: renames).
const STAGING: &str = ".onepaint-update";

#[derive(Clone, Debug, Deserialize)]
pub struct Feed {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub platforms: BTreeMap<String, Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub url: String,
    /// The `.minisig` file's text.
    pub signature: String,
}

/// A newer version for this platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes: Option<String>,
    pub asset: Asset,
}

/// This build's key in the feed, or `None` where releases ship nothing.
pub fn platform() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x86_64")
    } else if cfg!(target_os = "macos") {
        Some("macos-universal")
    } else {
        None
    }
}

/// The built-in key, when this build has one.
pub fn public_key() -> Option<&'static str> {
    key_line(PUBLIC_KEY)
}

fn key_line(file: &str) -> Option<&str> {
    file.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("untrusted comment:") && !l.starts_with('#'))
}

pub fn parse_feed(text: &str) -> Result<Feed, String> {
    serde_json::from_str(text).map_err(|e| format!("the update feed is not readable ({e})"))
}

/// What the feed offers `platform` over `current`: only a strictly newer
/// version with an entry for this platform.
pub fn offer(feed: &Feed, current: &str, platform: &str) -> Result<Option<Offer>, String> {
    let theirs = semver::Version::parse(feed.version.trim_start_matches('v'))
        .map_err(|_| format!("the update feed names a bad version, {}", feed.version))?;
    let ours = semver::Version::parse(current).map_err(|e| e.to_string())?;
    if theirs <= ours {
        return Ok(None);
    }
    let asset = feed.platforms.get(platform).ok_or_else(|| format!("version {theirs} has no download for {platform}"))?;
    Ok(Some(Offer { version: theirs.to_string(), notes: feed.notes.clone(), asset: asset.clone() }))
}

/// Check `bytes` against `signature` (minisign text) and the key line.
pub fn verify(bytes: &[u8], signature: &str, key: &str) -> Result<(), String> {
    let key = minisign_verify::PublicKey::from_base64(key).map_err(|_| "this build's update key is damaged".to_string())?;
    let sig = minisign_verify::Signature::decode(signature).map_err(|_| "the update's signature is damaged".to_string())?;
    key.verify(bytes, &sig, false).map_err(|_| "the download does not match its signature, so it was not installed".to_string())
}

/// What gets replaced: the running executable, or on macOS its `.app`.
pub fn install_target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| format!("cannot find the running app ({e})"))?;
    if cfg!(target_os = "macos") {
        return bundle_of(&exe).ok_or_else(|| "onepaint is not running from an app bundle, so it cannot update itself".to_string());
    }
    Ok(exe)
}

/// `…/onepaint.app` for `…/onepaint.app/Contents/MacOS/onepaint`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension().is_some_and(|e| e == "app") && exe.parent()?.ends_with("Contents/MacOS")).then(|| bundle.to_path_buf())
}

/// Unpack a verified archive next to `target` and return the staged copy:
/// the executable (Linux: from the `.tar.gz`; Windows: from the `.zip`), or
/// the whole `.app` (macOS, `.zip`).
pub fn stage(archive: &[u8], platform: &str, target: &Path) -> Result<PathBuf, String> {
    let dir = target.parent().ok_or("the app has no folder")?.join(STAGING);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| not_writable(&dir, &e))?;
    let name = target.file_name().ok_or("the app has no file name")?;
    let out = dir.join(name);
    match platform {
        "linux-x86_64" => extract_tar_file(archive, "onepaint", &out)?,
        "windows-x86_64" => extract_zip_file(archive, "onepaint.exe", &out)?,
        "macos-universal" => extract_zip_tree(archive, "onepaint.app", &out)?,
        _ => return Err(format!("no updates for {platform}")),
    }
    Ok(out)
}

fn not_writable(dir: &Path, e: &std::io::Error) -> String {
    format!("onepaint cannot write to {} ({e}). Download the new version from the release page instead.", dir.display())
}

/// The one file whose name is `file` (at any depth) out of a `.tar.gz`.
fn extract_tar_file(archive: &[u8], file: &str, out: &Path) -> Result<(), String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let is_it = entry.header().entry_type().is_file() && entry.path().ok().is_some_and(|p| p.file_name().is_some_and(|n| n == file));
        if is_it {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            return write_executable(out, &bytes);
        }
    }
    Err(format!("the download has no {file}"))
}

/// The one file whose name is `file` (at any depth) out of a `.zip`.
fn extract_zip_file(archive: &[u8], file: &str, out: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_file() && f.enclosed_name().is_some_and(|p| p.file_name().is_some_and(|n| n == file)) {
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            return write_executable(out, &bytes);
        }
    }
    Err(format!("the download has no {file}"))
}

/// Everything under the `root/` folder of a `.zip` into `out`, keeping Unix
/// modes. Links and names that climb out are refused.
fn extract_zip_tree(archive: &[u8], root: &str, out: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|e| e.to_string())?;
    let mut found = false;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(path) = f.enclosed_name() else { return Err("the download has an unsafe file name".into()) };
        let Ok(rel) = path.strip_prefix(root) else { continue };
        found = true;
        let dest = out.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            continue;
        }
        if f.is_symlink() {
            return Err("the download has a link inside the app".into());
        }
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = f.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(mode & 0o777)).map_err(|e| e.to_string())?;
        }
    }
    if found { Ok(()) } else { Err(format!("the download has no {root}")) }
}

fn write_executable(out: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(out, bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The name the replaced copy moves to until it can be deleted (Windows
/// cannot delete a running executable; macOS keeps the old bundle until the
/// new one is in place).
fn old_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    target.with_file_name(name)
}

/// Put the staged copy in place of `target`. On failure the old one is put
/// back. Returns what to launch.
pub fn swap(staged: &Path, target: &Path) -> Result<PathBuf, String> {
    let old = old_path(target);
    remove_any(&old);
    if cfg!(unix) && staged.is_file() {
        // A running binary can be replaced in place: the process keeps its
        // open inode, the next launch gets the new file.
        std::fs::rename(staged, target).map_err(|e| not_writable(target.parent().unwrap_or(target), &e))?;
    } else {
        std::fs::rename(target, &old).map_err(|e| not_writable(target.parent().unwrap_or(target), &e))?;
        if let Err(e) = std::fs::rename(staged, target) {
            let _ = std::fs::rename(&old, target);
            return Err(e.to_string());
        }
        remove_any(&old);
    }
    if let Some(dir) = staged.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
    Ok(target.to_path_buf())
}

fn remove_any(p: &Path) {
    let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
}

/// After a restart: delete what the last update left behind.
pub fn clean_up() {
    if let Ok(target) = install_target() {
        remove_any(&old_path(&target));
        if let Some(dir) = target.parent() {
            let _ = std::fs::remove_dir_all(dir.join(STAGING));
        }
    }
}

/// Start the new version (`target` from [`swap`]).
pub fn relaunch(target: &Path) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg("-n").arg(target);
        c
    } else {
        std::process::Command::new(target)
    };
    cmd.spawn().map(|_| ()).map_err(|e| format!("the new version is installed but did not start ({e}); open onepaint again"))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    // minisign-verify's own test vector: this key signed b"test".
    const KEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    const SIG: &str = "untrusted comment: signature from minisign secret key
RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=
trusted comment: timestamp:1633700835\tfile:test\tprehashed
wLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";

    fn feed(version: &str) -> Feed {
        parse_feed(&format!(
            r#"{{"version":"{version}","notes":"n","platforms":{{"linux-x86_64":{{"url":"https://x/a.tar.gz","signature":"s"}}}}}}"#
        ))
        .unwrap()
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("onepaint-update-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn offers_only_a_newer_version_with_a_download_for_this_platform() {
        assert_eq!(offer(&feed("0.1.0"), "0.1.0", "linux-x86_64"), Ok(None));
        assert_eq!(offer(&feed("0.0.9"), "0.1.0", "linux-x86_64"), Ok(None));
        let o = offer(&feed("v0.1.1"), "0.1.0", "linux-x86_64").unwrap().unwrap();
        assert_eq!((o.version.as_str(), o.asset.url.as_str()), ("0.1.1", "https://x/a.tar.gz"));
        assert_eq!(offer(&feed("0.10.0"), "0.9.0", "linux-x86_64").unwrap().map(|o| o.version), Some("0.10.0".into()));
        assert!(offer(&feed("0.2.0"), "0.1.0", "windows-x86_64").is_err());
        assert!(offer(&feed("latest"), "0.1.0", "linux-x86_64").is_err());
        assert!(parse_feed("<html>").is_err());
    }

    /// Made by `rsign sign -W` (rsign2 0.6.7, the release job's signer)
    /// with a throwaway key: what CI writes must pass this verifier.
    const RSIGN_KEY: &str = "RWTZxjW25oIu3Yg+qwn7SngYfowyg3t+v5PlAsDdjzhiotGYKrwJDWEZ";
    const RSIGN_SIG: &str = "untrusted comment: signature from rsign secret key
RUTZxjW25oIu3TOlrNGsDlYjFvliGZH9soMsaYBJSbuUm3IUMwMqo7aer31ulgqbC2PDasZT6RinOvzi5AMPhRcm9VxyA2Kz6wA=
trusted comment: onepaint 0.0.0 f.bin
UUXTD5ai1q/NXSQRbdeCIWn5OqFbNaD6SAmx2WO85LmEo9TNnuXCWK7gkY6fTuXyRjrBwZXkKkAV4Co8zYpxBQ==
";

    #[test]
    fn the_release_jobs_signatures_pass() {
        assert_eq!(verify(b"onepaint release", RSIGN_SIG, RSIGN_KEY), Ok(()));
        assert!(verify(b"onepaint releasE", RSIGN_SIG, RSIGN_KEY).is_err());
        assert!(verify(b"onepaint release", RSIGN_SIG, KEY).is_err(), "another key");
    }

    #[test]
    fn only_a_correctly_signed_download_passes() {
        assert_eq!(verify(b"test", SIG, KEY), Ok(()));
        assert!(verify(b"tesT", SIG, KEY).is_err());
        assert!(verify(b"test", "junk", KEY).is_err());
        assert!(verify(b"test", SIG, "RWQjunk").is_err());
    }

    #[test]
    fn the_key_file_yields_its_key_line() {
        assert_eq!(key_line("untrusted comment: minisign public key ABC\nRWQkey\n"), Some("RWQkey"));
        assert_eq!(key_line("# no key yet\n"), None);
    }

    #[test]
    fn stages_the_binary_from_a_linux_tarball_and_swaps_it_in() {
        let dir = tmp();
        let target = dir.join("onepaint");
        std::fs::write(&target, b"old").unwrap();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, body) in [("onepaint-0.2.0-linux-x86_64/README.md", &b"readme"[..]), ("onepaint-0.2.0-linux-x86_64/onepaint", b"new")] {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, body).unwrap();
        }
        let gz = tar.into_inner().unwrap().finish().unwrap();
        let staged = stage(&gz, "linux-x86_64", &target).unwrap();
        assert_eq!(std::fs::read(&staged).unwrap(), b"new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&staged).unwrap().permissions().mode() & 0o777, 0o755);
        }
        assert_eq!(swap(&staged, &target).unwrap(), target);
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!dir.join(STAGING).exists(), "staging is cleaned up");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn zip_of(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body, mode) in files {
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).unix_permissions(*mode);
            w.start_file(*name, opts).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn stages_the_exe_from_a_windows_zip() {
        let dir = tmp();
        let target = dir.join("onepaint.exe");
        let zip = zip_of(&[("onepaint-0.2.0-windows-x86_64/onepaint.exe", b"new", 0o644)]);
        let staged = stage(&zip, "windows-x86_64", &target).unwrap();
        assert_eq!(std::fs::read(staged).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stages_and_swaps_a_whole_mac_bundle_keeping_modes() {
        let dir = tmp();
        let target = dir.join("onepaint.app");
        std::fs::create_dir_all(target.join("Contents/MacOS")).unwrap();
        std::fs::write(target.join("Contents/MacOS/onepaint"), b"old").unwrap();
        let zip = zip_of(&[("onepaint.app/Contents/Info.plist", b"plist", 0o644), ("onepaint.app/Contents/MacOS/onepaint", b"new", 0o755)]);
        let staged = stage(&zip, "macos-universal", &target).unwrap();
        assert_eq!(swap(&staged, &target).unwrap(), target);
        assert_eq!(std::fs::read(target.join("Contents/MacOS/onepaint")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("Contents/Info.plist")).unwrap(), b"plist");
        assert!(!old_path(&target).exists(), "the old bundle is removed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(target.join("Contents/MacOS/onepaint")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn refuses_archives_without_the_app_or_with_unsafe_names() {
        let dir = tmp();
        let target = dir.join("onepaint.app");
        assert!(stage(&zip_of(&[("other/file", b"x", 0o644)]), "macos-universal", &target).is_err());
        assert!(stage(&zip_of(&[("../evil", b"x", 0o644)]), "macos-universal", &target).is_err());
        assert!(stage(b"not an archive", "linux-x86_64", &dir.join("onepaint")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_the_bundle_of_a_mac_executable() {
        assert_eq!(
            bundle_of(Path::new("/Applications/onepaint.app/Contents/MacOS/onepaint")),
            Some(PathBuf::from("/Applications/onepaint.app"))
        );
        assert_eq!(bundle_of(Path::new("/usr/local/bin/onepaint")), None);
    }
}
