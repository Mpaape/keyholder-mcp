//! The OpenBao that Keyholder installs and keeps up to date for the
//! personal vault.
//!
//! One version is pinned, with the SHA-256 of each archive written here:
//! a download is checked against these, not against a file fetched from
//! the same place. Each version goes to a directory of its own
//! (`bin/<version>/bao`), so an upgrade never overwrites a running
//! executable, and a vault is never started with a version older than the
//! one that last wrote its data.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// The OpenBao release the personal vault runs.
pub const VERSION: &str = "2.7.3";

/// SHA-256 of each archive of `VERSION`, from the release's checksums.txt.
const SUMS: &[(&str, &str)] = &[
    (
        "openbao_2.7.3_linux_amd64.tar.gz",
        "131df9a21cf3dd2dff47107110b369c9974cbdaa482bcbc723b81b3403c68ecd",
    ),
    (
        "openbao_2.7.3_linux_arm64.tar.gz",
        "b505b07af4206fdf0e81b747fcb7e9e63f2c2b05e26ead973cce62d0ed07d0e0",
    ),
    (
        "openbao_2.7.3_darwin_amd64.tar.gz",
        "fff61d45dd5ca7bbae8668fc07e9d6c7a6662e94e5cdf729b798a8cfcb3a8196",
    ),
    (
        "openbao_2.7.3_darwin_arm64.tar.gz",
        "1189f85499b36c0134e8e6bf0bffe71dfe1b085ab5d223324a5bccc2a59d62f7",
    ),
    (
        "openbao_2.7.3_windows_amd64.zip",
        "969e4872b21eeee7c9b4cd312e77027e624528ca7bc9dc2361311b97e34e6e90",
    ),
    (
        "openbao_2.7.3_windows_arm64.zip",
        "c4fbcec2c4b58281a42cadd541d11c42c797da58df5c9a53ba48507827e78221",
    ),
];

/// The version of the OpenBao Keyholder 0.8.0 downloaded, into `bin/bao`.
pub const FIRST: &str = "2.7.1";

pub const EXE: &str = if cfg!(windows) { "bao.exe" } else { "bao" };

/// Where Keyholder keeps `VERSION`.
pub fn path(dir: &Path) -> PathBuf {
    dir.join("bin").join(VERSION).join(EXE)
}

/// Whether Keyholder installed this binary (and so may replace it).
pub fn managed(dir: &Path, bao: &Path) -> bool {
    bao.starts_with(dir.join("bin"))
}

/// `a` is a later version than `b` (`2.10.0` after `2.9.1`).
pub fn newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parse(a) > parse(b)
}

/// The version a `bao` binary reports (`OpenBao v2.7.3 (...)`).
pub fn version_of(bao: &Path) -> Option<String> {
    let out = std::process::Command::new(bao)
        .arg("version")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .find(|w| w.starts_with('v') && w[1..].starts_with(|c: char| c.is_ascii_digit()))
        .map(|w| w.trim_start_matches('v').to_owned())
}

/// The archive of `VERSION` for this system, as OpenBao names it.
fn asset() -> Result<&'static str> {
    let os = match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "darwin",
        "windows" => "windows",
        other => {
            return Err(Error::other(format!(
                "no OpenBao release for {other}: install bao (https://openbao.org/downloads/) and set KEYHOLDER_BAO to it"
            )));
        }
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => {
            return Err(Error::other(format!(
                "no OpenBao release for {other}: install bao and set KEYHOLDER_BAO to it"
            )));
        }
    };
    let prefix = format!("openbao_{VERSION}_{os}_{arch}.");
    SUMS.iter()
        .map(|(name, _)| *name)
        .find(|name| name.starts_with(&prefix))
        .ok_or_else(|| Error::other(format!("no OpenBao archive for {os}_{arch}")))
}

