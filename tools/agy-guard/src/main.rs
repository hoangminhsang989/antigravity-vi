mod base64;
mod config;
mod daemon;
mod hook;
mod protocol;
mod runner;
mod win32;

use config::{default_config_path, Config, GuardMode};
use protocol::ExecMode;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(0);
    }

    let config_path = default_config_path();
    let sub = args[1].as_str();

    match sub {
        "daemon" => {
            if let Err(e) = daemon::run_daemon(config_path) {
                eprintln!("[agy-guard] Lỗi daemon: {}", e);
                process::exit(1);
            }
        }
        "hook" => {
            let event = args.get(2).map(|s| s.as_str()).unwrap_or("pre-tool");
            if event == "pre-tool" {
                hook::run_pre_tool_hook(&config_path);
            } else {
                println!("{{\"decision\":\"allow\"}}");
            }
        }
        "exec" => {
            let mut session = "default".to_string();
            let mut drive = "C".to_string();
            let mut mode = ExecMode::Heavy;
            let mut cmd_b64: Option<String> = None;
            let mut cmd_file: Option<String> = None;
            let mut raw_cmd: Option<String> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--session" => {
                        if let Some(v) = args.get(i + 1) {
                            session = v.clone();
                            i += 2;
                            continue;
                        }
                    }
                    "--drive" => {
                        if let Some(v) = args.get(i + 1) {
                            drive = v.clone();
                            i += 2;
                            continue;
                        }
                    }
                    "--mode" => {
                        if let Some(v) = args.get(i + 1) {
                            mode = if v.eq_ignore_ascii_case("daemon") {
                                ExecMode::Daemon
                            } else {
                                ExecMode::Heavy
                            };
                            i += 2;
                            continue;
                        }
                    }
                    "--cmd-b64" => {
                        if let Some(v) = args.get(i + 1) {
                            cmd_b64 = Some(v.clone());
                            i += 2;
                            continue;
                        }
                    }
                    "--cmd-file" => {
                        if let Some(v) = args.get(i + 1) {
                            cmd_file = Some(v.clone());
                            i += 2;
                            continue;
                        }
                    }
                    "--cmd" => {
                        if let Some(v) = args.get(i + 1) {
                            raw_cmd = Some(v.clone());
                            i += 2;
                            continue;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }

            let command_line = if let Some(raw) = raw_cmd {
                raw
            } else {
                match runner::decode_exec_command(cmd_b64.as_deref(), cmd_file.as_deref()) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("[agy-guard] Lỗi đọc lệnh: {}", e);
                        process::exit(2);
                    }
                }
            };

            let code = runner::run_guarded_exec(
                &config_path,
                runner::ExecArgs {
                    session_id: session,
                    drive,
                    mode,
                    command_line,
                },
            );
            process::exit(code);
        }
        "status" => {
            let cfg = Config::load_or_create(&config_path);
            match http_request(cfg.http_port, "GET", "/api/status", None) {
                Ok(body) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                        let mode = v["mode"].as_str().unwrap_or("?");
                        let tier = v["active_tier"].as_str().unwrap_or("?");
                        let reason = v["tier_reason"].as_str().unwrap_or("");
                        let cpu = v["system"]["cpu_pct"].as_f64().unwrap_or(0.0);
                        let ram_used = v["system"]["ram_used_gb"].as_f64().unwrap_or(0.0);
                        let ram_tot = v["system"]["ram_total_gb"].as_f64().unwrap_or(0.0);
                        let w_cpu = v["system"]["worker_cpu_pct"].as_f64().unwrap_or(0.0);
                        let w_ram = v["system"]["worker_ram_mb"].as_f64().unwrap_or(0.0);
                        let w_io = v["system"]["worker_io_read_mbps"].as_f64().unwrap_or(0.0)
                            + v["system"]["worker_io_write_mbps"].as_f64().unwrap_or(0.0);
                        let running = v["running_heavy"].as_u64().unwrap_or(0);
                        let queued = v["queued_jobs"].as_u64().unwrap_or(0);
                        let procs = v["system"]["governed_procs"].as_u64().unwrap_or(0);
                        println!(
                            "agy-guard v{} | Mode: {} | Tier: {} ({})",
                            v["version"].as_str().unwrap_or("?"),
                            mode.to_uppercase(),
                            tier.to_uppercase(),
                            reason
                        );
                        println!(
                            "Hệ thống: CPU {:.1}% | RAM {:.1}/{:.1} GB | Tool: CPU {:.1}%, RAM {:.0} MB, Disk {:.2} MB/s ({} tiến trình)",
                            cpu, ram_used, ram_tot, w_cpu, w_ram, w_io, procs
                        );
                        println!(
                            "Hàng đợi: đang chạy {} | đang chờ {} | Dashboard: http://127.0.0.1:{}",
                            running, queued, cfg.http_port
                        );
                    } else {
                        println!("{}", body);
                    }
                }
                Err(e) => {
                    eprintln!("Daemon chưa chạy ({}). Chạy: agy-guard daemon", e);
                    process::exit(1);
                }
            }
        }
        "mode" => {
            let target = args.get(2).map(|s| s.as_str()).unwrap_or("");
            if GuardMode::from_str(target).is_none() {
                eprintln!("Chế độ không hợp lệ. Dùng: auto | solo | balanced | strict | paused");
                process::exit(2);
            }
            let cfg = Config::load_or_create(&config_path);
            let payload = serde_json::json!({ "mode": target }).to_string();
            match http_request(cfg.http_port, "POST", "/api/mode", Some(&payload)) {
                Ok(body) => println!("{}", body),
                Err(e) => {
                    eprintln!("Không kết nối được daemon: {}", e);
                    process::exit(1);
                }
            }
        }
        "install-plugin" => {
            if let Err(e) = install_antigravity_plugin(&config_path) {
                eprintln!("Lỗi cài plugin Antigravity: {}", e);
                process::exit(1);
            }
        }
        "uninstall-plugin" => {
            if let Err(e) = uninstall_antigravity_plugin() {
                eprintln!("Lỗi gỡ plugin Antigravity: {}", e);
                process::exit(1);
            }
        }
        "self-check" => {
            println!("OK ({})", runner::run_quick_self_check());
        }
        _ => {
            print_usage();
            process::exit(2);
        }
    }
}

