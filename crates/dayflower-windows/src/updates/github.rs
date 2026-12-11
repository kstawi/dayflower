// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Follows the source of Velopack (https://github.com/velopack/velopack: GithubSource and GitBase, C# and Rust, 1.2.161),
// Copyright (c) 2021 Caelan Sayler and Copyright (c) 2024 Velopack Ltd., under the MIT License; see
// THIRD-PARTY-NOTICES.md.

//! Updates from GitHub Releases through WinHTTP (decided 2026-12-11), as the C# app's Velopack `GithubSource` finds
//! them: the newest 10 releases without pre-releases, each release's `releases.<channel>.json`, and the packages it
//! lists, downloaded from the release they came with.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use serde_json::Value;
use velopack::bundle::Manifest;
use velopack::sources::UpdateSource;
use velopack::{Error, VelopackAsset, VelopackAssetFeed};

use dayflower_google::ProxySetting;

use crate::winhttp;

/// GitHub's releases of one repository on github.com, without pre-releases and without an access token, as the C#
/// app asks for them.
pub(crate) struct GithubOverWinHttp {
    /// `https://api.github.com/repos/<owner>/<repository>/releases?per_page=10&page=1`.
    releases: String,
    /// Where each package of the last feed is downloaded from, by file name: the newest release whose feed lists it
    /// (as Velopack picks the entry, and C#'s `GitBaseAsset` keeps its release), or why it can't be.
    downloads: Mutex<HashMap<String, Result<String, String>>>,
    /// The proxy: the environment's or Windows' settings ([`ProxySetting::from_environment`], read when made).
    proxy: ProxySetting,
}

/// A release as GitHub's API lists it, with the parts Velopack reads.
struct Release {
    name: String,
    prerelease: bool,
    published_at: Option<String>,
    /// (name, browser address).
    assets: Vec<(String, Option<String>, Option<String>)>,
}

impl GithubOverWinHttp {
    /// For `https://github.com/<owner>/<repository>`.
    pub(crate) fn new(repository: &str) -> Self {
        let path = repository
            .trim_end_matches('/')
            .strip_prefix("https://github.com")
            .unwrap_or_default();
        Self {
            releases: format!("https://api.github.com/repos{path}/releases?per_page=10&page=1"),
            downloads: Mutex::new(HashMap::new()),
            proxy: ProxySetting::from_environment(),
        }
    }

    /// The newest releases first (by when they were published; unpublished ones last), pre-releases left out.
    fn releases(&self) -> Result<Vec<Release>, Error> {
        let json = download_text(
            &self.proxy,
            &self.releases,
            "application/vnd.github.v3+json",
        )?;
        Ok(newest_first(serde_json::from_str(&json)?))
    }
}

/// GitHub's list of releases, the newest first by when they were published (unpublished ones last), without
/// pre-releases.
fn newest_first(list: Value) -> Vec<Release> {
    let mut releases: Vec<Release> = list
        .as_array()
        .map(|list| list.iter().map(Release::from_json).collect())
        .unwrap_or_default();
    releases.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    releases.retain(|r| !r.prerelease);
    releases
}

