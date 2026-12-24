"""生成流光 LumoLink 图标资源（暗色 / 浅色两套）。

用法：python scripts/gen-icons.py
依赖：Pillow、本机 Microsoft Edge（无头渲染 SVG）。
生成：assets/app-icon*.png、public/logo-*.png、src-tauri/icons/theme/*.png。
静态 exe/ico 图标另用 `npm run tauri icon assets/app-icon.png -- --output <dir>` 生成后拷贝。
"""
import math
import os
import subprocess
import tempfile

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EDGE = r"C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"

C = dict(
    cx=512,
    cy=512,
    lpath="M 416 352 V 662 H 604",
    dot_angle=-45,
)


def arc_path(cx, cy, r, a0, a1):
    """屏幕坐标系（0° 朝右、-90° 朝上、顺时针增大）下的圆弧路径。"""
    x0 = cx + r * math.cos(math.radians(a0))
    y0 = cy + r * math.sin(math.radians(a0))
    x1 = cx + r * math.cos(math.radians(a1))
    y1 = cy + r * math.sin(math.radians(a1))
    large = 1 if abs(a1 - a0) > 180 else 0
    return f"M {x0:.1f} {y0:.1f} A {r} {r} 0 {large} 1 {x1:.1f} {y1:.1f}"


def icon_svg(theme, small=False):
    dark = theme == "dark"
    bg = ("#171E35", "#0C1020", "#070911") if dark else ("#FCFDFF", "#EEF3FC", "#E3EBFA")
    ring = ("#67E8F9", "#818CF8", "#C084FC", "#F0ABFC") if dark else ("#06B6D4", "#4F46E5", "#9333EA", "#E879F9")
    lgrad = ("#FFFFFF", "#DCD6FF") if dark else ("#322C7A", "#5B21B6")
    edge = ("rgba(255,255,255,0.16)", "rgba(255,255,255,0.03)") if dark else ("rgba(255,255,255,0.95)", "rgba(50,64,120,0.10)")
    halo = ("#7C8CFF", "0.40", "#8B5CF6", "0.14") if dark else ("#60A5FA", "0.20", "#A855F7", "0.10")
    cx, cy = C["cx"], C["cy"]
    r = 282 if small else 288
    sw = 96 if small else 78
    a0, a1 = (-22, 292) if small else (-19, 289)
    arc = arc_path(cx, cy, r, a0, a1)
    dx = cx + r * math.cos(math.radians(C["dot_angle"]))
    dy = cy + r * math.sin(math.radians(C["dot_angle"]))
    lw = 108 if small else 96
    dot_r = 54 if small else 46
    dot_fill = "#FFFFFF" if dark else "url(#dotg)"
    dot_ring = "" if dark or small else f'<circle cx="{dx:.1f}" cy="{dy:.1f}" r="{dot_r}" fill="none" stroke="#FFFFFF" stroke-opacity="0.9" stroke-width="8"/>'

    fx = ""
    body_layers = ""
    if small:
        border_col = "rgba(255,255,255,0.14)" if dark else "rgba(47,61,120,0.14)"
        fx = ""
        body_layers = f'''
  <path d="{arc}" fill="none" stroke="url(#ring)" stroke-width="{sw}" stroke-linecap="round"/>
  <path d="{C['lpath']}" fill="none" stroke="url(#lgrad)" stroke-width="{lw}" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="{dx:.1f}" cy="{dy:.1f}" r="{dot_r}" fill="{dot_fill}"/>
  <rect x="27" y="27" width="970" height="970" rx="221" fill="none" stroke="{border_col}" stroke-width="8"/>'''
        halo_rect = ""
    else:
        glow_op = "0.42" if dark else "0.30"
        fx = '''
    <filter id="blur28" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="28"/></filter>
    <filter id="blur18" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="18"/></filter>'''
        body_layers = f'''
  <path d="{arc}" fill="none" stroke="url(#ring)" stroke-width="{sw}" stroke-linecap="round" opacity="{glow_op}" filter="url(#blur28)"/>
  <path d="{arc}" fill="none" stroke="url(#ring)" stroke-width="{sw}" stroke-linecap="round"/>
  <path d="{C['lpath']}" fill="none" stroke="{'#8B8CF8' if dark else '#6366F1'}" stroke-width="104" stroke-linecap="round" stroke-linejoin="round" opacity="{glow_op}" filter="url(#blur18)"/>
  <path d="{C['lpath']}" fill="none" stroke="url(#lgrad)" stroke-width="{lw}" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="{dx:.1f}" cy="{dy:.1f}" r="{dot_r}" fill="{'#A78BFA' if dark else '#A855F7'}" opacity="0.65" filter="url(#blur18)"/>
  <circle cx="{dx:.1f}" cy="{dy:.1f}" r="{dot_r}" fill="{dot_fill}"/>
  {dot_ring}
  <rect x="27" y="27" width="970" height="970" rx="221" fill="none" stroke="url(#edge)" stroke-width="6"/>'''
        halo_rect = f'<rect x="24" y="24" width="976" height="976" rx="224" fill="url(#halo)"/>'

    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="0.55" y2="1">
      <stop offset="0" stop-color="{bg[0]}"/><stop offset="0.55" stop-color="{bg[1]}"/><stop offset="1" stop-color="{bg[2]}"/>
    </linearGradient>
    <radialGradient id="halo" cx="0.5" cy="0.40" r="0.62">
      <stop offset="0" stop-color="{halo[0]}" stop-opacity="{halo[1]}"/>
      <stop offset="0.55" stop-color="{halo[2]}" stop-opacity="{halo[3]}"/>
      <stop offset="1" stop-color="{halo[2]}" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="ring" x1="0.12" y1="0.04" x2="0.86" y2="0.96">
      <stop offset="0" stop-color="{ring[0]}"/><stop offset="0.38" stop-color="{ring[1]}"/><stop offset="0.72" stop-color="{ring[2]}"/><stop offset="1" stop-color="{ring[3]}"/>
    </linearGradient>
    <linearGradient id="lgrad" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{lgrad[0]}"/><stop offset="1" stop-color="{lgrad[1]}"/>
    </linearGradient>
    <linearGradient id="dotg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#818CF8"/><stop offset="1" stop-color="#D946EF"/>
    </linearGradient>
    <linearGradient id="edge" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{edge[0]}"/><stop offset="1" stop-color="{edge[1]}"/>
    </linearGradient>{fx}
  </defs>
  <rect x="24" y="24" width="976" height="976" rx="224" fill="url(#bg)"/>
  {halo_rect}{body_layers}
