//! mpv 播放器宿主：把 mpv.exe 嵌入主窗口的一个子窗口里播放本地视频。
//! 视频解码/渲染/字幕全部交给 mpv（原生硬解，无转码），
//! 前端通过 Tauri 命令 + 命名管道（mpv JSON IPC）控制播放。

use std::cell::Cell;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, MoveWindow, PeekMessageW, PostThreadMessageW, RegisterClassExW,
    SetWindowPos, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, CS_DBLCLKS, HWND_TOP,
    KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WH_KEYBOARD_LL, WINDOW_EX_STYLE,
    WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_VISIBLE, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use crate::commands::AppState;

pub struct PlayerState(pub(crate) Mutex<Option<Player>>);

impl Default for PlayerState {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

pub(crate) struct Player {
    app: AppHandle,
    child: Child,
    host: HWND,
    ipc: std::fs::File,
    stop_poll: Arc<AtomicBool>,
    hook_tid: u32,
}

// HWND / File 句柄只在宿主进程内使用，跨线程加锁访问是安全的
unsafe impl Send for Player {}

impl Player {
    fn close(mut self) {
        self.stop_poll.store(true, Ordering::SeqCst);
        if self.hook_tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.hook_tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        let _ = self.ipc.write_all(b"{\"command\":[\"quit\"]}\n");
        let _ = self.ipc.flush();
        let mut exited = false;
        for _ in 0..40 {
            if let Ok(Some(_)) = self.child.try_wait() {
                exited = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if !exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let host = self.host.0 as isize;
        // 窗口由主线程创建，销毁也要回到主线程执行（不等待，避免主线程退出时阻塞）
        let _ = self.app.run_on_main_thread(move || destroy_host(host));
    }
}

static HOST_CLASS_ATOM: OnceLock<u16> = OnceLock::new();
thread_local! { static KEY_TARGET: Cell<isize> = const { Cell::new(0) }; }
static KEY_APP: OnceLock<AppHandle> = OnceLock::new();

fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default()
}

unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn host_class() -> u16 {
    *HOST_CLASS_ATOM.get_or_init(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(host_wndproc),
            hInstance: hinstance(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: w!("LumoLinkMpvHost"),
            ..Default::default()
        };
        RegisterClassExW(&wc)
    })
}

fn pipe_path() -> String {
    format!(r"\\.\pipe\lumolink-mpv-{}", std::process::id())
}

fn connect_pipe(pipe: &str, timeout: Duration) -> Option<std::fs::File> {
    let start = Instant::now();
    loop {
        if let Ok(f) = OpenOptions::new().read(true).write(true).open(pipe) {
            return Some(f);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        thread::sleep(Duration::from_millis(30));
    }
}

/// 按键转发（低级键盘钩子）：焦点落在 mpv 子窗口上时 WebView 收不到按键，
/// 因此播放期间在宿主进程里统一截获这些键并转发给前端
unsafe extern "system" fn kb_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let target = KEY_TARGET.get();
            if target != 0 && GetForegroundWindow().0 as isize == target {
                let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let name = match kb.vkCode {
                    0x20 => Some("space"),
                    0x1B => Some("escape"),
                    0x25 => Some("left"),
                    0x27 => Some("right"),
                    0x26 => Some("up"),
                    0x28 => Some("down"),
                    0x4D => Some("m"),
                    0x46 => Some("f"),
                    _ => None,
                };
                if let Some(name) = name {
                    if let Some(app) = KEY_APP.get() {
                        let _ = app.emit("mpv-key", name);
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn spawn_key_hook(app: AppHandle, target: isize) -> u32 {
    let (tx, rx) = std::sync::mpsc::channel::<u32>();
    thread::spawn(move || unsafe {
        let _ = KEY_APP.set(app);
        KEY_TARGET.set(target);
        let mut msg = MSG::default();
        // Create the queue before exposing the thread ID to PostThreadMessageW.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let hmod = GetModuleHandleW(None).ok();
        let hook = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(kb_hook),
            hmod.map(|m| HINSTANCE(m.0)),
            0,
        );
        if let Ok(hook) = hook {
            if tx.send(GetCurrentThreadId()).is_ok() {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let _ = UnhookWindowsHookEx(hook);
        }
    });
    rx.recv_timeout(Duration::from_secs(1)).unwrap_or(0)
}

/// 轮询光标与左键：鼠标在 mpv 原生窗口上时 WebView 收不到事件，
/// 这里把移动/单击/双击转发给前端（用于显示控件、暂停、全屏）
fn spawn_mouse_poll(app: AppHandle, host: isize, stop: Arc<AtomicBool>) {
    thread::spawn(move || unsafe {
        let hwnd = HWND(host as *mut _);
        let mut last = POINT::default();
        let mut was_inside = false;
        let mut down_prev = false;
        let mut press: Option<(Instant, POINT)> = None;
        let mut pending: Option<Instant> = None;
        while !stop.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(45));
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                break;
            }
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                continue;
            }
            let inside = pt.x >= rect.left && pt.x < rect.right && pt.y >= rect.top && pt.y < rect.bottom;
            if inside && (!was_inside || pt.x != last.x || pt.y != last.y) {
                let _ = app.emit("mpv-mouse", ());
            }
            was_inside = inside;
            last = pt;
            let down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
            if down && !down_prev {
                if inside {
                    press = Some((Instant::now(), pt));
                }
            } else if !down && down_prev {
                if let Some((t0, p0)) = press.take() {
                    let moved = (pt.x - p0.x).abs() + (pt.y - p0.y).abs();
                    if inside && moved < 8 && t0.elapsed() < Duration::from_millis(600) {
                        let now = Instant::now();
                        if let Some(t_prev) = pending {
                            if now.duration_since(t_prev) < Duration::from_millis(320) {
                                pending = None;
                                let _ = app.emit("mpv-dblclick", ());
                            } else {
                                pending = Some(now);
                            }
                        } else {
                            pending = Some(now);
                        }
                    }
                }
            }
            down_prev = down;
            if let Some(t0) = pending {
                if t0.elapsed() >= Duration::from_millis(280) {
                    pending = None;
                    let _ = app.emit("mpv-click", ());
                }
            }
        }
    });
}

fn spawn_event_reader(app: AppHandle, conn: std::fs::File, mut writer: std::fs::File, stop: Arc<AtomicBool>, subs: Vec<String>) {
    // time-pos / demuxer-cache-time 在播放时每帧都会变化，直接转发会以 30~60 次/秒
    // 刷爆前端事件通道；这里用独立节拍线程合并成 10Hz 推送（有变化才发）
    let latest_time: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let latest_cache: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    {
        let app = app.clone();
        let stop = stop.clone();
        let lt = latest_time.clone();
        let lc = latest_cache.clone();
        thread::spawn(move || {
            let mut tick: u32 = 0;
            while !stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(100));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                tick = tick.wrapping_add(1);
                if let Some(v) = lt.lock().ok().and_then(|mut g| g.take()) {
                    let _ = app.emit("mpv-event", &v);
                }
                if tick % 3 == 0 {
                    if let Some(v) = lc.lock().ok().and_then(|mut g| g.take()) {
                        let _ = app.emit("mpv-event", &v);
                    }
                }
            }
        });
    }
    thread::spawn(move || {
        let mut subs_pending = subs;
        // 文件加载后顺手向 mpv 查询元数据，组装成 meta 事件推给前端信息面板，
        // 这样信息面板不需要再单独起一个 mpv 进程去探测同一文件
        let meta_len = lumo_core::video::PROBE_PROPS.len();
        let mut meta_got: Vec<Option<Value>> = Vec::new();
        let mut meta_remaining = 0usize;
        let reader = BufReader::new(conn);
        for line in reader.lines() {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if meta_remaining > 0 {
                if let Some(rid) = v.get("request_id").and_then(|r| r.as_u64()) {
                    let idx = rid as usize;
                    if (101..101 + meta_len).contains(&idx) {
                        let slot = idx - 101;
                        if meta_got[slot].is_none() {
                            meta_got[slot] = Some(
                                if v.get("error").and_then(|e| e.as_str()) == Some("success") {
                                    v.get("data").cloned().unwrap_or(Value::Null)
                                } else {
                                    Value::Null
                                },
                            );
                            meta_remaining -= 1;
                            if meta_remaining == 0 {
                                let payload = match lumo_core::video::build_probe(&meta_got) {
                                    Ok(p) => serde_json::to_value(&p).unwrap_or(Value::Null),
                                    Err(_) => Value::Null,
                                };
                                let _ = app.emit(
                                    "mpv-event",
                                    json!({ "event": "meta", "data": payload }),
                                );
                            }
                        }
                        continue;
                    }
                }
            }
            let ev = v.get("event").and_then(|e| e.as_str()).unwrap_or("");
            if ev == "property-change" {
                match v.get("name").and_then(|n| n.as_str()).unwrap_or("") {
                    "time-pos" => {
                        if let Ok(mut g) = latest_time.lock() {
                            *g = Some(v);
                        }
                        continue;
                    }
                    "demuxer-cache-time" => {
                        if let Ok(mut g) = latest_cache.lock() {
                            *g = Some(v);
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            if ev == "file-loaded" {
                if !subs_pending.is_empty() {
                    // 文件加载完成后再挂外挂字幕，确保 track-list 变更会推送给前端
                    for p in subs_pending.drain(..) {
                        let cmd = json!({ "command": ["sub-add", p, "auto"] });
                        let _ = writer.write_all(format!("{cmd}\n").as_bytes());
                    }
                }
                for (i, p) in lumo_core::video::PROBE_PROPS.iter().enumerate() {
                    let cmd = json!({ "command": ["get_property", p], "request_id": 101 + i });
                    let _ = writer.write_all(format!("{cmd}\n").as_bytes());
                }
                let _ = writer.flush();
                meta_got = vec![None; meta_len];
                meta_remaining = meta_len;
            }
            if matches!(ev, "property-change" | "end-file" | "file-loaded" | "start-file" | "shutdown") {
                let _ = app.emit("mpv-event", &v);
            }
        }
    });
}

fn create_host(parent: isize, x: i32, y: i32, w: i32, h: i32) -> Result<isize, String> {
    let atom = host_class();
    if atom == 0 {
        return Err("注册视频窗口类失败".into());
    }
    unsafe {
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("LumoLinkMpvHost"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            x,
            y,
            w.max(1),
            h.max(1),
            Some(HWND(parent as *mut _)),
            None,
            Some(hinstance()),
            None,
        )
        .map_err(|e| format!("创建视频窗口失败：{e}"))?;
        // WebView 子窗口盖在同级窗口上面，这里把视频宿主提到同级最顶层
        raise_host(h);
        Ok(h.0 as isize)
    }
}

/// 把视频宿主窗口提到同级最顶层（覆盖在 WebView 之上）
fn raise_host(host: HWND) {
    unsafe {
        let _ = SetWindowPos(
            host,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn destroy_host(host: isize) {
    unsafe {
        let _ = DestroyWindow(HWND(host as *mut _));
    }
}

fn run_on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| "主线程响应超时".to_string())
}

fn write_ipc(file: &mut std::fs::File, cmd: Value) -> Result<(), String> {
    file.write_all(format!("{cmd}\n").as_bytes())
        .map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())
}

#[derive(serde::Deserialize)]
pub struct PlaybackSettings {
    volume: u8,
    muted: bool,
    speed: f64,
}

#[tauri::command]
pub async fn player_open(
    app: AppHandle,
    state: State<'_, PlayerState>,
    id: i64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    playback: PlaybackSettings,
) -> Result<(), String> {
    let core = app.state::<AppState>().core.clone();
    let item = lumo_core::catalog::get_item(&core, id).ok_or_else(|| "视频不存在".to_string())?;
    if !Path::new(&item.path).is_file() {
        return Err("视频文件不存在".into());
    }
    let mpv = core.mpv.exe()?.clone();

    // 关闭上一个会话
    if let Some(p) = state.0.lock().unwrap().take() {
        p.close();
    }

    let main_win = app.get_webview_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
    let parent = main_win.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let (ix, iy, iw, ih) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    let host_raw = run_on_main(&app, move || create_host(parent, ix, iy, iw, ih))??;
    let host = HWND(host_raw as *mut _);

    let tmp = std::env::temp_dir();
    let input_conf = tmp.join("lumolink-mpv-input.conf");
    let _ = std::fs::write(&input_conf, "WHEEL_UP add volume 5\nWHEEL_DOWN add volume -5\n");
    let pipe = pipe_path();

    let mut args: Vec<String> = vec![
        "--no-config".into(),
        "--no-terminal".into(),
        format!("--wid={}", host.0 as isize),
        format!("--input-ipc-server={pipe}"),
        "--vo=gpu-next".into(),
        "--hwdec=auto-safe".into(),
        "--no-osc".into(),
        "--osd-level=0".into(),
        "--osd-on-seek=no".into(),
        "--input-default-bindings=no".into(),
        "--input-vo-keyboard=no".into(),
        "--sub-auto=no".into(),
        "--sid=no".into(),
        "--keep-open=no".into(),
        "--idle=once".into(),
        "--cursor-autohide=no".into(),
        format!("--volume={}", playback.volume),
        format!("--mute={}", if playback.muted { "yes" } else { "no" }),
        format!("--speed={}", playback.speed),
        "--volume-max=100".into(),
        format!("--input-conf={}", input_conf.display()),
    ];
    // mpv 的 --log-file 会把 libplacebo 着色器等 debug 日志全量落盘（每次播放约 130KB），
    // 且该构建没有限制日志文件级别的选项，因此默认不写日志；排查时设置环境变量
    // LUMOLINK_MPV_LOG=1（或指定路径）再开启
    if let Ok(v) = std::env::var("LUMOLINK_MPV_LOG") {
        if !v.is_empty() {
            let path = if v == "1" {
                tmp.join("lumolink-mpv.log").to_string_lossy().to_string()
            } else {
                v
            };
            args.push(format!("--log-file={path}"));
        }
    }

    let mut cmd = Command::new(&mpv);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // mpv 参数解析失败只输出到 stderr，不写入 --log-file，这里保留一份便于排查
    match std::fs::File::create(tmp.join("lumolink-mpv-stderr.log")) {
        Ok(f) => cmd.stderr(Stdio::from(f)),
        Err(_) => cmd.stderr(Stdio::null()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = run_on_main(&app, move || destroy_host(host_raw));
            return Err(format!("启动 mpv 失败：{e}"));
        }
    };

    let connections = (|| {
        let ipc = connect_pipe(&pipe, Duration::from_secs(5)).ok_or("连接 mpv 控制通道失败")?;
        let events = connect_pipe(&pipe, Duration::from_secs(3)).ok_or("连接 mpv 事件通道失败")?;
        let mut writer = events.try_clone().map_err(|e| e.to_string())?;
        let props = ["time-pos", "duration", "pause", "track-list", "volume", "mute", "speed",
            "paused-for-cache", "demuxer-cache-time", "sub-delay", "sid"];
        for (i, p) in props.iter().enumerate() {
            write_ipc(&mut writer, json!({ "command": ["observe_property", i + 1, p] }))?;
        }
        // Load through the same client so it receives file-loaded even for fast local files.
        write_ipc(&mut writer, json!({ "command": ["loadfile", item.path] }))?;
        Ok::<_, String>((ipc, events, writer))
    })();
    let (ipc, events, writer) = match connections {
        Ok(connections) => connections,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = run_on_main(&app, move || destroy_host(host_raw));
            return Err(e);
        }
    };

    // 外挂字幕路径：由事件线程在 file-loaded 之后交给 mpv（不自动选中）
    let item_path = PathBuf::from(&item.path);
    let mut ext_subs: Vec<String> = Vec::new();
    if let Some(dir) = item_path.parent() {
        for name in lumo_core::video::external_subtitles(&item_path) {
            ext_subs.push(dir.join(name).to_string_lossy().to_string());
        }
    }

    let stop_poll = Arc::new(AtomicBool::new(false));
    spawn_event_reader(app.clone(), events, writer, stop_poll.clone(), ext_subs);
    spawn_mouse_poll(app.clone(), host_raw, stop_poll.clone());
    let hook_tid = spawn_key_hook(app.clone(), parent);

    let player = Player {
        app: app.clone(),
        child,
        host,
        ipc,
        stop_poll,
        hook_tid,
    };
    *state.0.lock().unwrap() = Some(player);
    Ok(())
}

#[tauri::command]
pub fn player_set_rect(state: State<'_, PlayerState>, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    let guard = state.0.lock().unwrap();
    let Some(p) = guard.as_ref() else {
        return Ok(());
    };
    unsafe {
        MoveWindow(
            p.host,
            x.round() as i32,
            y.round() as i32,
            (w.round() as i32).max(1),
            (h.round() as i32).max(1),
            true,
        )
    }
    .map_err(|e| e.to_string())?;
    raise_host(p.host);
    Ok(())
}

#[tauri::command]
pub fn player_cmd(state: State<'_, PlayerState>, cmd: Vec<Value>) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap();
    let Some(p) = guard.as_mut() else {
        return Ok(());
    };
    write_ipc(&mut p.ipc, json!({ "command": cmd }))
}

#[tauri::command]
pub fn player_close(state: State<'_, PlayerState>) -> Result<(), String> {
    if let Some(p) = state.0.lock().unwrap().take() {
        p.close();
    }
    Ok(())
}

/// 退出程序时清理 mpv 进程
pub fn shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<PlayerState>() {
        if let Some(p) = state.0.lock().unwrap().take() {
            p.close();
        }
    }
}