impl Release {
    fn from_json(release: &Value) -> Self {
        let text = |value: &Value, field: &str| {
            value.get(field).and_then(Value::as_str).map(str::to_owned)
        };
        Self {
            name: text(release, "name").unwrap_or_default(),
            prerelease: release
                .get("prerelease")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            published_at: text(release, "published_at"),
            assets: release
                .get("assets")
                .and_then(Value::as_array)
                .map(|assets| {
                    assets
                        .iter()
                        .filter_map(|a| {
                            Some((
                                text(a, "name")?,
                                text(a, "browser_download_url"),
                                text(a, "url"),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Where an asset of this release is downloaded from: its browser address (no access token is used), else its API
    /// address; C#'s `GetAssetUrlFromName`, with its messages.
    fn asset_url(&self, asset: &str) -> Result<String, String> {
        if self.assets.is_empty() {
            return Err(format!(
                "No assets found in GitHub Release '{}'.",
                self.name
            ));
        }
        let (_, browser, api) = self
            .assets
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(asset))
            .ok_or_else(|| {
                format!(
                    "Could not find asset called '{asset}' in GitHub Release '{}'.",
                    self.name
                )
            })?;
        browser
            .clone()
            .or_else(|| api.clone())
            .ok_or_else(|| "Could not find a valid asset url for the specified asset.".to_owned())
    }
}

impl UpdateSource for GithubOverWinHttp {
    /// Every release's feed for the channel, merged. A release without one is skipped; one that can't be downloaded
    /// or read fails the check, as in C# (Velopack's Rust source would skip it).
    fn get_release_feed(
        &self,
        channel: &str,
        _app: &Manifest,
        _staged_user_id: &str,
    ) -> Result<VelopackAssetFeed, Error> {
        let feed_name = format!("releases.{channel}.json");
        let mut assets = Vec::new();
        let mut downloads = HashMap::new();
        for release in self.releases()? {
            let Ok(url) = release.asset_url(&feed_name) else {
                continue;
            };
            let json = download_text(&self.proxy, &url, "application/octet-stream")?;
            let feed: VelopackAssetFeed = serde_json::from_str(&json)?;
            for asset in feed.Assets {
                downloads
                    .entry(asset.FileName.clone())
                    .or_insert_with(|| release.asset_url(&asset.FileName));
                assets.push(asset);
            }
        }
        *self
            .downloads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = downloads;
        Ok(VelopackAssetFeed { Assets: assets })
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), Error> {
        let url = self
            .downloads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&asset.FileName)
            .cloned()
            .ok_or_else(|| {
                Error::Other(format!(
                    "'{}' isn't in the last feed from GitHub.",
                    asset.FileName
                ))
            })?
            .map_err(Error::Other)?;
        let mut file = File::create(local_file)?;
        let (mut written, mut reported) = (0u64, 0i16);
        winhttp::get(
            &self.proxy,
            &url,
            &[("Accept", "application/octet-stream")],
            |chunk, length| {
                file.write_all(chunk).map_err(|e| e.to_string())?;
                written += chunk.len() as u64;
                // In steps of 5 %, as Velopack reports it.
                if let (Some(total), Some(progress)) = (length.filter(|&t| t > 0), &progress) {
                    let percent = i16::try_from(written * 20 / total * 5).unwrap_or(100);
                    if percent > reported {
                        reported = percent;
                        let _ = progress.send(percent);
                    }
                }
                Ok(())
            },
        )
        .map_err(Error::Other)?;
        file.flush()?;
        Ok(())
    }
}

/// A text answer, without a byte-order mark.
fn download_text(proxy: &ProxySetting, url: &str, accept: &str) -> Result<String, Error> {
    let mut body = Vec::new();
    winhttp::get(proxy, url, &[("Accept", accept)], |chunk, _| {
        body.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(Error::Other)?;
    let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&body);
    String::from_utf8(body.to_vec()).map_err(|e| Error::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(value: &str) -> Release {
        Release::from_json(&serde_json::from_str(value).unwrap())
    }

    #[test]
    fn the_releases_address_is_githubs_api() {
        assert_eq!(
            GithubOverWinHttp::new("https://github.com/kstawi/dayflower").releases,
            "https://api.github.com/repos/kstawi/dayflower/releases?per_page=10&page=1"
        );
        assert_eq!(
            GithubOverWinHttp::new("https://github.com/kstawi/dayflower/").releases,
            "https://api.github.com/repos/kstawi/dayflower/releases?per_page=10&page=1"
        );
    }

    #[test]
    fn an_asset_is_downloaded_from_its_browser_address() {
        let r = release(
            r#"{"name": "0.8.0", "prerelease": false, "published_at": "2026-12-01T10:00:00Z", "assets": [
                {"name": "releases.win-x64.json", "url": "https://api.github.com/a/1",
                 "browser_download_url": "https://github.com/kstawi/dayflower/releases/download/0.8.0/releases.win-x64.json"},
                {"name": "Dayflower-0.8.0-full.nupkg", "url": "https://api.github.com/a/2"}]}"#,
        );
        assert_eq!(
            r.asset_url("RELEASES.WIN-X64.JSON").as_deref(),
            Ok("https://github.com/kstawi/dayflower/releases/download/0.8.0/releases.win-x64.json")
        );
        assert_eq!(
            r.asset_url("Dayflower-0.8.0-full.nupkg").as_deref(),
            Ok("https://api.github.com/a/2")
        );
        assert_eq!(
            r.asset_url("releases.win-arm64.json"),
            Err(
                "Could not find asset called 'releases.win-arm64.json' in GitHub Release '0.8.0'."
                    .to_owned()
            )
        );
        assert_eq!(
            release(r#"{"name": "x", "assets": []}"#).asset_url("a"),
            Err("No assets found in GitHub Release 'x'.".to_owned())
        );
    }

    #[test]
    fn newest_first_without_prereleases() {
        let list = serde_json::from_str(
            r#"[{"name": "old", "published_at": "2026-10-01T00:00:00Z", "assets": []},
                {"name": "draft", "published_at": null, "assets": []},
                {"name": "beta", "prerelease": true, "published_at": "2026-12-05T00:00:00Z", "assets": []},
                {"name": "new", "published_at": "2026-12-01T00:00:00Z", "assets": []}]"#,
        )
        .unwrap();
        let names: Vec<String> = newest_first(list).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["new", "old", "draft"]);
    }

    #[test]
    fn the_feed_and_packages_come_from_the_releases() {
        // Three releases, newest first: the newest has no feed for this channel and is skipped; the next two both list
        // the package, and it's downloaded from the newer of them, as Velopack picks its entry.
        let package = "PK-made-up-package";
        let feed = "\u{feff}{\"Assets\": [{\"PackageId\": \"DayflowerTest\", \"Version\": \"0.8.0\", \
                    \"Type\": \"Full\", \"FileName\": \"DayflowerTest-0.8.0-full.nupkg\", \"SHA1\": \"x\", \"Size\": 18}]}";
        let (port, server) = crate::winhttp::tests::serve(4, move |port, path| match path {
            "/releases" => format!(
                r#"[{{"name": "0.9.0", "published_at": "2026-12-10T00:00:00Z", "assets": [
                       {{"name": "releases.win-arm64.json", "browser_download_url": "http://127.0.0.1:{port}/no"}}]}},
                    {{"name": "0.8.1", "published_at": "2026-12-05T00:00:00Z", "assets": [
                       {{"name": "releases.win-x64.json", "browser_download_url": "http://127.0.0.1:{port}/feed-new"}},
                       {{"name": "DayflowerTest-0.8.0-full.nupkg", "browser_download_url": "http://127.0.0.1:{port}/pkg-new"}}]}},
                    {{"name": "0.8.0", "published_at": "2026-12-01T00:00:00Z", "assets": [
                       {{"name": "releases.win-x64.json", "browser_download_url": "http://127.0.0.1:{port}/feed-old"}},
                       {{"name": "DayflowerTest-0.8.0-full.nupkg", "browser_download_url": "http://127.0.0.1:{port}/pkg-old"}}]}}]"#
            ),
            "/feed-new" | "/feed-old" => feed.to_owned(),
            "/pkg-new" => package.to_owned(),
            other => panic!("asked for {other}"),
        });
        let source = GithubOverWinHttp {
            releases: format!("http://127.0.0.1:{port}/releases"),
            downloads: Mutex::new(HashMap::new()),
            proxy: ProxySetting::System,
        };
        let manifest = Manifest::default();
        let feed = source.get_release_feed("win-x64", &manifest, "").unwrap();
        assert_eq!(feed.Assets.len(), 2);
        assert_eq!(feed.Assets[0].Version, "0.8.0");
        let file = crate::test_support::TempPath::new("download", ".partial");
        let (sender, receiver) = std::sync::mpsc::channel();
        source
            .download_release_entry(&feed.Assets[0], &file, Some(sender))
            .unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), package);
        assert_eq!(receiver.try_iter().last(), Some(100));
        std::fs::remove_file(&file).unwrap();
        // A package not in the last feed isn't looked for elsewhere, as C# can't.
        let other = VelopackAsset {
            FileName: "Other.nupkg".to_owned(),
            ..VelopackAsset::default()
        };
        assert!(source.download_release_entry(&other, &file, None).is_err());
        assert_eq!(
            server.join().unwrap(),
            ["/releases", "/feed-new", "/feed-old", "/pkg-new"]
        );
    }

    #[test]
    fn a_feed_that_cant_be_read_fails_the_check() {
        // C# lets the error through; Velopack's Rust source would skip the release.
        let (port, server) = crate::winhttp::tests::serve(2, |port, path| match path {
            "/releases" => format!(
                r#"[{{"name": "0.8.0", "assets": [
                       {{"name": "releases.win-x64.json", "browser_download_url": "http://127.0.0.1:{port}/feed"}}]}}]"#
            ),
            _ => "not json".to_owned(),
        });
        let source = GithubOverWinHttp {
            releases: format!("http://127.0.0.1:{port}/releases"),
            downloads: Mutex::new(HashMap::new()),
            proxy: ProxySetting::System,
        };
        assert!(
            source
                .get_release_feed("win-x64", &Manifest::default(), "")
                .is_err()
        );
        server.join().unwrap();
    }

    #[test]
    fn a_feed_that_cant_be_downloaded_fails_the_check() {
        // C# lets the error through; Velopack's Rust source would skip the release.
        let (port, server) = crate::winhttp::tests::serve(2, |port, _| {
            format!(
                r#"[{{"name": "0.8.0", "assets": [
                       {{"name": "releases.win-x64.json", "browser_download_url": "http://127.0.0.1:{port}/missing"}}]}}]"#
            )
        });
        let source = GithubOverWinHttp {
            releases: format!("http://127.0.0.1:{port}/releases"),
            downloads: Mutex::new(HashMap::new()),
            proxy: ProxySetting::System,
        };
        assert!(
            source
                .get_release_feed("win-x64", &Manifest::default(), "")
                .is_err()
        );
        server.join().unwrap();
    }
}
