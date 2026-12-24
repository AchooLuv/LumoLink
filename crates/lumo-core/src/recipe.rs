use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::media::{self, encode_jpeg};
use crate::Core;

const LIST_URL: &str = "https://api.user.cwp.imagingcloud.nikon.com.cn/bff/recipe/release";
const DETAIL_URL: &str = "https://api.user.ir.imagingcloud.nikon.com.cn/publicrecipe/0000000000000001/";
const BOOK_ID: &str = "01HXDNNTHY1AZ6RVMMXSXY3BTK";
const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 14) NikonLink";
const ORIGIN: &str = "https://imagingcloud.nikon.com.cn";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub camera: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub cover_url: String,
    #[serde(default)]
    pub params: HashMap<String, String>,
    #[serde(default)]
    pub params_loaded: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct CatalogFile {
    #[serde(default)]
    recipes: Vec<Recipe>,
}

fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(25))
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn catalog_path(core: &Core) -> std::path::PathBuf {
    core.paths.recipe_dir.join("catalog.json")
}

fn load_cached(core: &Core) -> Option<Vec<Recipe>> {
    let text = std::fs::read_to_string(catalog_path(core)).ok()?;
    let parsed: CatalogFile = serde_json::from_str(&text).ok()?;
    Some(parsed.recipes)
}

fn save_cached(core: &Core, recipes: &[Recipe]) -> Result<(), String> {
    let file = CatalogFile {
        recipes: recipes.to_vec(),
    };
    let text = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    std::fs::write(catalog_path(core), text).map_err(|e| e.to_string())
}

