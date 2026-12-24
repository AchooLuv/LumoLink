use std::process::Command;
use std::time::Duration;

use lumo_core::{accounts, catalog, dav, media, recipe, video, Core};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let media = std::env::var("LUMOLINK_SMOKE_MEDIA").unwrap_or_else(|_| "testdata".to_string());
    let data = std::env::var("LUMOLINK_SMOKE_DATA").unwrap_or_else(|_| "target/smoke-data".to_string());
    std::env::set_var("LUMOLINK_DATA_DIR", &data);
    let photos = format!("{media}/Photos");
    let photos_2024 = format!("{media}/Photos/2024");
    let videos = format!("{media}/Videos");
    let core = Core::init().await?;
    println!("base={}", core.base_url());

    let r1 = catalog::add_root(&core, "image", &photos, 5)?;
    println!("added image root {} {}", r1.name, r1.id);
    println!(
        "overlap check: {:?}",
        catalog::add_root(&core, "image", &photos_2024, 5).err()
    );
    println!(
        "parent overlap check: {:?}",
        catalog::add_root(&core, "image", &media, 5).err()
    );
    // Same folder is allowed in the other scope.
    let rv = catalog::add_root(&core, "video", &videos, 5)?;
    println!("added video root {} {}", rv.name, rv.id);

    core.trigger_scan(r1.id);
    core.trigger_scan(rv.id);

    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let roots = catalog::list_roots(&core, "image")?;
        if roots[0].count >= 13 {
            break;
        }
    }
    let roots = catalog::list_roots(&core, "image")?;
    println!("image root count = {} (expect 13)", roots[0].count);

    let res = catalog::query_items(
        &core,
        &catalog::QueryParams {
            scope: "image".into(),
            root_ids: None,
            sort: Some("mtime".into()),
            search: None,
            offset: 0,
            limit: 50,
        },
    )?;
    println!("image query total={} items={}", res.total, res.items.len());
    for it in res.items.iter().take(4) {
        println!("  {} {}x{:?} rel={}", it.name, it.width.unwrap_or(0), it.height, it.rel_path);
    }
    let deep = res.items.iter().find(|i| i.name.contains("第五层"));
    println!("depth5 file present: {}", deep.is_some());
    println!(
        "depth6 file skipped: {}",
        !res.items.iter().any(|i| i.name.contains("第六层"))
    );
    println!(
        "search: {:?}",
        catalog::query_items(
            &core,
            &catalog::QueryParams {
                scope: "image".into(),
                root_ids: None,
                sort: None,
                search: Some("山谷".into()),
                offset: 0,
                limit: 10,
            },
        )?
        .items
        .iter()
        .map(|i| i.name.clone())
        .collect::<Vec<_>>()
    );

    let first = &res.items[0];
    let bytes = media::thumb_bytes(&core, first.id, 480).await?;
    println!("thumb bytes={} jpeg={}", bytes.len(), bytes[0] == 0xFF && bytes[1] == 0xD8);
    let bytes2 = media::thumb_bytes(&core, first.id, 480).await?;
    println!("thumb cached identical={}", bytes == bytes2);
    let proxy = media::proxy_bytes(&core, first.id, 2560).await?;
    println!("proxy bytes={}", proxy.len());
    let detail = media::image_detail(&core, first.id)?;
    println!("detail file_rows={} camera_rows={}", detail.file_rows.len(), detail.camera_rows.len());

    // Video probe
    for _ in 0..120 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let pending = catalog::pending_video_ids(&core, Some(rv.id));
        let vr = catalog::list_roots(&core, "video")?;
        if pending.is_empty() && vr[0].count >= 6 {
            break;
        }
    }
    let vres = catalog::query_items(
        &core,
        &catalog::QueryParams {
            scope: "video".into(),
            root_ids: None,
            sort: Some("name".into()),
            search: None,
            offset: 0,
            limit: 50,
        },
    )?;
    println!("video total={}", vres.total);
    for it in &vres.items {
        println!(
            "  video {} codec={:?} audio={:?} dur={:?} direct={} probe={} dims={:?}x{:?}",
            it.name, it.v_codec, it.a_codec, it.duration_ms, it.direct_play, it.probe_state, it.width, it.height
        );
    }
    let hevc = vres.items.iter().find(|i| i.name.contains("hevc")).unwrap();
    let vi = video::video_info(&core, hevc).await?;
    println!("hevc info direct={} subs={}", vi.direct_play, vi.subtitles.len());
    let vthumb = media::thumb_bytes(&core, hevc.id, 480).await?;
    println!("video thumb bytes={} jpeg={}", vthumb.len(), vthumb[0] == 0xFF && vthumb[1] == 0xD8);
    let prev = video::preview_bytes(&core, hevc).await?;
    println!("video preview bytes={} mp4={}", prev.len(), prev.len() > 1000);

    let mkv = vres.items.iter().find(|i| i.name == "演唱会.mkv").unwrap();
    let vi2 = video::video_info(&core, mkv).await?;
    println!("mkv direct={} subs={:?}", vi2.direct_play, vi2.subtitles);
    if let Some(t) = vi2.subtitles.iter().find(|t| t.source == "embedded") {
        let vtt = video::subtitle_vtt(&core, mkv, &t.key).await?;
        println!("emb vtt lines: {:?}", vtt.lines().take(5).collect::<Vec<_>>());
    }
    let mp4 = vres.items.iter().find(|i| i.name == "海边航拍.mp4").unwrap();
    let vi3 = video::video_info(&core, mp4).await?;
    println!("mp4 direct={} subs={:?}", vi3.direct_play, vi3.subtitles);
    if let Some(t) = vi3.subtitles.first() {
        let vtt = video::subtitle_vtt(&core, mp4, &t.key).await?;
        println!("ext vtt lines: {:?}", vtt.lines().take(5).collect::<Vec<_>>());
    }
    let vert = vres.items.iter().find(|i| i.name == "竖屏短片.mp4").unwrap();
    let vi4 = video::video_info(&core, vert).await?;
    if let Some(t) = vi4.subtitles.first() {
        let vtt = video::subtitle_vtt(&core, vert, &t.key).await?;
        println!("gbk vtt: {:?}", vtt.lines().filter(|l| !l.is_empty()).take(4).collect::<Vec<_>>());
    }

    // Recipes (network)
    match recipe::list_recipes(&core, true).await {
        Ok(list) => {
            println!("recipes={}", list.len());
            if let Some(r) = list.first() {
                println!("first recipe: {} / {}", r.display_name, r.id);
                match recipe::ensure_params(&core, &r.id).await {
                    Ok(params) => {
                        println!("params count={} keys={:?}", params.len(), params.keys().take(6).collect::<Vec<_>>());
                        let rb = recipe::render_bytes(&core, first.id, &r.id, 80.0, 1600).await?;
                        println!("render bytes={} jpeg={}", rb.len(), rb[0] == 0xFF && rb[1] == 0xD8);
                        let ex = recipe::export_bytes(&core, first.id, &r.id, 80.0).await?;
                        println!("export bytes={}", ex.len());
                    }
                    Err(e) => println!("params err: {e}"),
                }
            }
        }
        Err(e) => println!("recipes err: {e}"),
    }

    // WebDAV
    let accs = accounts::save_account(&core.db, None, "tester", Some("pass123"), false, true)?;
    println!("readonly account={}", accs.len());
    let _ = accounts::save_account(&core.db, None, "writer", Some("pass456"), true, true)?;
    core.dav.start(&core, 5180).await?;
    println!("dav status={:?}", dav::status(&core.dav));

    let curl = |args: &[&str]| -> String {
        let out = Command::new("curl").args(args).output().expect("curl");
        let s = String::from_utf8_lossy(&out.stdout).to_string();
        s
    };
    println!("--- DAV OPTIONS ---\n{}", curl(&["-s", "-i", "-X", "OPTIONS", "-u", "tester:pass123", "http://127.0.0.1:5180/"]).lines().take(8).collect::<Vec<_>>().join("\n"));
    println!("--- DAV no auth ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "http://127.0.0.1:5180/"]));
    println!("--- DAV bad pass ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-u", "tester:wrong", "http://127.0.0.1:5180/"]));
    let root_xml = curl(&["-s", "-X", "PROPFIND", "-H", "Depth: 1", "-u", "tester:pass123", "http://127.0.0.1:5180/"]);
    println!("--- DAV PROPFIND / ---\n{}", root_xml.chars().take(900).collect::<String>());
    let photo_xml = curl(&["-s", "-X", "PROPFIND", "-H", "Depth: 1", "-u", "tester:pass123", "http://127.0.0.1:5180/Photos/"]);
    println!("--- DAV PROPFIND /Photos/ href count={} ---", photo_xml.matches("<D:href>").count());
    println!("--- DAV PROPFIND /Photos/2024/ ---\n{}", curl(&["-s", "-X", "PROPFIND", "-H", "Depth: 1", "-u", "tester:pass123", "http://127.0.0.1:5180/Photos/2024/"]).chars().take(600).collect::<String>());
    println!("--- DAV GET range (video) ---\n{}", curl(&["-s", "-D", "-", "-o", "/dev/null", "-H", "Range: bytes=0-99", "-u", "tester:pass123", "http://127.0.0.1:5180/Videos/%E6%B5%B7%E8%BE%B9%E8%88%AA%E6%8B%8D.mp4"]).lines().take(8).collect::<Vec<_>>().join("\n"));
    println!("--- DAV PUT readonly ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "PUT", "-u", "tester:pass123", "--data-binary", "hello", "http://127.0.0.1:5180/Photos/dav-test.txt"]));
    println!("--- DAV PUT writer ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "PUT", "-u", "writer:pass456", "--data-binary", "hello-dav", "http://127.0.0.1:5180/Photos/dav-test.txt"]));
    println!("--- DAV MKCOL writer ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "MKCOL", "-u", "writer:pass456", "http://127.0.0.1:5180/Photos/dav-dir/"]));
    println!("--- DAV MOVE writer ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "MOVE", "-H", "Destination: http://127.0.0.1:5180/Photos/dav-dir/moved.txt", "-u", "writer:pass456", "http://127.0.0.1:5180/Photos/dav-test.txt"]));
    println!("--- DAV GET moved ---\n{}", curl(&["-s", "-u", "tester:pass123", "http://127.0.0.1:5180/Photos/dav-dir/moved.txt"]));
    println!("--- DAV DELETE writer ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "DELETE", "-u", "writer:pass456", "http://127.0.0.1:5180/Photos/dav-dir/"]));
    println!("--- DAV traversal ---\n{}", curl(&["-s", "-o", "/dev/null", "-w", "%{http_code}", "-u", "tester:pass123", "http://127.0.0.1:5180/Photos/..%2f..%2fWindows/win.ini"]));
    tokio::time::sleep(Duration::from_millis(800)).await;
    println!("dav dir removed: {}", !std::path::Path::new(&format!("{photos}/dav-dir")).exists());
    core.dav.stop();
    Ok(())
}
