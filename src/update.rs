//! `keyholder-mcp update`: replaces this program with the latest release,
//! checked against the release's `SHA256SUMS`, then lets the new one bring
//! the personal vault's OpenBao to the version it pins (`setup`).

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::openbao::newer;
use crate::server::VERSION;

const REPO: &str = "Mpaape/keyholder-mcp";

pub async fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: keyholder-mcp update");
        return 2;
    }
    match update().await {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("keyholder-mcp update: {e}");
            1
        }
    }
}

async fn update() -> Result<()> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("keyholder-mcp/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| Error::other(format!("HTTP client: {e}")))?;
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| Error::other(format!("where this program is: {e}")))?;
    if VERSION.ends_with("-dev") {
        return Err(Error::other(format!(
            "this is a build from source ({VERSION}): update it with git pull and cargo build, or install a release"
        )));
    }
    let latest = latest(&http).await?;
    if newer(&latest, VERSION) {
        println!("keyholder-mcp {VERSION} -> {latest}");
        install(&http, &latest, &exe).await?;
        println!("Installed {}", exe.display());
    } else {
        println!("keyholder-mcp {VERSION} is the latest release");
    }
    // The new program brings the vault's OpenBao to the version it pins.
    if crate::local::load().ok().flatten().is_some() {
        let status = std::process::Command::new(&exe)
            .args(["setup", "--no-client"])
            .status()
            .map_err(|e| Error::other(format!("run {}: {e}", exe.display())))?;
        if !status.success() {
            return Err(Error::other("setup after the update failed"));
        }
    }
    println!("Restart Claude Code (or your MCP client) to use the new version.");
    Ok(())
}

/// The version of the latest release (`0.8.2`).
async fn latest(http: &reqwest::Client) -> Result<String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let release: serde_json::Value = http
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| Error::other(format!("{url}: {e}")))?
        .json()
        .await
        .map_err(|e| Error::other(format!("{url}: {e}")))?;
    release["tag_name"]
        .as_str()
        .map(|t| t.trim_start_matches('v').to_owned())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::other("the latest release has no tag"))
}

/// The release archive for this system, as the release workflow names it.
fn asset(version: &str) -> Result<String> {
    let os = match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "darwin",
        "windows" => "windows",
        other => return Err(Error::other(format!("no release for {other}"))),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => return Err(Error::other(format!("no release for {other}"))),
    };
    let ext = if os == "windows" { "zip" } else { "tar.gz" };
    Ok(format!("keyholder-mcp_{version}_{os}_{arch}.{ext}"))
}

async fn install(http: &reqwest::Client, version: &str, exe: &Path) -> Result<()> {
    let name = asset(version)?;
    let base = format!("https://github.com/{REPO}/releases/download/v{version}");
    let get = |url: String| async move {
        http.get(&url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| Error::other(format!("download {url}: {e}")))?
            .bytes()
            .await
            .map_err(|e| Error::other(format!("download {url}: {e}")))
    };
    let sums = get(format!("{base}/SHA256SUMS")).await?;
    let want = String::from_utf8_lossy(&sums)
        .lines()
        .find_map(|line| {
            let (sum, file) = line.split_once(char::is_whitespace)?;
            (file.trim().trim_start_matches('*') == name).then(|| sum.to_ascii_lowercase())
        })
        .ok_or_else(|| Error::other(format!("{name} is not in the release's SHA256SUMS")))?;
    let archive = get(format!("{base}/{name}")).await?;
    let got: String = {
        use sha2::Digest;
        sha2::Sha256::digest(&archive)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    if got != want {
        return Err(Error::other(format!(
            "{name}: checksum does not match SHA256SUMS"
        )));
    }
    let dir = exe.parent().unwrap_or(Path::new("."));
    let suffix = std::env::consts::EXE_SUFFIX;
    let main = extract(&name, &archive, &format!("keyholder-mcp{suffix}"))?
        .ok_or_else(|| Error::other(format!("{name} has no keyholder-mcp")))?;
    replace(exe, &main)?;
    // khcall, beside it, when it was installed there.
    let khcall = dir.join(format!("khcall{suffix}"));
    if khcall.is_file()
        && let Some(bytes) = extract(&name, &archive, &format!("khcall{suffix}"))?
    {
        replace(&khcall, &bytes)?;
    }
    Ok(())
}

/// The file called `file` anywhere in the archive.
fn extract(name: &str, archive: &[u8], file: &str) -> Result<Option<Vec<u8>>> {
    let read = |e: std::io::Error| Error::other(format!("read {name}: {e}"));
    let mut bytes = Vec::new();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))
            .map_err(|e| Error::other(format!("read {name}: {e}")))?;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| Error::other(format!("read {name}: {e}")))?;
            let found = entry
                .name()
                .is_ok_and(|n| Path::new(n.as_ref()).file_name().is_some_and(|f| f == file));
            if found {
                entry.read_to_end(&mut bytes).map_err(read)?;
                return Ok(Some(bytes));
            }
        }
        return Ok(None);
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(read)? {
        let mut entry = entry.map_err(read)?;
        if entry
            .path()
            .ok()
            .is_some_and(|p| p.file_name().is_some_and(|f| f == file))
        {
            entry.read_to_end(&mut bytes).map_err(read)?;
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

/// Puts `bytes` in place of the program at `path`. The new file is written
/// beside it and renamed over it; Windows does not let a running program be
/// replaced, only renamed, so there the old one moves aside first.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let fail = |p: &Path, e: std::io::Error| Error::other(format!("write {}: {e}", p.display()));
    let with = |ext: &str| -> PathBuf {
        let mut p = path.as_os_str().to_owned();
        p.push(ext);
        PathBuf::from(p)
    };
    let next = with(".new");
    std::fs::write(&next, bytes).map_err(|e| fail(&next, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| fail(&next, e))?;
    }
    if cfg!(windows) {
        // A name of its own: an older one may still run in an open client.
        let old = with(&format!(".old-{}", std::process::id()));
        std::fs::rename(path, &old).map_err(|e| fail(path, e))?;
        sweep(path);
    }
    std::fs::rename(&next, path).map_err(|e| fail(path, e))
}

/// Removes the programs earlier updates moved aside, those no longer
/// running (Windows refuses to delete the others).
fn sweep(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let prefix = format!("{}.old-", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_are_named_as_the_release_names_them() {
        if matches!(std::env::consts::ARCH, "x86_64" | "aarch64") {
            let name = asset("1.2.3").unwrap();
            assert!(name.starts_with("keyholder-mcp_1.2.3_"));
            assert!(name.ends_with(".tar.gz") || name.ends_with(".zip"));
        }
    }

    #[test]
    fn a_file_is_found_in_a_folder_of_the_archive() {
        let mut gz = Vec::new();
        {
            let enc = flate2::write::GzEncoder::new(&mut gz, flate2::Compression::fast());
            let mut tar = tar::Builder::new(enc);
            let data = b"new program";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(
                &mut header,
                "keyholder-mcp_9.9.9_linux_amd64/keyholder-mcp",
                &data[..],
            )
            .unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
        let got = extract("x.tar.gz", &gz, "keyholder-mcp").unwrap();
        assert_eq!(got.as_deref(), Some(&b"new program"[..]));
        assert!(extract("x.tar.gz", &gz, "khcall").unwrap().is_none());
    }

    #[test]
    fn replace_swaps_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prog");
        std::fs::write(&path, b"old").unwrap();
        replace(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert!(!dir.path().join("prog.new").exists());
    }
}