/// Installs `VERSION` when it is not there yet, and returns its path.
pub async fn install(dir: &Path) -> Result<PathBuf> {
    let dest = path(dir);
    if dest.is_file() {
        return Ok(dest);
    }
    let name = asset()?;
    let url = format!("https://github.com/openbao/openbao/releases/download/v{VERSION}/{name}");
    eprintln!("Downloading OpenBao {VERSION} ({name})...");
    let archive = reqwest::get(&url)
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| Error::other(format!("download {url}: {e}")))?
        .bytes()
        .await
        .map_err(|e| Error::other(format!("download {url}: {e}")))?;
    check(name, &archive)?;
    let bytes = extract(name, &archive)?;
    let parent = dest.parent().unwrap_or(dir);
    std::fs::create_dir_all(parent)
        .map_err(|e| Error::other(format!("create {}: {e}", parent.display())))?;
    // Written beside it and renamed: a binary is either whole or absent.
    let part = parent.join(format!("{EXE}.part"));
    std::fs::write(&part, &bytes)
        .map_err(|e| Error::other(format!("write {}: {e}", part.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| Error::other(format!("chmod {}: {e}", part.display())))?;
    }
    std::fs::rename(&part, &dest)
        .map_err(|e| Error::other(format!("write {}: {e}", dest.display())))?;
    Ok(dest)
}

/// The archive's SHA-256 must be the one written in `SUMS`.
fn check(name: &str, archive: &[u8]) -> Result<()> {
    use sha2::Digest;
    let want = SUMS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, sum)| *sum)
        .ok_or_else(|| Error::other(format!("no checksum for {name}")))?;
    let got: String = sha2::Sha256::digest(archive)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got == want {
        Ok(())
    } else {
        Err(Error::other(format!(
            "{name}: the download's checksum is not the pinned one"
        )))
    }
}

/// The `bao` binary in a `.tar.gz` or `.zip` release archive.
fn extract(name: &str, archive: &[u8]) -> Result<Vec<u8>> {
    let read = |e: std::io::Error| Error::other(format!("read {name}: {e}"));
    let mut bytes = Vec::new();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))
            .map_err(|e| Error::other(format!("read {name}: {e}")))?;
        let mut file = zip
            .by_name(EXE)
            .map_err(|e| Error::other(format!("{name} has no {EXE}: {e}")))?;
        file.read_to_end(&mut bytes).map_err(read)?;
        return Ok(bytes);
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(read)? {
        let mut entry = entry.map_err(read)?;
        let is_bao = entry
            .path()
            .ok()
            .is_some_and(|p| p.file_name().is_some_and(|f| f == "bao"));
        if is_bao {
            entry.read_to_end(&mut bytes).map_err(read)?;
            return Ok(bytes);
        }
    }
    Err(Error::other(format!("{name} has no bao binary")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("2.7.3", "2.7.1"));
        assert!(newer("2.10.0", "2.9.9"));
        assert!(newer("v3.0.0", "2.99.0"));
        assert!(!newer("2.7.3", "2.7.3"));
        assert!(!newer("2.7.1", "2.7.3"));
    }

    #[test]
    fn every_system_has_a_pinned_archive() {
        for sys in [
            "linux_amd64",
            "linux_arm64",
            "darwin_amd64",
            "darwin_arm64",
            "windows_amd64",
            "windows_arm64",
        ] {
            let found = SUMS
                .iter()
                .filter(|(n, s)| {
                    n.starts_with(&format!("openbao_{VERSION}_{sys}.")) && s.len() == 64
                })
                .count();
            assert_eq!(found, 1, "{sys}");
        }
    }

    #[test]
    fn this_system_has_an_archive() {
        if matches!(std::env::consts::ARCH, "x86_64" | "aarch64") {
            assert!(asset().is_ok());
        }
    }

    /// The tutorials in CI run the same OpenBao the personal vault does.
    #[test]
    fn ci_pins_the_same_openbao() {
        let ci = include_str!("../.github/workflows/ci.yml");
        let value = |key: &str| {
            ci.lines()
                .find_map(|l| l.trim().strip_prefix(&format!("{key}:")))
                .map(|v| v.trim().to_owned())
                .unwrap_or_default()
        };
        assert_eq!(value("BAO_VERSION"), VERSION);
        let linux = SUMS
            .iter()
            .find(|(n, _)| n.ends_with("_linux_amd64.tar.gz"))
            .map(|(_, s)| *s);
        assert_eq!(Some(value("BAO_SHA256").as_str()), linux);
        let tutorial = include_str!("../tools/tutorials/src/tutorials/personal.rs");
        assert!(tutorial.contains(&format!("const PINNED: &str = \"{VERSION}\";")));
    }

    #[test]
    fn managed_binaries_live_under_bin() {
        let dir = Path::new("/k");
        assert!(managed(dir, &path(dir)));
        assert!(managed(dir, &dir.join("bin").join("bao")));
        assert!(!managed(dir, Path::new("/usr/bin/bao")));
    }
}