fn print_usage() {
    println!(
        "agy-guard — Bộ điều phối phiên & giới hạn tài nguyên CPU/RAM/Disk cho Antigravity\n\
         \n\
         Lệnh:\n\
           agy-guard daemon                          Chạy daemon điều phối + OS Watchdog + Dashboard\n\
           agy-guard status                          Xem trạng thái tài nguyên & hàng đợi hiện tại\n\
           agy-guard mode <auto|solo|balanced|strict|paused>   Đổi chế độ trực tiếp\n\
           agy-guard install-plugin                  Cài PreToolUse hook plugin vào ~/.gemini/config/plugins/agy-guard\n\
           agy-guard uninstall-plugin                Gỡ plugin khỏi Antigravity\n\
           agy-guard exec --drive D --cmd \"...\"      Chạy 1 lệnh thủ công dưới hàng đợi & Job Object\n\
           agy-guard hook pre-tool                   Điểm vào nội bộ cho Antigravity PreToolUse hook"
    );
}

fn http_request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<String, String> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let payload = body.unwrap_or("");
    let req = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        method,
        path,
        port,
        payload.len(),
        payload
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp).map_err(|e| e.to_string())?;
    let pos = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("invalid http response")?;
    Ok(String::from_utf8_lossy(&resp[pos + 4..]).to_string())
}

fn antigravity_plugin_dir() -> Result<PathBuf, String> {
    let home = std::env::var("USERPROFILE").map_err(|_| "USERPROFILE not set")?;
    Ok(PathBuf::from(home)
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("agy-guard"))
}

fn install_antigravity_plugin(config_path: &Path) -> Result<(), String> {
    let plugin_dir = antigravity_plugin_dir()?;
    fs::create_dir_all(&plugin_dir).map_err(|e| e.to_string())?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_string();

    // Ensure config.json exists next to workspace/exe
    let _ = Config::load_or_create(config_path);

    let plugin_json = serde_json::json!({
        "name": "agy-guard",
        "displayName": "Antigravity Resource Guard",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Multi-session command queue and Windows Job Object CPU/RAM/Disk I/O governor for Antigravity."
    });
    fs::write(
        plugin_dir.join("plugin.json"),
        serde_json::to_string_pretty(&plugin_json).unwrap(),
    )
    .map_err(|e| e.to_string())?;

    let hook_cmd = format!("\"{}\" hook pre-tool", exe_str);
    let hooks_json = serde_json::json!({
        "agy-guard-throttle": {
            "enabled": true,
            "PreToolUse": [
                {
                    "matcher": "run_command",
                    "hooks": [
                        {
                            "type": "command",
                            "command": hook_cmd,
                            "timeout": 5
                        }
                    ]
                }
            ]
        }
    });
    fs::write(
        plugin_dir.join("hooks.json"),
        serde_json::to_string_pretty(&hooks_json).unwrap(),
    )
    .map_err(|e| e.to_string())?;

    println!("Đã cài plugin Antigravity tại: {}", plugin_dir.display());
    println!("Hook command: {}", hook_cmd);
    Ok(())
}

fn uninstall_antigravity_plugin() -> Result<(), String> {
    let plugin_dir = antigravity_plugin_dir()?;
    if plugin_dir.exists() {
        fs::remove_dir_all(&plugin_dir).map_err(|e| e.to_string())?;
        println!("Đã gỡ plugin tại: {}", plugin_dir.display());
    } else {
        println!("Plugin chưa được cài đặt.");
    }
    Ok(())
}
