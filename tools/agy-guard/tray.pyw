"""System Tray controller for agy-guard (Antigravity Resource Guard)."""
import json
import os
import subprocess
import threading
import time
import urllib.request
import webbrowser
from pathlib import Path

from PIL import Image, ImageDraw
import pystray

ROOT = Path(__file__).resolve().parent
EXE = ROOT / "target" / "release" / "agy-guard.exe"
HTTP_URL = "http://127.0.0.1:47890"

COLORS = {
    "solo": (34, 197, 94),
    "balanced": (245, 158, 11),
    "strict": (239, 68, 68),
    "paused": (100, 116, 139),
    "offline": (71, 85, 105),
}


def make_icon(color):
    img = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((4, 4, 60, 60), radius=14, fill=(15, 23, 42, 255), outline=(51, 65, 85, 255), width=3)
    d.ellipse((16, 16, 48, 48), fill=color + (255,))
    return img


def http_get(path):
    req = urllib.request.Request(HTTP_URL + path, method="GET")
    with urllib.request.urlopen(req, timeout=1.2) as resp:
        return json.loads(resp.read().decode("utf-8"))


def http_post(path, payload=None):
    data = json.dumps(payload or {}).encode("utf-8")
    req = urllib.request.Request(
        HTTP_URL + path,
        data=data,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=1.5) as resp:
        return json.loads(resp.read().decode("utf-8"))


def ensure_daemon():
    try:
        http_get("/api/ping")
        return True
    except Exception:
        pass
    if EXE.exists():
        CREATE_NO_WINDOW = 0x08000000
        subprocess.Popen(
            [str(EXE), "daemon"],
            cwd=str(ROOT),
            creationflags=CREATE_NO_WINDOW,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        for _ in range(15):
            time.sleep(0.2)
            try:
                http_get("/api/ping")
                return True
            except Exception:
                pass
    return False


def main():
    ensure_daemon()
    stop_ev = threading.Event()
    state = {"mode": "auto", "tier": "solo", "paused": False, "title": "agy-guard"}

    def set_mode(m):
        def _cb(icon, item):
            try:
                http_post("/api/mode", {"mode": m})
            except Exception:
                pass
        return _cb

    def open_dash(icon, item):
        webbrowser.open(HTTP_URL)

    def trim_now(icon, item):
        try:
            http_post("/api/procs/trim", {})
        except Exception:
            pass

    def quit_tray(icon, item):
        stop_ev.set()
        icon.stop()

    menu = pystray.Menu(
        pystray.MenuItem("Mở Dashboard (127.0.0.1:47890)", open_dash, default=True),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem("Chế độ: Tự động (Auto)", set_mode("auto"), checked=lambda _: state["mode"] == "auto"),
        pystray.MenuItem("Chế độ: Solo (Nhẹ)", set_mode("solo"), checked=lambda _: state["mode"] == "solo"),
        pystray.MenuItem("Chế độ: Cân bằng (Balanced)", set_mode("balanced"), checked=lambda _: state["mode"] == "balanced"),
        pystray.MenuItem("Chế độ: Siết mạnh (Strict)", set_mode("strict"), checked=lambda _: state["mode"] == "strict"),
        pystray.MenuItem("Tạm dừng điều phối (Paused)", set_mode("paused"), checked=lambda _: state["mode"] == "paused"),
        pystray.Menu.SEPARATOR,
        pystray.MenuItem("Dọn RAM tiến trình nền ngay", trim_now),
        pystray.MenuItem("Thoát biểu tượng khay (giữ daemon)", quit_tray),
    )

    icon = pystray.Icon("agy-guard", make_icon(COLORS["solo"]), "agy-guard", menu)

    def updater():
        last_key = None
        while not stop_ev.is_set():
            try:
                st = http_get("/api/status")
                state["mode"] = st.get("mode", "auto")
                state["tier"] = st.get("active_tier", "solo")
                state["paused"] = bool(st.get("paused", False))
                key = "paused" if state["paused"] else state["tier"]
                cpu = st.get("system", {}).get("cpu_pct", 0.0)
                wram = st.get("system", {}).get("worker_ram_mb", 0.0)
                run_n = st.get("running_heavy", 0)
                q_n = st.get("queued_jobs", 0)
                icon.title = f"agy-guard [{key.upper()}] CPU {cpu:.0f}% | Tool {wram:.0f}MB | Job {run_n} chạy / {q_n} chờ"
                if key != last_key:
                    icon.icon = make_icon(COLORS.get(key, COLORS["solo"]))
                    last_key = key
            except Exception:
                if last_key != "offline":
                    icon.icon = make_icon(COLORS["offline"])
                    icon.title = "agy-guard [OFFLINE]"
                    last_key = "offline"
            stop_ev.wait(2.0)

    threading.Thread(target=updater, daemon=True).start()
    icon.run()


if __name__ == "__main__":
    main()
