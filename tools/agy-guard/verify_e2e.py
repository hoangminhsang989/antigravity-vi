"""End-to-end live verification suite for agy-guard.exe."""
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EXE = ROOT / "target" / "release" / "agy-guard.exe"
IO_DRIVE = ROOT.drive.rstrip(":").upper() or "C"
IO_TEST_FILE = Path(tempfile.gettempdir()) / "_agy_guard_io_verify.bin"
TEST_HTTP = 47990
TEST_IPC = 47991


def http_get(path):
    with urllib.request.urlopen(f"http://127.0.0.1:{TEST_HTTP}{path}", timeout=3) as r:
        return json.loads(r.read().decode("utf-8"))


def http_post(path, payload):
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        f"http://127.0.0.1:{TEST_HTTP}{path}",
        data=data,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=3) as r:
        return json.loads(r.read().decode("utf-8"))


def main():
    assert EXE.exists(), f"Missing release binary: {EXE}"
    size_kb = EXE.stat().st_size / 1024.0
    print(f"[INFO] Binary size: {size_kb:.1f} KB ({EXE})")

    tmp_dir = Path(tempfile.mkdtemp(prefix="agy-guard-e2e-"))
    cfg_path = tmp_dir / "config.json"
    cfg = {
        "http_port": TEST_HTTP,
        "ipc_port": TEST_IPC,
        "mode": "auto",
        "poll_interval_ms": 500,
        "queue_enabled": False,
        "share_speed_budget": True,
        "pressure": {"relax_cooldown_sec": 2},
    }
    cfg_path.write_text(json.dumps(cfg, indent=2), encoding="utf-8")

    env = os.environ.copy()
    env["AGY_GUARD_CONFIG"] = str(cfg_path)

    daemon = subprocess.Popen(
        [str(EXE), "daemon"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    try:
        # Wait for daemon ready
        for _ in range(30):
            try:
                ping = http_get("/api/ping")
                if ping.get("ok"):
                    break
            except Exception:
                time.sleep(0.15)
        else:
            raise RuntimeError("Daemon failed to start!")

        # Check daemon RAM footprint
        import psutil
        d_ram_mb = psutil.Process(daemon.pid).memory_info().rss / (1024 * 1024)
        print(f"[PASS] Daemon started cleanly | RAM: {d_ram_mb:.1f} MB | Tier: {ping['active_tier']}")

        # TEST 1: PreToolUse Hook contract (light vs heavy + UTF-8 Vietnamese + quotes + latency)
        t0 = time.perf_counter()
        light_in = json.dumps({
            "conversationId": "conv-1",
            "cwd": "D:\\tool-anti",
            "toolCall": {"id": "t1", "name": "run_command", "args": {"CommandLine": "git status --short"}},
        })
        r_light = subprocess.run([str(EXE), "hook", "pre-tool"], input=light_in, text=True, capture_output=True, env=env)
        dt_ms = (time.perf_counter() - t0) * 1000
        out_light = json.loads(r_light.stdout)
        assert out_light == {"decision": "allow"}, f"Unexpected light hook output: {out_light}"
        print(f"[PASS] Hook light passthrough ({dt_ms:.1f} ms): {out_light}")

        heavy_cmd = "python -c \"import os; print('VIET_OK: Xin chào!', os.environ.get('CARGO_BUILD_JOBS'), os.environ.get('NODE_OPTIONS'))\""
        heavy_in = json.dumps({
            "conversationId": "conv-viet-1",
            "cwd": "D:\\tool-anti",
            "toolCall": {"id": "t2", "name": "run_command", "args": {"CommandLine": heavy_cmd}},
        })
        r_heavy = subprocess.run([str(EXE), "hook", "pre-tool"], input=heavy_in, text=True, capture_output=True, env=env)
        out_heavy = json.loads(r_heavy.stdout)
        rewritten = out_heavy["overwrite"]["CommandLine"]
        assert "exec" in rewritten and '--drive "D"' in rewritten and "--cmd-b64" in rewritten
        # Execute the rewritten command inside real Windows PowerShell 5.1!
        r_run = subprocess.run(
            ["powershell.exe", "-NoLogo", "-NoProfile", "-Command", rewritten],
            capture_output=True,
            env=env,
        )
        stdout_utf8 = r_run.stdout.decode("utf-8", errors="replace").strip()
        assert r_run.returncode == 0, f"Rewritten cmd failed: {r_run.stderr.decode('utf-8', errors='replace')}"
        assert "VIET_OK: Xin chào!" in stdout_utf8, f"UTF-8 corrupted: {stdout_utf8!r}"
        assert "--max-old-space-size=" in stdout_utf8, f"NODE_OPTIONS missing: {stdout_utf8!r}"
        print(f"[PASS] Hook heavy rewrite + PS5.1 UTF-8 + env injection: {stdout_utf8}")

        # TEST 2: Parallel Speed-Limit-Only Mode (queue_enabled=false) -> ALL 6 jobs on D: run simultaneously (queued=0!) + Auto BALANCED escalation
        procs = []
        for idx, sess in enumerate(["sess-A", "sess-B", "sess-C", "sess-D", "sess-E", "sess-F"]):
            p = subprocess.Popen(
                [
                    str(EXE), "exec",
                    "--session", sess,
                    "--drive", "D",
                    "--mode", "heavy",
                    "--cmd", f"python -c \"import time; time.sleep(2.4); print('DONE_{idx}')\"",
                ],
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            procs.append(p)
            time.sleep(0.1)

        time.sleep(0.8)
        snap = http_get("/api/status")
        print(
            f"[CHECK] 6 parallel jobs on D: -> running={snap['running_heavy']}, queued={snap['queued_jobs']}, "
            f"tier={snap['active_tier']} ({snap['tier_reason']})"
        )
        assert snap["running_heavy"] == 6, f"Expected all 6 jobs running concurrently (no blocking queue!), got {snap['running_heavy']}"
        assert snap["queued_jobs"] == 0, f"Expected 0 queued jobs, got {snap['queued_jobs']}"
        assert snap["active_tier"] in ("balanced", "strict"), f"Expected auto escalation to balanced/strict with 6 active jobs, got {snap['active_tier']}"

        for idx, p in enumerate(procs):
            out, err = p.communicate(timeout=20)
            assert p.returncode == 0, f"Job {idx} failed rc={p.returncode}: {err.decode('utf-8','replace')}"
            assert f"DONE_{idx}" in out.decode("utf-8", "replace")
        print("[PASS] Parallel mode (running=6, queued=0) + auto BALANCED escalation verified!")

        # TEST 3: Real Kernel CPU Hard Cap enforcement in STRICT mode (82% cap vs 10-process multi-core CPU burn!)
        http_post("/api/mode", {"mode": "strict"})
        spinner_code = (
            "import subprocess, sys, time\n"
            "burn = 'import time; t=time.time()+5.5; x=0\\nwhile time.time()<t: x+=1'\n"
            "ps = [subprocess.Popen([sys.executable, '-c', burn]) for _ in range(10)]\n"
            "[p.wait() for p in ps]\n"
            "print('SPIN_DONE')\n"
        )
        p_spin = subprocess.Popen(
            [str(EXE), "exec", "--session", "sess-cpu", "--drive", "C", "--mode", "heavy", "--cmd", f"python -c \"{spinner_code}\""],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        cpu_readings = []
        for tick in range(8):
            time.sleep(0.8)
            st = http_get("/api/status")
            for j in st["jobs"]:
                if j["session_id"] == "sess-cpu" and j["cpu_pct"] > 0:
                    cpu_readings.append(j["cpu_pct"])
            if tick in (1, 3, 5) and not cpu_readings:
                print(f"[DBG tick={tick}] jobs={[(j['session_id'], j['state'], j['cpu_pct'], j['process_count']) for j in st['jobs']]}")
        out_s, err_s = p_spin.communicate(timeout=20)
        if not cpu_readings:
            print(f"[DBG] rc={p_spin.returncode} out={out_s!r} err={err_s!r}")
        assert p_spin.returncode == 0
        max_cpu = max(cpu_readings) if cpu_readings else 0.0
        print(f"[PASS] CPU Hard Cap (82% target in STRICT vs 10-proc burn): samples={cpu_readings} (max={max_cpu:.1f}%)")
        assert 30.0 <= max_cpu <= 90.0, f"Unexpected CPU reading (expected <=82% clamped): {cpu_readings}"

        # TEST 4: Real Kernel Disk Write Bandwidth Throttling in STRICT mode
        d_io_file = (Path("D:/") / "_agy_guard_io_verify.bin") if Path("D:/").exists() else IO_TEST_FILE
        io_drive = d_io_file.drive.rstrip(":").upper() or IO_DRIVE
        cap_mbps = 40.0 if io_drive == "D" else (150.0 if io_drive == "E" else 250.0)
        # Write > 3.5 seconds worth of cap_mbps so sustained write exceeds iorate.sys 1s burst token bucket
        write_mb = int(max(64, cap_mbps * 3.5))
        io_code = (
            f"import ctypes, os, time\n"
            f"k32 = ctypes.WinDLL('kernel32', use_last_error=True)\n"
            f"k32.CreateFileW.restype = ctypes.c_void_p\n"
            f"h = k32.CreateFileW(r'{d_io_file}', 0x40000000, 0, None, 2, 0x20000000, None)\n" # NO_BUFFERING
            f"buf = ctypes.create_string_buffer(1024 * 1024)\n"
            f"written = ctypes.c_ulong(0)\n"
            f"t0 = time.perf_counter()\n"
            f"for _ in range({write_mb}):\n"
            f"  k32.WriteFile(ctypes.c_void_p(h), buf, 1024*1024, ctypes.byref(written), None)\n"
            f"dt = time.perf_counter() - t0\n"
            f"k32.CloseHandle(ctypes.c_void_p(h))\n"
            f"os.remove(r'{d_io_file}')\n"
            f"print(f'DISK_MBPS={{{write_mb}.0/dt:.2f}} DT={{dt:.2f}}')\n"
        )
        r_io = subprocess.run(
            [str(EXE), "exec", "--session", "sess-io", "--drive", io_drive, "--mode", "heavy", "--cmd", f"python -c \"{io_code}\""],
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
        )
        io_line = r_io.stdout.strip()
        assert r_io.returncode == 0 and "DISK_MBPS=" in io_line, f"IO test failed: {io_line} {r_io.stderr}"
        mbps = float(io_line.split("DISK_MBPS=")[1].split()[0])
        print(f"[PASS] Kernel Disk I/O Rate Control on {io_drive}: ({cap_mbps:.0f} MB/s STRICT cap, {write_mb}MB write): {io_line}")
        assert mbps <= cap_mbps * 1.6, f"Expected {io_drive}: bandwidth clamped near {cap_mbps:.0f} MB/s, got {mbps:.2f} MB/s"

        # TEST 5: Live Kill via API terminates grandchild & frees slot immediately!
        http_post("/api/mode", {"mode": "auto"})
        p_long = subprocess.Popen(
            [str(EXE), "exec", "--session", "sess-kill", "--drive", "D", "--mode", "heavy", "--cmd", "python -c \"import time; time.sleep(30)\""],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        time.sleep(0.8)
        st = http_get("/api/status")
        kill_job = next(j for j in st["jobs"] if j["session_id"] == "sess-kill")
        child_pid = kill_job["child_pid"]
        http_post("/api/jobs/kill", {"job_id": kill_job["job_id"]})
        p_long.wait(timeout=5)
        time.sleep(0.4)
        st_after = http_get("/api/status")
        assert st_after["running_heavy"] == 0, f"Slot leaked after kill: {st_after['running_heavy']}"
        assert not psutil.pid_exists(child_pid), f"Orphan child PID {child_pid} still alive!"
        print(f"[PASS] Live Kill terminated job + child PID {child_pid} & released slot immediately!")

        # Verify Dashboard HTML responds 200
        with urllib.request.urlopen(f"http://127.0.0.1:{TEST_HTTP}/", timeout=2) as resp:
            html = resp.read().decode("utf-8")
            assert resp.status == 200 and "agy-guard" in html
        print("[PASS] Embedded Dashboard HTML served cleanly (200 OK).")
        print("\n=== ALL E2E TESTS PASSED ===")
    finally:
        daemon.terminate()
        try:
            daemon.wait(timeout=3)
        except Exception:
            daemon.kill()
        for p_clean in (IO_TEST_FILE, Path("D:/") / "_agy_guard_io_verify.bin"):
            if p_clean.exists():
                p_clean.unlink()


if __name__ == "__main__":
    main()