fn cache_is_stale(core: &Core) -> bool {
    let Ok(meta) = std::fs::metadata(catalog_path(core)) else {
        return true;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    modified
        .elapsed()
        .map(|d| d > Duration::from_secs(24 * 3600))
        .unwrap_or(false)
}

async fn fetch_list(previous: Option<Vec<Recipe>>) -> Result<Vec<Recipe>, String> {
    let http = client()?;
    let body = serde_json::json!({
        "ownerUserId": "nikon",
        "bookId": BOOK_ID,
        "sortType": 0,
        "lang_code": "zhCn",
        "country": "CN",
    });
    let resp = http
        .post(LIST_URL)
        .header("Origin", ORIGIN)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("云创服务返回 {}", resp.status()));
    }
    let root: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let array = root
        .get("recipe")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "云创目录格式异常".to_string())?;

    let prev: HashMap<String, Recipe> = previous
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.id.clone(), r))
        .collect();

    let mut out = Vec::with_capacity(array.len());
    for item in array {
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        if id.is_empty() {
            continue;
        }
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let author = name
            .rsplit_once(" by ")
            .map(|(_, a)| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| "Nikon".to_string());
        let display_name = name
            .rsplit_once(" by ")
            .map(|(n, _)| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| name.trim().to_string());
        let camera = item
            .get("picture_controll_name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let date = item
            .get("public_date")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .chars()
            .take(10)
            .collect();
        let cover_url = item
            .get("img")
            .and_then(|v| v.get("url"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let (params, params_loaded) = match prev.get(&id) {
            Some(old) if !old.params.is_empty() || old.params_loaded => (old.params.clone(), old.params_loaded),
            _ => (HashMap::new(), false),
        };
        out.push(Recipe {
            id,
            name,
            display_name,
            camera,
            author,
            date,
            cover_url,
            params,
            params_loaded,
        });
    }
    Ok(out)
}

pub async fn list_recipes(core: &Arc<Core>, refresh: bool) -> Result<Vec<Recipe>, String> {
    let cached = load_cached(core);
    let stale = cache_is_stale(core);
    if !refresh && cached.is_some() && !stale {
        return Ok(cached.unwrap_or_default());
    }
    match fetch_list(cached.clone()).await {
        Ok(list) => {
            if list.is_empty() {
                return cached.ok_or_else(|| "云创目录为空".to_string());
            }
            let _ = save_cached(core, &list);
            Ok(list)
        }
        Err(e) => cached.ok_or(e),
    }
}

pub async fn ensure_params(core: &Arc<Core>, recipe_id: &str) -> Result<HashMap<String, String>, String> {
    let Some(mut catalog) = load_cached(core) else {
        return Err("配方目录尚未加载".into());
    };
    let Some(recipe) = catalog.iter().find(|r| r.id == recipe_id) else {
        return Err("配方不存在".into());
    };
    if recipe.params_loaded {
        return Ok(recipe.params.clone());
    }

    let http = client()?;
    let url = format!("{DETAIL_URL}{recipe_id}?sortType=0&isPagenation=false");
    let resp = http
        .get(&url)
        .header("Origin", ORIGIN)
        .send()
        .await
        .map_err(|e| format!("请求配方参数失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("云创服务返回 {}", resp.status()));
    }
    let root: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut params = HashMap::new();
    if let Some(pc) = root.get("pictureControl").and_then(|v| v.as_object()) {
        for (k, v) in pc {
            let value = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => continue,
            };
            params.insert(k.clone(), value);
        }
    }

    if let Some(recipe) = catalog.iter_mut().find(|r| r.id == recipe_id) {
        recipe.params = params.clone();
        recipe.params_loaded = true;
    }
    let _ = save_cached(core, &catalog);
    Ok(params)
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

pub async fn recipe_cover(core: &Arc<Core>, recipe_id: &str) -> Result<Vec<u8>, String> {
    let safe = sanitize_id(recipe_id);
    if safe.is_empty() {
        return Err("invalid id".into());
    }
    let file = core.paths.recipe_covers_dir.join(format!("{safe}.jpg"));
    if let Ok(bytes) = tokio::fs::read(&file).await {
        return Ok(bytes);
    }
    let cover_url = load_cached(core)
        .and_then(|list| list.into_iter().find(|r| r.id == recipe_id))
        .map(|r| r.cover_url)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| "no cover".to_string())?;
    let http = client()?;
    let resp = http
        .get(&cover_url)
        .header("Origin", ORIGIN)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err("cover fetch failed".into());
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
    let _ = tokio::fs::write(&file, &bytes).await;
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Filter emulation (port of NikonLink's RecipeFilter.kt)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct RecipeParams {
    pub saturation: f32,
    pub clarity: f32,
    pub sharpening: f32,
    pub middle_sharp: f32,
    pub contrast: f32,
    pub highlight: f32,
    pub shadow: f32,
    pub white_level: f32,
    pub black_level: f32,
    pub brightness: f32,
    pub hue: Option<f32>,
    pub morning: bool,
}

fn first_number(s: &str) -> Option<f32> {
    let bytes = s.as_bytes();
    let mut start: Option<usize> = None;
    let mut end = 0usize;
    for (i, ch) in s.char_indices() {
        let b = bytes[i];
        if b.is_ascii_digit() || (b == b'.' && start.is_some()) || (b == b'-' && start.is_none()) {
            if start.is_none() {
                start = Some(i);
            }
            end = i + ch.len_utf8();
        } else if start.is_some() {
            break;
        }
    }
    start.and_then(|st| s[st..end].parse::<f32>().ok())
}

fn value(params: &HashMap<String, String>, key: &str) -> Option<f32> {
    let raw = params.get(key)?.trim();
    if raw == "-" || raw.eq_ignore_ascii_case("gamma") {
        return None;
    }
    first_number(raw)
}

impl RecipeParams {
    pub fn from_map(params: &HashMap<String, String>) -> Self {
        let v = |key: &str| value(params, key).map(|x| x.clamp(-100.0, 100.0)).unwrap_or(0.0);
        let base = params.get("baseName").map(|s| s.to_uppercase()).unwrap_or_default();
        Self {
            saturation: v("saturation"),
            clarity: v("clarity"),
            sharpening: value(params, "sharpening").map(|x| x.clamp(0.0, 100.0)).unwrap_or(0.0),
            middle_sharp: v("middleRangeSharp"),
            contrast: v("contrast"),
            highlight: v("highlight"),
            shadow: v("shadow"),
            white_level: v("whiteLevel"),
            black_level: v("blackLevel"),
            brightness: v("brightness"),
            hue: value(params, "hue"),
            morning: base.contains("MORNING"),
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn build_luts(p: &RecipeParams) -> [[u8; 256]; 3] {
    let contrast_scale = p.contrast / 100.0 * 0.82;
    let midtone_contrast = p.clarity * 0.010 + p.middle_sharp * 0.004;
    let shadow_amount = p.shadow / 100.0 * 0.20;
    let highlight_amount = p.highlight / 100.0 * 0.20;
    let black_amount = p.black_level / 100.0 * 0.14;
    let white_amount = p.white_level / 100.0 * 0.14;
    let brightness_amount = p.brightness / 100.0 * 0.12;
    let (r_gain, g_gain, b_gain, lift) = if p.morning {
        (1.045f32, 1.0f32, 0.955f32, 0.012f32)
    } else {
        (1.0, 1.0, 1.0, 0.0)
    };

    let mut luts = [[0u8; 256]; 3];
    for i in 0..256usize {
        let mut x = i as f32 / 255.0;
        let shadow_mask = 1.0 - smoothstep(0.0, 0.68, x);
        let highlight_mask = smoothstep(0.32, 1.0, x);
        x += shadow_amount * shadow_mask;
        x += highlight_amount * highlight_mask;
        x += black_amount * (1.0 - smoothstep(0.0, 0.38, x));
        x += white_amount * smoothstep(0.62, 1.0, x);
        x += brightness_amount;
        x = 0.5 + (x - 0.5) * (1.0 + contrast_scale + midtone_contrast);
        let t = x.clamp(0.0, 1.0);
        luts[0][i] = ((t * r_gain + lift).clamp(0.0, 1.0) * 255.0) as u8;
        luts[1][i] = ((t * g_gain + lift).clamp(0.0, 1.0) * 255.0) as u8;
        luts[2][i] = ((t * b_gain + lift).clamp(0.0, 1.0) * 255.0) as u8;
    }
    luts
}

pub fn apply_recipe(src: &image::RgbImage, p: &RecipeParams, strength: f32) -> image::RgbImage {
    let (w, h) = src.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let n = wu * hu;
    let src_raw = src.as_raw();
    let row_bytes = wu * 3;

    // Color matrix: saturation, then hue rotation around the R axis (Android ColorMatrix.setRotate(0, hue)).
    let s = (1.0 + p.saturation / 100.0).clamp(0.0, 2.0);
    let matrix_needed = p.saturation != 0.0 || p.hue.is_some_and(|h| h != 0.0);
    let mat: Option<[[f32; 3]; 3]> = if matrix_needed {
        let lr = 0.213f32;
        let lg = 0.715f32;
        let lb = 0.072f32;
        let sat = [
            [lr * (1.0 - s) + s, lg * (1.0 - s), lb * (1.0 - s)],
            [lr * (1.0 - s), lg * (1.0 - s) + s, lb * (1.0 - s)],
            [lr * (1.0 - s), lg * (1.0 - s), lb * (1.0 - s) + s],
        ];
        if let Some(hue) = p.hue.filter(|h| *h != 0.0) {
            let (sin, cos) = hue.to_radians().sin_cos();
            let hm = [[1.0f32, 0.0, 0.0], [0.0, cos, -sin], [0.0, sin, cos]];
            let mut out = [[0.0f32; 3]; 3];
            for (i, row) in out.iter_mut().enumerate() {
                for (j, cell) in row.iter_mut().enumerate() {
                    *cell = (0..3).map(|k| hm[i][k] * sat[k][j]).sum();
                }
            }
            Some(out)
        } else {
            Some(sat)
        }
    } else {
        None
    };

    let luts = build_luts(p);
    let mut tmp = vec![0u8; n * 3];

    tmp.par_chunks_mut(row_bytes)
        .enumerate()
        .for_each(|(y, out_row)| {
            let src_row = &src_raw[y * row_bytes..(y + 1) * row_bytes];
            for x in 0..wu {
                let (r, g, b) = (
                    src_row[x * 3] as f32,
                    src_row[x * 3 + 1] as f32,
                    src_row[x * 3 + 2] as f32,
                );
                let (r2, g2, b2) = match &mat {
                    Some(m) => (
                        (m[0][0] * r + m[0][1] * g + m[0][2] * b).clamp(0.0, 255.0).round() as u8,
                        (m[1][0] * r + m[1][1] * g + m[1][2] * b).clamp(0.0, 255.0).round() as u8,
                        (m[2][0] * r + m[2][1] * g + m[2][2] * b).clamp(0.0, 255.0).round() as u8,
                    ),
                    None => (src_row[x * 3], src_row[x * 3 + 1], src_row[x * 3 + 2]),
                };
                out_row[x * 3] = luts[0][r2 as usize];
                out_row[x * 3 + 1] = luts[1][g2 as usize];
                out_row[x * 3 + 2] = luts[2][b2 as usize];
            }
        });

    let sharpen = (p.sharpening * 0.010 + p.clarity * 0.008 + p.middle_sharp * 0.004).clamp(0.0, 0.5);
    let mut out_raw = vec![0u8; n * 3];
    if sharpen > 0.01 {
        let (wi, hi) = (w as i64, h as i64);
        out_raw
            .par_chunks_mut(row_bytes)
            .enumerate()
            .for_each(|(y, out_row)| {
                let yi = y as i64;
                let y0 = (yi - 1).max(0);
                let y1 = (yi + 1).min(hi - 1);
                for x in 0..wu {
                    let xi = x as i64;
                    let x0 = (xi - 1).max(0);
                    let x1 = (xi + 1).min(wi - 1);
                    let count = 3 * (x1 - x0 + 1);
                    let (mut rr, mut gg, mut bb) = (0i32, 0i32, 0i32);
                    for yy in y0..=y1 {
                        for xx in x0..=x1 {
                            let idx = ((yy * wi + xx) * 3) as usize;
                            rr += tmp[idx] as i32;
                            gg += tmp[idx + 1] as i32;
                            bb += tmp[idx + 2] as i32;
                        }
                    }
                    let idx = ((yi * wi + xi) * 3) as usize;
                    let (r, g, b) = (tmp[idx] as f32, tmp[idx + 1] as f32, tmp[idx + 2] as f32);
                    let avg = count as f32;
                    let nr = (r + (r - rr as f32 / avg) * sharpen).clamp(0.0, 255.0) as u8;
                    let ng = (g + (g - gg as f32 / avg) * sharpen).clamp(0.0, 255.0) as u8;
                    let nb = (b + (b - bb as f32 / avg) * sharpen).clamp(0.0, 255.0) as u8;
                    out_row[x * 3] = nr;
                    out_row[x * 3 + 1] = ng;
                    out_row[x * 3 + 2] = nb;
                }
            });
    } else {
        out_raw.copy_from_slice(&tmp);
    }

    let strength = strength.clamp(0.0, 1.0);
    if strength < 0.999 {
        let st = strength;
        for i in 0..n * 3 {
            let a = src_raw[i] as f32;
            let b = out_raw[i] as f32;
            out_raw[i] = (a + (b - a) * st).clamp(0.0, 255.0).round() as u8;
        }
    }
    image::RgbImage::from_raw(w, h, out_raw).expect("recipe buffer size")
}

pub async fn render_bytes(
    core: &Arc<Core>,
    item_id: i64,
    recipe_id: &str,
    strength: f32,
    size: u32,
) -> Result<Vec<u8>, String> {
    let mut params_map = load_cached(core)
        .and_then(|list| list.into_iter().find(|r| r.id == recipe_id))
        .filter(|r| r.params_loaded)
        .map(|r| r.params);
    if params_map.is_none() {
        params_map = Some(ensure_params(core, recipe_id).await?);
    }
    let params = RecipeParams::from_map(&params_map.unwrap_or_default());
    let proxy = media::proxy_rgb(core, item_id, size.clamp(512, 2560)).await?;
    let strength = strength.clamp(0.0, 100.0) / 100.0;
    tokio::task::spawn_blocking(move || {
        let out = apply_recipe(&proxy, &params, strength);
        encode_jpeg(&out, 88)
    })
    .await
    .map_err(|e| e.to_string())
}

pub async fn export_bytes(
    core: &Arc<Core>,
    item_id: i64,
    recipe_id: &str,
    strength: f32,
) -> Result<Vec<u8>, String> {
    let mut params_map = load_cached(core)
        .and_then(|list| list.into_iter().find(|r| r.id == recipe_id))
        .filter(|r| r.params_loaded)
        .map(|r| r.params);
    if params_map.is_none() {
        params_map = Some(ensure_params(core, recipe_id).await?);
    }
    let params = RecipeParams::from_map(&params_map.unwrap_or_default());
    let item = crate::catalog::get_item(core, item_id).ok_or_else(|| "图片不存在".to_string())?;
    let strength = strength.clamp(0.0, 100.0) / 100.0;
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let img = media::decode_image_rgb(std::path::Path::new(&item.path))?;
        let out = apply_recipe(&img, &params, strength);
        Ok(encode_jpeg(&out, 92))
    })
    .await
    .map_err(|e| e.to_string())?
}
