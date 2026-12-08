"""Lossless ONLINE SQLite VACUUM + WAL checkpoint + transcript_full cleaner for Antigravity.

Shrinks fragmented 32KB-page .db files by ~50-75% IN PLACE WITHOUT closing Antigravity
and WITHOUT requiring the user to open a new chat!
"""
import argparse
import json
import os
import sqlite3
import subprocess
import time
from pathlib import Path

APP_DIR = Path(os.environ.get("ANTIGRAVITY_APP_DATA_DIR", Path.home() / ".gemini" / "antigravity"))
CONV_DIR = APP_DIR / "conversations"
BRAIN_DIR = APP_DIR / "brain"
AGY_EXE = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "antigravity" / "Antigravity.exe"


def is_antigravity_running():
    r = subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command",
         "(@(Get-Process -Name 'Antigravity','language_server' -ErrorAction SilentlyContinue)).Count"],
        capture_output=True, text=True
    )
    try:
        return int(r.stdout.strip() or "0") > 0
    except Exception:
        return False


def stop_antigravity():
    print("Đang đóng Antigravity & language_server để giải phóng khóa SQLite...")
    subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command",
         "Get-Process -Name 'Antigravity','language_server' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue"],
        check=False
    )
    for _ in range(25):
        if not is_antigravity_running():
            time.sleep(0.5)
            return True
        time.sleep(0.3)
    return not is_antigravity_running()


def start_antigravity():
    if AGY_EXE.exists():
        print(f"Đang mở lại Antigravity ({AGY_EXE})...")
        subprocess.Popen(["explorer.exe", str(AGY_EXE)])


def file_size(p: Path) -> int:
    try:
        return p.stat().st_size
    except Exception:
        return 0


def compact_db_online(db_path: Path, dry_run: bool = False, timeout_sec: float = 4.0) -> tuple[int, int, str]:
    wal = db_path.with_name(db_path.name + "-wal")
    before = file_size(db_path) + file_size(wal)
    if dry_run:
        return before, before, "dry-run"

    con = None
    try:
        con = sqlite3.connect(str(db_path), timeout=timeout_sec)
        con.execute(f"PRAGMA busy_timeout = {int(timeout_sec * 1000)}")
        # Flush WAL first so pages are consolidated, then in-place VACUUM (works without renaming file!)
        con.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        con.execute("VACUUM")
        con.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        con.close()
        con = None

        after = file_size(db_path) + file_size(wal)
        if after < before:
            return before, after, "ok"
        return before, after, "already-compact"
    except sqlite3.OperationalError as e:
        msg = str(e)
        if "locked" in msg.lower() or "busy" in msg.lower():
            return before, before, "busy-skip"
        return before, before, f"sqlite-err ({msg})"
    except Exception as e:
        return before, before, f"error ({e})"
    finally:
        if con is not None:
            try:
                con.close()
            except Exception:
                pass


def drop_full_transcript_for(cid: str, dry_run: bool = False) -> int:
    full_tr = BRAIN_DIR / cid / ".system_generated" / "logs" / "transcript_full.jsonl"
    sz = file_size(full_tr)
    if sz < 5 * 1048576:
        return 0
    if dry_run:
        return sz
    try:
        full_tr.unlink()
        return sz
    except Exception:
        return 0


def main():
    ap = argparse.ArgumentParser(description="Nén online không mất dữ liệu các file .db phiên Antigravity tại chỗ.")
    ap.add_argument("--id", default="", help="Chỉ nén 1 conversationId cụ thể")
    ap.add_argument("--min-mb", type=float, default=30.0, help="Chỉ nén các file .db >= N MB (mặc định 30 MB)")
    ap.add_argument("--auto-restart", action="store_true", help="Tự đóng Antigravity, nén tất cả .db kể cả phiên đang chạy rồi mở lại")
    ap.add_argument("--drop-full-transcript", action="store_true", help="Xóa thêm file transcript_full.jsonl thừa (giữ nguyên transcript.jsonl và .db)")
    ap.add_argument("--dry-run", action="store_true", help="Chỉ liệt kê, không thay đổi file")
    ap.add_argument("--json", action="store_true", help="Xuất kết quả dạng JSON cho UI")
    args = ap.parse_args()

    was_running = is_antigravity_running()
    if was_running and args.auto_restart and not args.dry_run and not args.id:
        stop_antigravity()

    if args.id:
        p = CONV_DIR / f"{args.id}.db"
        dbs = [p] if p.exists() else []
    else:
        dbs = sorted(
            [p for p in CONV_DIR.glob("*.db") if (file_size(p) + file_size(p.with_name(p.name + "-wal"))) >= args.min_mb * 1048576],
            key=lambda p: file_size(p),
            reverse=True,
        )

    total_before = 0
    total_after = 0
    tr_saved = 0
    rows = []

    if not args.json:
        print(f"Đang nén online {len(dbs)} phiên (không cần tắt Antigravity):")

    for db_path in dbs:
        t0 = time.perf_counter()
        b, a, status = compact_db_online(db_path, dry_run=args.dry_run)
        dt = time.perf_counter() - t0
        tr_b = drop_full_transcript_for(db_path.stem, dry_run=args.dry_run) if args.drop_full_transcript else 0
        total_before += b
        total_after += a
        tr_saved += tr_b
        saved_mb = (b - a) / 1048576
        pct = ((b - a) / b * 100.0) if b > 0 else 0.0
        rows.append({
            "id": db_path.stem,
            "beforeMB": round(b / 1048576, 1),
            "afterMB": round(a / 1048576, 1),
            "savedMB": round(saved_mb, 1),
            "transcriptSavedMB": round(tr_b / 1048576, 1),
            "status": status,
            "sec": round(dt, 2),
        })
        if not args.json:
            extra = f" +tr -{tr_b/1048576:.1f}MB" if tr_b > 0 else ""
            print(f"  {db_path.stem[:8]} | {b/1048576:7.1f} MB -> {a/1048576:7.1f} MB (-{saved_mb:6.1f} MB / {pct:4.1f}%){extra} [{status}] ({dt:.1f}s)")

    if args.json:
        print(json.dumps({
            "ok": True,
            "count": len(rows),
            "beforeMB": round(total_before / 1048576, 1),
            "afterMB": round(total_after / 1048576, 1),
            "savedMB": round((total_before - total_after + tr_saved) / 1048576, 1),
            "dbSavedMB": round((total_before - total_after) / 1048576, 1),
            "transcriptSavedMB": round(tr_saved / 1048576, 1),
            "items": rows,
        }, ensure_ascii=False))
    else:
        print("-" * 78)
        print(f"TỔNG DB: {total_before/1048576:.1f} MB -> {total_after/1048576:.1f} MB (tiết kiệm {(total_before - total_after)/1048576:.1f} MB)")
        if tr_saved > 0:
            print(f"Đã dọn transcript_full.jsonl thừa: tiết kiệm thêm {tr_saved/1048576:.1f} MB")
        print(f"TỔNG TIẾT KIỆM: {(total_before - total_after + tr_saved)/1048576:.1f} MB")

    if was_running and args.auto_restart and not args.dry_run and not args.id:
        start_antigravity()


if __name__ == "__main__":
    main()
