use crate::base64;
use crate::config::{Config, TierConfig};
use crate::protocol::{ClientMsg, ExecMode, ServerMsg};
use crate::win32::{
    govern_pid_soft, logical_cpu_count, sample_process, set_process_io_priority,
    set_process_memory_priority, JobObject, ProcSample, SpawnedProcess,
};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct ExecArgs {
    pub session_id: String,
    pub drive: String,
    pub mode: ExecMode,
    pub command_line: String,
}

pub fn run_guarded_exec(config_path: &Path, args: ExecArgs) -> i32 {
    let cfg = Config::load_or_create(config_path);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let job_id = format!("job-{}-{}", std::process::id(), ts % 1_000_000);

    let cmd_preview: String = args
        .command_line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(120)
        .collect();

    // Connect to coordinator IPC; fail-open if daemon is offline
    let addr: SocketAddr = ([127, 0, 0, 1], cfg.ipc_port).into();
    let stream = match TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
        Ok(s) => s,
        Err(_) => {
            return run_unthrottled_powershell(&args.command_line);
        }
    };
    let _ = stream.set_nodelay(true);
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return run_unthrottled_powershell(&args.command_line),
    };
    let mut reader = BufReader::new(stream);

    // Send Acquire request
    let acquire = ClientMsg::Acquire {
        job_id: job_id.clone(),
        session_id: args.session_id.clone(),
        drive: args.drive.clone(),
        mode: args.mode,
        cmd_preview,
        wrapper_pid: std::process::id(),
    };
    if send_ipc(&mut writer, &acquire).is_err() {
        return run_unthrottled_powershell(&args.command_line);
    }

    // Wait for Grant (printing queue status once if queued)
    let mut printed_queue_notice = false;
    let (initial_tier, initial_paused, initial_limits, logical_cpus) = loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => {
                // Daemon died while waiting -> fail-open so user's task isn't stuck
                return run_unthrottled_powershell(&args.command_line);
            }
            Ok(_) => {
                let Ok(msg) = serde_json::from_str::<ServerMsg>(&line) else {
                    continue;
                };
                match msg {
                    ServerMsg::Queued {
                        position,
                        active_global,
                        max_global,
                        reason,
                    } => {
                        if !printed_queue_notice {
                            eprintln!(
                                "[agy-guard] Đang xếp hàng (vị trí #{}, đang chạy {}/{}, ổ {}:, lý do: {})...",
                                position, active_global, max_global, args.drive, reason
                            );
                            printed_queue_notice = true;
                        }
                    }
                    ServerMsg::Grant {
                        tier,
                        paused,
                        limits,
                        logical_cpus,
                    } => {
                        if printed_queue_notice {
                            eprintln!(
                                "[agy-guard] Đã cấp slot chạy (tầng: {}, CPU cap: {}%, ổ {}:).",
                                tier.as_str(),
                                limits.cpu_cap_pct,
                                args.drive
                            );
                        }
                        break (tier, paused, limits, logical_cpus.max(1));
                    }
                    ServerMsg::Kill { reason } => {
                        eprintln!("[agy-guard] Job bị hủy khi đang chờ: {}", reason);
                        return 130;
                    }
                    ServerMsg::UpdateLimits { .. } => {}
                }
            }
        }
    };

    // Create dedicated Windows Job Object (KILL_ON_JOB_CLOSE = true -> zero orphan processes!)
    let job = match JobObject::create(true) {
        Ok(j) => Arc::new(j),
        Err(e) => {
            eprintln!("[agy-guard] Cảnh báo không tạo được JobObject ({}), chạy trực tiếp.", e);
            return run_unthrottled_powershell(&args.command_line);
        }
    };

    let current_policy = Arc::new(Mutex::new((initial_tier, initial_paused, initial_limits.clone())));
    job.apply_tier(
        &initial_limits,
        logical_cpus,
        initial_paused,
        Some(initial_limits.job_ram_cap_mb),
    );

    // Prepare PowerShell invocation + throttling env vars
    let env_overrides = build_env_overrides(&initial_limits, logical_cpus, initial_paused);
    let (ps_cmdline, cleanup_script_path) = build_powershell_cmdline(&args.command_line);

    let child = match SpawnedProcess::spawn_suspended(&ps_cmdline, None, &env_overrides) {
        Ok(c) => c,
        Err(e) => {
            if let Some(p) = cleanup_script_path {
                let _ = fs::remove_file(p);
            }
            eprintln!("[agy-guard] Không thể khởi chạy PowerShell: {}", e);
            return 1;
        }
    };

    // Bind suspended process to Job Object + IO/Memory priority BEFORE first instruction runs!
    let _ = job.assign_handle(child.h_process);
    if !initial_paused {
        let _ = set_process_io_priority(child.h_process, initial_limits.io_priority);
        let _ = set_process_memory_priority(child.h_process, initial_limits.memory_priority);
    }
    child.resume();

    let _ = send_ipc(
        &mut writer,
        &ClientMsg::Started {
            job_id: job_id.clone(),
            child_pid: child.pid,
        },
    );

    // Live limit push listener thread (applies Solo -> Balanced -> Strict instantaneously!)
    let stop_flag = Arc::new(AtomicBool::new(false));
    let killed_flag = Arc::new(AtomicBool::new(false));
    let last_ram_mb = Arc::new(Mutex::new(0u64));
    {
        let job_c = Arc::clone(&job);
        let policy_c = Arc::clone(&current_policy);
        let stop_c = Arc::clone(&stop_flag);
        let killed_c = Arc::clone(&killed_flag);
        let ram_c = Arc::clone(&last_ram_mb);
        thread::spawn(move || {
            let mut line = String::new();
            while !stop_c.load(Ordering::Relaxed) {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let Ok(msg) = serde_json::from_str::<ServerMsg>(&line) else {
                            continue;
                        };
                        match msg {
                            ServerMsg::UpdateLimits {
                                tier,
                                paused,
                                limits,
                                logical_cpus: cpus,
                            } => {
                                let cur_mb = *ram_c.lock().unwrap();
                                // Safe dynamic RAM cap: never cut below active commit + 512 MB mid-run
                                let safe_ram_cap = limits.job_ram_cap_mb.max(cur_mb + 512);
                                job_c.apply_tier(&limits, cpus.max(1), paused, Some(safe_ram_cap));
                                // NEVER force EmptyWorkingSet on actively running jobs (causes massive HDD page faults even when RAM is 50% free!)
                                // RAM trimming is handled selectively by watchdog_loop only when system RAM >= ram_trim_threshold_pct on idle procs.
                                for pid in job_c.pids() {
                                    let _ = govern_pid_soft(pid, &limits, cpus.max(1), paused, false);
                                }
                                *policy_c.lock().unwrap() = (tier, paused, limits);
                            }
                            ServerMsg::Kill { reason } => {
                                eprintln!("[agy-guard] Dừng khẩn cấp: {}", reason);
                                killed_c.store(true, Ordering::SeqCst);
                                job_c.terminate(137);
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
        });
    }

    // Monitor child process every 1s: enforce IO/Memory priority on any newly spawned grandchildren & send metrics
    let mut prev_samples: HashMap<u32, (ProcSample, Instant)> = HashMap::new();
    let mut seen_pids: HashMap<u32, ()> = HashMap::new();
    seen_pids.insert(child.pid, ());

    while !child.wait_timeout_ms(1000) {
        if killed_flag.load(Ordering::Relaxed) {
            break;
        }
        let now = Instant::now();
        let pids = job.pids();
        let (_, paused, limits) = current_policy.lock().unwrap().clone();

        let mut total_cpu = 0.0f64;
        let mut total_ram_mb = 0.0f64;
        let mut total_commit_mb = 0.0f64;
        let mut total_read_mbps = 0.0f64;
        let mut total_write_mbps = 0.0f64;

        for &pid in &pids {
            // Ensure grandchildren spawned inside PowerShell also get exact IO & Memory priority
            if !seen_pids.contains_key(&pid) {
                let _ = govern_pid_soft(pid, &limits, logical_cpus, paused, false);
                seen_pids.insert(pid, ());
            }
            if let Some(s) = sample_process(pid) {
                total_ram_mb += s.working_set_bytes as f64 / (1024.0 * 1024.0);
                total_commit_mb += s.commit_bytes as f64 / (1024.0 * 1024.0);
                if let Some((prev, prev_t)) = prev_samples.get(&pid) {
                    let dt = now.saturating_duration_since(*prev_t).as_secs_f64().max(0.05);
                    let d_cpu = s.cpu_100ns.saturating_sub(prev.cpu_100ns) as f64 / 10_000_000.0;
                    total_cpu += ((d_cpu / (dt * logical_cpus as f64)) * 100.0).clamp(0.0, 100.0);
                    total_read_mbps +=
                        s.io_read_bytes.saturating_sub(prev.io_read_bytes) as f64 / (1024.0 * 1024.0) / dt;
                    total_write_mbps +=
                        s.io_write_bytes.saturating_sub(prev.io_write_bytes) as f64 / (1024.0 * 1024.0) / dt;
                }
                prev_samples.insert(pid, (s, now));
            }
        }
        *last_ram_mb.lock().unwrap() = total_commit_mb.max(total_ram_mb) as u64;

        let _ = send_ipc(
            &mut writer,
            &ClientMsg::Metrics {
                job_id: job_id.clone(),
                cpu_pct: (total_cpu.min(100.0) * 10.0).round() / 10.0,
                ram_mb: (total_ram_mb * 10.0).round() / 10.0,
                io_read_mbps: (total_read_mbps * 100.0).round() / 100.0,
                io_write_mbps: (total_write_mbps * 100.0).round() / 100.0,
                process_count: pids.len(),
            },
        );
    }

    stop_flag.store(true, Ordering::Relaxed);
    let code = if killed_flag.load(Ordering::Relaxed) {
        137
    } else {
        child.exit_code()
    };
    let _ = send_ipc(
        &mut writer,
        &ClientMsg::Done {
            job_id,
            exit_code: code,
        },
    );

    if let Some(p) = cleanup_script_path {
        let _ = fs::remove_file(p);
    }
    // Dropping `job` closes the JobObject handle with KILL_ON_JOB_CLOSE -> cleans any stray child processes
    drop(job);
    code
}

fn build_env_overrides(
    limits: &TierConfig,
    logical_cpus: u32,
    paused: bool,
) -> HashMap<String, String> {
    let mut env = HashMap::new();
    if paused {
        return env;
    }
    let threads = limits.env_max_threads.min(logical_cpus.max(1)).max(1);
    let t = threads.to_string();
    let set_if_absent = |map: &mut HashMap<String, String>, key: &str, val: String| {
        if std::env::var(key).is_err() {
            map.insert(key.to_string(), val);
        }
    };

    set_if_absent(&mut env, "CARGO_BUILD_JOBS", t.clone());
    set_if_absent(&mut env, "RAYON_NUM_THREADS", t.clone());
    set_if_absent(&mut env, "OMP_NUM_THREADS", t.clone());
    set_if_absent(&mut env, "MKL_NUM_THREADS", t.clone());
    set_if_absent(&mut env, "OPENBLAS_NUM_THREADS", t.clone());
    set_if_absent(&mut env, "NUMEXPR_NUM_THREADS", t.clone());
    set_if_absent(
        &mut env,
        "UV_THREADPOOL_SIZE",
        threads.max(4).to_string(),
    );
    set_if_absent(&mut env, "AGY_GUARD_ACTIVE", "1".to_string());

    let existing_node_opts = std::env::var("NODE_OPTIONS").unwrap_or_default();
    if !existing_node_opts.contains("--max-old-space-size") {
        let merged = if existing_node_opts.trim().is_empty() {
            format!("--max-old-space-size={}", limits.node_max_old_space_mb)
        } else {
            format!(
                "{} --max-old-space-size={}",
                existing_node_opts.trim(),
                limits.node_max_old_space_mb
            )
        };
        env.insert("NODE_OPTIONS".to_string(), merged);
    }
    env
}

fn build_powershell_cmdline(original_script: &str) -> (String, Option<PathBuf>) {
    let ps_exe = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    let wrapped = format!(
        "try {{ $OutputEncoding = [System.Text.UTF8Encoding]::new($false); [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); [Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false) }} catch {{}}\n{}",
        original_script
    );
    let encoded = base64::encode_utf16le_base64(&wrapped);
    if encoded.len() <= 20_000 {
        (
            format!("\"{}\" -NoLogo -NoProfile -EncodedCommand {}", ps_exe, encoded),
            None,
        )
    } else {
        // Fallback: write UTF-8 with BOM .ps1 so Windows PowerShell 5.1 reads Unicode cleanly
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!(
            "agy-guard-run-{}-{}.ps1",
            std::process::id(),
            ts
        ));
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(wrapped.as_bytes());
        let _ = fs::write(&tmp, &bytes);
        (
            format!(
                "\"{}\" -NoLogo -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
                ps_exe,
                tmp.to_string_lossy()
            ),
            Some(tmp),
        )
    }
}

fn run_unthrottled_powershell(original_script: &str) -> i32 {
    let (ps_cmdline, cleanup) = build_powershell_cmdline(original_script);
    let code = match SpawnedProcess::spawn_suspended(&ps_cmdline, None, &HashMap::new()) {
        Ok(c) => {
            c.resume();
            while !c.wait_timeout_ms(500) {}
            c.exit_code()
        }
        Err(_) => 1,
    };
    if let Some(p) = cleanup {
        let _ = fs::remove_file(p);
    }
    code
}

fn send_ipc(writer: &mut TcpStream, msg: &ClientMsg) -> std::io::Result<()> {
    let line = serde_json::to_string(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    writer.write_all(line.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub fn decode_exec_command(cmd_b64: Option<&str>, cmd_file: Option<&str>) -> Result<String, String> {
    if let Some(b64) = cmd_b64 {
        let bytes = base64::decode(b64)?;
        return String::from_utf8(bytes).map_err(|e| format!("utf8 decode error: {}", e));
    }
    if let Some(path) = cmd_file {
        let content = fs::read_to_string(path).map_err(|e| format!("read cmd-file failed: {}", e))?;
        let _ = fs::remove_file(path);
        return Ok(content);
    }
    Err("missing --cmd-b64 or --cmd-file".to_string())
}

pub fn run_quick_self_check() -> String {
    format!("logical_cpus={}", logical_cpu_count())
}
