//! Checks GitHub Releases for newer standalone builds and updates Windows binaries in place.
//! Store builds (Microsoft Store / Mac App Store) are updated by their store and skip this.

use crate::{fetch, platform};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/eric-rolph/reset-bell/releases/latest";
const RELEASES_PREFIX: &str = "https://github.com/eric-rolph/reset-bell/releases/";
#[cfg(windows)]
const DOWNLOAD_PREFIX: &str = "https://github.com/eric-rolph/reset-bell/releases/download/";
const MAX_METADATA_BYTES: u64 = 128 * 1024;
#[cfg(windows)]
const MAX_BINARY_BYTES: u64 = 25 * 1024 * 1024;

pub enum UpdateOutcome {
    UpToDate,
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdatedAndRestarting,
    Available {
        version: String,
        url: String,
    },
}

pub fn check_and_update() -> Result<UpdateOutcome, String> {
    if platform::packaged() {
        return Ok(UpdateOutcome::UpToDate);
    }
    let agent = fetch::http_agent(Duration::from_secs(20));
    let mut response = agent
        .get(LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_METADATA_BYTES)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let release: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;

    let tag = release["tag_name"].as_str().ok_or("missing tag_name")?;
    let version = tag.strip_prefix('v').unwrap_or(tag).to_owned();
    if !is_newer(&version, env!("CARGO_PKG_VERSION")) {
        return Ok(UpdateOutcome::UpToDate);
    }
    let html_url = release["html_url"]
        .as_str()
        .filter(|url| url.starts_with(RELEASES_PREFIX))
        .ok_or("unexpected release url")?
        .to_owned();

    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe()
        && can_self_replace(&exe)
        && let Some((download_url, expected_sha)) = find_windows_asset(&release)
    {
        match download_and_replace(&exe, &download_url, &expected_sha) {
            Ok(()) => return Ok(UpdateOutcome::UpdatedAndRestarting),
            Err(error) => {
                eprintln!("auto-update download failed, falling back to link: {error}");
            }
        }
    }

    Ok(UpdateOutcome::Available { version, url: html_url })
}

#[cfg(windows)]
fn find_windows_asset(release: &serde_json::Value) -> Option<(String, String)> {
    let asset = release["assets"]
        .as_array()?
        .iter()
        .find(|item| item["name"].as_str() == Some("reset-bell.exe"))?;
    let url = asset["browser_download_url"]
        .as_str()
        .filter(|u| u.starts_with(DOWNLOAD_PREFIX))?
        .to_owned();
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())).then_some((url, digest))
}

#[cfg(windows)]
fn download_and_replace(exe: &Path, url: &str, expected_sha: &str) -> Result<(), String> {
    let agent = fetch::http_agent(Duration::from_secs(60));
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BINARY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let actual_sha = sha256_hex(&bytes);
    if actual_sha != expected_sha {
        return Err(format!("checksum mismatch: expected {expected_sha}, got {actual_sha}"));
    }

    let new_path = sibling_path(exe, "new");
    let old_path = sibling_path(exe, "old");
    fs::write(&new_path, &bytes).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&old_path);
    if let Err(error) = fs::rename(exe, &old_path) {
        let _ = fs::remove_file(&new_path);
        return Err(format!("cannot move old executable: {error}"));
    }
    if let Err(error) = fs::rename(&new_path, exe) {
        let _ = fs::rename(&old_path, exe);
        let _ = fs::remove_file(&new_path);
        return Err(format!("cannot place new executable: {error}"));
    }
    Ok(())
}

/// Removes the previous executable left behind after a Windows self-update.
pub fn cleanup_old_binary() {
    if cfg!(windows)
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = fs::remove_file(sibling_path(&exe, "old"));
    }
}

fn sibling_path(exe: &Path, ext: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ext);
    exe.with_file_name(name)
}

#[cfg(windows)]
pub fn can_self_replace(exe: &Path) -> bool {
    if platform::packaged() {
        return false;
    }
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    if lower.contains(r"\scoop\apps\") || lower.contains(r"\winget\packages\") {
        return false;
    }
    let Some(dir) = exe.parent() else { return false };
    let probe = dir.join(format!(".reset-bell-write-check-{}", std::process::id()));
    let writable = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(&probe);
    writable
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn can_self_replace(_exe: &Path) -> bool {
    false
}

/// Parses `MAJOR.MINOR.PATCH` (with an optional leading `v`).
fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let raw = text.trim().strip_prefix('v').unwrap_or(text.trim());
    let mut parts = raw.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (lowercase).
#[cfg(any(windows, test))]
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn compares_semver_versions() {
        assert!(is_newer("v1.0.4", "1.0.3"));
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.3", "1.0.3"));
        assert!(!is_newer("1.0.2", "1.0.3"));
        assert!(!is_newer("1.0.4-rc1", "1.0.3"));
        assert!(!is_newer("bad", "1.0.3"));
    }

    #[cfg(windows)]
    #[test]
    fn skips_package_manager_paths() {
        assert!(!can_self_replace(Path::new(
            r"C:\Users\a\scoop\apps\reset-bell\1.0.3\reset-bell.exe"
        )));
        assert!(!can_self_replace(Path::new(
            r"C:\Users\a\AppData\Local\Microsoft\WinGet\Packages\EricRolph.ResetBell\reset-bell.exe"
        )));
    }
}
