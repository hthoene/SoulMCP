//! Fetches a plugin from a site that the owner of the server has allowed.

use std::sync::Arc;
use std::time::Duration;

use soulkit_server::sdk::warn;
use soulkit_web::{Address, BadAddress, Bounds, Client, WebError};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::files::change::Staged;

/// The time for all of it. The agent waits.
const TIME: Duration = Duration::from_secs(45);
/// The port of https.
const PORT: u16 = 443;

/// Reads an address, and refuses one that is not on the list.
pub fn allowed(sites: &[String], text: &str) -> Result<Address, String> {
    let address = Address::parse(text.trim()).map_err(|why| {
        let why = match why {
            BadAddress::NotHttps => "it has to begin with https://",
            BadAddress::User => "it may name no user",
            BadAddress::Long(_) => "it is too long",
            BadAddress::Odd(_) => "it has a letter in it that does not belong there",
            BadAddress::Host => "it needs the full name of a server",
        };
        format!("This is no address to fetch a plugin from: {why}.")
    })?;
    let path = address.path().split('?').next().unwrap_or_default();
    let small = path.to_ascii_lowercase();
    // What one program takes as a part of a name and another one as a way up.
    let is_odd = ["%2e", "%2f", "%5c", "%25", "//"]
        .iter()
        .any(|odd| small.contains(odd))
        || path.split('/').any(|part| part == "." || part == "..");
    let is_it = |site: &String| {
        let site = site.trim().trim_end_matches('/');
        let (host, below) = site.split_once('/').unwrap_or((site, ""));
        let rest = path.trim_start_matches('/').strip_prefix(below);
        let is_below = rest.is_some_and(|rest| below.is_empty() || rest.starts_with('/'));
        address.host() == host.to_ascii_lowercase() && address.port() == PORT && is_below
    };
    // Whoever opens a pull request has files below the address of a project there, too. Those of a
    // release come from the project itself.
    let is_release = || {
        let parts: Vec<_> = path.split('/').skip(3).collect();
        matches!(
            parts[..],
            ["releases", "download", _, _] | ["releases", "latest", "download", _]
        )
    };
    if address.host() == "github.com" && !is_release() {
        return Err("From github.com plugins come only out of releases: \
             https://github.com/<owner>/<project>/releases/download/<version>/<file>."
            .to_owned());
    }
    if is_odd || !sites.iter().any(is_it) {
        return Err(if sites.is_empty() {
            "This server fetches no plugins: plugins.sites in the settings of SoulMCP is empty. A \
             person can put the file on the server; then give its path as file."
                .to_owned()
        } else {
            format!(
                "Plugins may only come from {} (plugins.sites in the settings of SoulMCP). A person can \
                 add a site, or put the file on the server; then give its path as file.",
                sites.join(", ")
            )
        });
    }
    Ok(address)
}

/// Fetches a file.
pub fn fetch(call: &Call<'_>, from: &Address) -> Result<Staged, Stop> {
    let size = call.settings().plugins.size_mb;
    let bounds = Bounds {
        bytes: size * 1_000_000,
        time: TIME,
        // Sites keep their files elsewhere, GitHub for one.
        goes_elsewhere: true,
        certificates: None,
        stop: Arc::default(),
    };
    // It tells no server who asks.
    let client = Client::new("SoulMCP", |why| warn!("{why}"));
    Staged::new(|file| {
        let mut is_over = false;
        let stop = Arc::clone(&bounds.stop);
        let fetched = client.fetch(from, &bounds, file, &mut |_| {
            if !is_over && call.go_on().is_err() {
                is_over = true;
                stop.stop();
            }
        });
        call.go_on()?;
        fetched.map_err(|why| {
            let host = from.host();
            Stop::Refused(match why {
                WebError::Unreachable => format!("{host} cannot be reached from this server."),
                WebError::Certificate => {
                    format!("{host} does not prove that it is {host}, so nothing was fetched.")
                }
                WebError::Redirect => format!("{host} sends on to where nothing may be fetched."),
                WebError::Status(number) => {
                    format!("{host} answers with {number} instead of a file. Is the address right?")
                }
                WebError::TooLarge => format!(
                    "The file has more than {size} MB (plugins.size-mb in the settings of SoulMCP)."
                ),
                WebError::TimedOut => format!("{host} takes too long."),
                WebError::Cut => format!("The answer of {host} ends too early. Try again."),
                WebError::Stopped => "It was stopped.".to_owned(),
                WebError::Disk(error) => {
                    return Stop::Failed(format!("The file cannot be written: {error}."));
                }
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_come_only_from_sites_on_the_list() {
        let sites = ["cdn.example.com", "example.org/team"].map(str::to_owned);
        let may = |text: &str| allowed(&sites, text).is_ok();
        assert!(may("https://cdn.example.com/a/b.jar?x=1"));
        assert!(may("https://example.org/team/plugin/releases/a.soul"));
        for bad in [
            "http://cdn.example.com/a.jar",
            "https://cdn.example.com:8443/a.jar",
            "https://example.com/a.jar",
            "https://cdn.example.com.bad.net/a.jar",
            "https://example.org/teams/a.jar",
            "https://example.org/other/a.jar",
            "https://example.org/team/../other/a.jar",
            "https://example.org/team/%2e%2E/other/a.jar",
            "https://example.org/team%2fother/a.jar",
            "https://example.org//team/a.jar",
        ] {
            assert!(!may(bad), "{bad}");
        }
        assert!(allowed(&[], "https://cdn.example.com/a.jar").is_err());
        let sites = ["github.com/team".to_owned()];
        let may = |path: &str| allowed(&sites, &format!("https://github.com/{path}")).is_ok();
        assert!(may("team/shop/releases/download/v1/shop.soul"));
        assert!(may("team/shop/releases/latest/download/shop.soul"));
        for bad in [
            "team/shop/raw/refs/pull/1/head/shop.soul",
            "team/shop/files/1/shop.soul",
            "other/shop/releases/download/v1/shop.soul",
            "team/releases/download/v1/shop.soul",
        ] {
            assert!(!may(bad), "{bad}");
        }
    }
}