</svg>'''


def render(svg, out_png, tmpdir):
    svg_path = os.path.join(tmpdir, "icon.svg")
    with open(svg_path, "w", encoding="utf-8") as f:
        f.write(svg)
    subprocess.run(
        [EDGE, "--headless=new", "--disable-gpu", "--hide-scrollbars",
         "--window-size=1024,1024", "--default-background-color=00000000",
         f"--screenshot={out_png}", "file:///" + svg_path.replace("\\", "/")],
        check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    return Image.open(out_png).convert("RGBA")


def save_png(im, size, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    im.resize((size, size), Image.LANCZOS).save(path)
    print("wrote", os.path.relpath(path, ROOT), size)


def main():
    with tempfile.TemporaryDirectory() as tmp:
        full = {t: render(icon_svg(t), os.path.join(tmp, f"{t}.png"), tmp) for t in ("dark", "light")}
        small = {t: render(icon_svg(t, small=True), os.path.join(tmp, f"{t}-s.png"), tmp) for t in ("dark", "light")}

    # 应用主图标（静态 exe/安装包使用暗色版）
    full["dark"].save(os.path.join(ROOT, "assets", "app-icon.png"))
    full["light"].save(os.path.join(ROOT, "assets", "app-icon-light.png"))
    print("wrote assets/app-icon.png, assets/app-icon-light.png")

    # 标题栏 Logo（20px 显示，使用小尺寸优化版）
    for t in ("dark", "light"):
        save_png(small[t], 256, os.path.join(ROOT, "public", f"logo-{t}.png"))

    # 运行时切换的托盘 / 窗口图标
    for t in ("dark", "light"):
        save_png(small[t], 32, os.path.join(ROOT, "src-tauri", "icons", "theme", f"{t}-32.png"))
        save_png(small[t], 64, os.path.join(ROOT, "src-tauri", "icons", "theme", f"{t}-64.png"))


if __name__ == "__main__":
    main()
