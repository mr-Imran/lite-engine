//! What GitHub says about the newest release, and whether it is newer than this one.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Only files of this project are ever loaded, whatever an answer says.
const HOME: &str = "https://github.com/mr-imran/lite-engine/releases/";
pub const LATEST: &str = "https://api.github.com/repos/mr-Imran/lite-engine/releases/latest";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// The first lines about what is new.
    pub news: Vec<String>,
    pub setup: Option<Setup>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub address: String,
    pub size: u64,
    /// In small hex letters. Without it nothing is loaded.
    pub sha256: String,
}

/// The three numbers of a version. One that is still being tried is never offered.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().trim_start_matches(['v', 'V']).split('.');
    let mut next = || parts.next().map_or(Some(0), |part| part.parse().ok());
    let numbers = [next()?, next()?, next()?];
    parts.next().is_none().then_some(numbers)
}

pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(new), Some(own)) if new > own)
}

fn ours(address: &str) -> bool {
    address.get(..HOME.len()).is_some_and(|start| start.eq_ignore_ascii_case(HOME)) && !address.contains("..")
}

/// The points of a text in Markdown, without its signs.
fn news(text: &str) -> Vec<String> {
    let points = text.lines().filter_map(|line| line.trim().strip_prefix(['-', '*'])?.strip_prefix(' '));
    points.map(|line| line.replace(['*', '`'], "").trim().chars().take(160).collect()).filter(|line: &String| !line.is_empty()).take(6).collect()
}

/// Reads the answer of GitHub to [`LATEST`].
pub fn read(answer: &[u8]) -> Option<Release> {
    let answer: Value = serde_json::from_slice(answer).ok()?;
    let text = |value: &Value, name: &str| value[name].as_str().map(str::to_owned);
    if answer["draft"] == true || answer["prerelease"] == true {
        return None;
    }
    let version = text(&answer, "tag_name")?.trim_start_matches(['v', 'V']).to_owned();
    numbers(&version)?;
    let page = text(&answer, "html_url").filter(|page| ours(page))?;
    let setup = answer["assets"].as_array().into_iter().flatten().find_map(|file| {
        let sha256 = text(file, "digest")?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let good = sha256.len() == 64 && sha256.bytes().all(|letter| letter.is_ascii_hexdigit());
        let address = text(file, "browser_download_url").filter(|address| ours(address) && address.ends_with("-Setup.exe"))?;
        good.then_some(Setup { address, size: file["size"].as_u64()?, sha256 })
    });
    Some(Release { version, page, news: news(answer["body"].as_str().unwrap_or_default()), setup })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbers_and_not_letters() {
        assert!(is_newer("4.10.0", "4.9.3") && is_newer("v4.1", "4.0.9") && is_newer("5", "4.9.9"));
        assert!(!is_newer("4.0.0", "4.0.0") && !is_newer("3.9.9", "4.0.0"));
        assert!(!is_newer("4.1.0-beta", "4.0.0") && !is_newer("", "4.0.0") && !is_newer("4.0.0.1", "4.0.0"));
    }

    fn answer(address: &str, digest: &str) -> Vec<u8> {
        serde_json::json!({
            "tag_name": "v4.1.0", "html_url": "https://github.com/mr-Imran/lite-engine/releases/tag/v4.1.0", "draft": false, "prerelease": false,
            "body": "## New\r\n\r\n- **Weather** for the desktop\r\n- `F5` works\r\ntext\r\n",
            "assets": [{"browser_download_url": "https://github.com/mr-Imran/lite-engine/releases/download/v4.1.0/LiteEngine-4.1.0.zip", "size": 1, "digest": digest},
                       {"browser_download_url": address, "size": 9, "digest": digest}]
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn only_a_setup_of_this_project_with_a_checksum_is_taken() {
        let good = "https://github.com/mr-Imran/lite-engine/releases/download/v4.1.0/LiteEngine-4.1.0-Setup.exe";
        let sum = format!("sha256:{}", "Ab".repeat(32));
        let release = read(&answer(good, &sum)).unwrap();
        assert_eq!((release.version.as_str(), release.news), ("4.1.0", vec!["Weather for the desktop".to_owned(), "F5 works".to_owned()]));
        assert_eq!(release.setup, Some(Setup { address: good.into(), size: 9, sha256: "ab".repeat(32) }));
        for (address, digest) in [
            (good, "sha256:12"),
            (good, "md5:1"),
            ("https://github.com/someone/else/releases/download/v4.1.0/LiteEngine-4.1.0-Setup.exe", sum.as_str()),
            ("https://github.com/mr-imran/lite-engine/releases/../../else/x-Setup.exe", sum.as_str()),
            ("http://github.com/mr-Imran/lite-engine/releases/download/v4.1.0/a-Setup.exe", sum.as_str()),
        ] {
            assert_eq!(read(&answer(address, digest)).unwrap().setup, None, "{address} {digest}");
        }
        assert_eq!(read(b"{}"), None);
        assert_eq!(read(br#"{"tag_name":"v9.0.0","html_url":"https://github.com/mr-imran/lite-engine/releases/x","prerelease":true}"#), None);
    }
}
