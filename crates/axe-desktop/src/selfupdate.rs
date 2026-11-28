//! AxeMobile updating itself from GitHub releases.
//!
//! * Windows: downloads `AxeMobile-Setup-<v>.exe`, quits, runs it with
//!   `--quiet` (it updates the existing install in place) and starts the
//!   new AxeMobile.
//! * macOS: downloads the `.dmg` into Downloads and opens it.
//! * Linux: downloads the `.deb` (or the `.tar.gz`) into Downloads and opens
//!   the folder.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Available {
    pub version: String,
    pub page: String,
    pub asset: String,
    pub file: String,
}

fn wanted_asset(version: &str, names: &[String]) -> Option<String> {
    let v = version.trim_start_matches('v');
    let pick = |n: &str| names.iter().find(|x| x.eq_ignore_ascii_case(n)).cloned();
    if cfg!(windows) {
        pick(&format!("AxeMobile-Setup-{v}.exe"))
    } else if cfg!(target_os = "macos") {
        pick(&format!("AxeMobile-{v}-macOS.dmg"))
    } else {
        names.iter().find(|n| n.ends_with("_amd64.deb")).or_else(|| names.iter().find(|n| n.ends_with("x86_64.tar.gz"))).cloned()
    }
}

/// Asks GitHub for the newest release; Some when it's newer than this build.
pub async fn check(http: &reqwest::Client) -> Result<Option<Available>> {
    let v: Value = http
        .get(format!("https://api.github.com/repos/{}/releases/latest", axe_core::firmware::APP_REPO))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let rel = axe_core::firmware::Release { repo: axe_core::firmware::APP_REPO, tag: tag.clone(), url: String::new(), published: String::new() };
    if axe_core::firmware::app_update(Some(&rel)).is_none() {
        return Ok(None);
    }
    let assets: Vec<(String, String)> = v
        .get("assets")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a.get("name")?.as_str()?.to_string(), a.get("browser_download_url")?.as_str()?.to_string())))
        .collect();
    let names: Vec<String> = assets.iter().map(|a| a.0.clone()).collect();
    // the installers are attached a few minutes after a release is published
    let Some(file) = wanted_asset(&tag, &names) else { return Ok(None) };
    let asset = assets.iter().find(|a| a.0 == file).map(|a| a.1.clone()).unwrap_or_default();
    Ok(Some(Available { version: tag, page: v.get("html_url").and_then(|u| u.as_str()).unwrap_or("").to_string(), asset, file }))
}

fn downloads() -> PathBuf {
    crate::sys::exports_dir()
}

/// Downloads the update. Returns the file.
pub async fn download(http: &reqwest::Client, a: &Available) -> Result<PathBuf> {
    let bytes = http.get(&a.asset).timeout(std::time::Duration::from_secs(600)).send().await?.error_for_status()?.bytes().await?;
    if bytes.len() < 500_000 {
        bail!("the download looks wrong ({} bytes)", bytes.len());
    }
    let dir = if cfg!(windows) { std::env::temp_dir() } else { downloads() };
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(&a.file);
    std::fs::write(&path, &bytes)?;
    Ok(path)
}

/// Starts installing what `download` fetched. On Windows the caller must quit
/// right after, so the installer can replace the running program.
pub fn install(path: &std::path::Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let me = std::env::current_exe()?;
        // wait for this AxeMobile to close, install, start the new one
        let script = format!(
            "ping -n 4 127.0.0.1 >nul & \"{}\" --quiet & start \"\" \"{}\"",
            path.display(),
            me.display()
        );
        std::process::Command::new("cmd")
            .args(["/c", &script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(|e| anyhow!("couldn't start the installer: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn()?;
        Ok(())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_right_file() {
        let names: Vec<String> = ["AxeMobile-Setup-2.5.0.exe", "AxeMobile-2.5.0-macOS.dmg", "axemobile_2.5.0-1_amd64.deb", "axemobile-2.5.0-linux-x86_64.tar.gz"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let got = wanted_asset("2.5.0", &names).unwrap();
        if cfg!(windows) {
            assert_eq!(got, "AxeMobile-Setup-2.5.0.exe");
        }
        assert!(wanted_asset("2.6.0", &names[..1]).is_none() || !cfg!(windows));
    }
}
