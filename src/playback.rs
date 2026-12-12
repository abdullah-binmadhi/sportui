use anyhow::{Context, Result};
use reqwest::Url;
use std::process::Command;

pub fn browser_command() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    {
        Some("xdg-open")
    }
    #[cfg(target_os = "macos")]
    {
        Some("open")
    }
    #[cfg(target_os = "windows")]
    {
        Some("rundll32.exe")
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

pub fn open_official_page(url: &Url) -> Result<()> {
    let browser = browser_command().context("opening a system browser is unsupported")?;
    let mut command = Command::new(browser);
    #[cfg(target_os = "windows")]
    command.arg("url.dll,FileProtocolHandler");

    command
        .arg(url.as_str())
        .spawn()
        .context("launching the system browser")?;
    Ok(())
}
