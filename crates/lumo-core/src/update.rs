use serde::Serialize;
use std::time::Duration;

const REPO: &str = "AchooLuv/LumoLink";
const UA: &str = "LumoLink";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub has_update: bool,
    pub url: String,
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn parse_ver(v: &str) -> (u64, u64, u64) {
    let s = v.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

fn up_to_date(current: &str) -> UpdateInfo {
    UpdateInfo {
        current: current.to_string(),
        latest: current.to_string(),
        has_update: false,
        url: format!("https://github.com/{REPO}/releases"),
    }
}

pub async fn check(current: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(UA)
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=10");
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("无法连接 GitHub：{e}"))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(up_to_date(current));
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 HTTP {}", resp.status().as_u16()));
    }

    let releases: Vec<Release> = resp.json().await.map_err(|e| format!("解析版本信息失败：{e}"))?;
    let Some(rel) = releases.into_iter().find(|r| !r.draft && !r.prerelease) else {
        return Ok(up_to_date(current));
    };

    let latest = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = parse_ver(&latest) > parse_ver(current);
    Ok(UpdateInfo {
        current: current.to_string(),
        latest,
        has_update,
        url: rel.html_url,
    })
}
