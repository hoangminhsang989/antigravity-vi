use crate::base64;
use crate::config::{ClassifierConfig, Config};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn run_pre_tool_hook(config_path: &Path) {
    let mut stdin_buf = String::new();
    if std::io::stdin().read_to_string(&mut stdin_buf).is_err() || stdin_buf.trim().is_empty() {
        emit_allow();
        return;
    }

    let Ok(payload) = serde_json::from_str::<Value>(&stdin_buf) else {
        emit_allow();
        return;
    };

    let tool_name = payload
        .pointer("/toolCall/name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if tool_name != "run_command" && tool_name != "execute_command" {
        emit_allow();
        return;
    }

    let (cmd_key, cmd) = if let Some(s) = payload
        .pointer("/toolCall/args/CommandLine")
        .and_then(|v| v.as_str())
    {
        ("CommandLine", s)
    } else if let Some(s) = payload
        .pointer("/toolCall/args/commandLine")
        .and_then(|v| v.as_str())
    {
        ("commandLine", s)
    } else {
        emit_allow();
        return;
    };
    if cmd.trim().is_empty() {
        emit_allow();
        return;
    }

    // Never recurse on agy-guard itself
    let cmd_lower = cmd.to_ascii_lowercase();
    if cmd_lower.contains("agy-guard") {
        emit_allow();
        return;
    }

    let is_daemon = payload
        .pointer("/toolCall/args/IsDaemon")
        .or_else(|| payload.pointer("/toolCall/args/isDaemon"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let cfg = Config::load_or_create(config_path);
    // Quick ping to daemon (150ms fail-open)
    let Some(ping) = ping_daemon(cfg.http_port) else {
        emit_allow();
        return;
    };

    let paused = ping.get("paused").and_then(|v| v.as_bool()).unwrap_or(false);
    let hook_enabled = ping
        .get("hook_enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if paused || !hook_enabled {
        emit_allow();
        return;
    }

    let classifier: ClassifierConfig = ping
        .get("classifier")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(cfg.classifier);

    let exec_mode = if is_daemon {
        "daemon"
    } else if should_wrap_as_heavy(cmd, &classifier) {
        "heavy"
    } else {
        emit_allow();
        return;
    };

    let session_id = payload
        .get("conversationId")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let cwd = payload
        .get("cwd")
        .and_then(|v| v.as_str())
        .or_else(|| {
            payload
                .pointer("/workspacePaths/0")
                .and_then(|v| v.as_str())
        })
        .unwrap_or("C:\\");

    let drive = detect_target_drive(cwd, cmd);
    let exe_path = match std::env::current_exe() {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => {
            emit_allow();
            return;
        }
    };

    let safe_session: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    let safe_session = if safe_session.is_empty() {
        "default".to_string()
    } else {
        safe_session
    };

    let b64 = base64::encode(cmd.as_bytes());
    let wrapped_cmd = if b64.len() <= 14_000 {
        format!(
            "& \"{}\" exec --session \"{}\" --drive \"{}\" --mode \"{}\" --cmd-b64 \"{}\"",
            exe_path, safe_session, drive, exec_mode, b64
        )
    } else {
        // Large script fallback via temp file (deleted immediately by exec runner)
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path = std::env::temp_dir().join(format!(
            "agy-guard-cmd-{}-{}.txt",
            std::process::id(),
            ts
        ));
        if fs::write(&tmp_path, cmd.as_bytes()).is_err() {
            emit_allow();
            return;
        }
        format!(
            "& \"{}\" exec --session \"{}\" --drive \"{}\" --mode \"{}\" --cmd-file \"{}\"",
            exe_path,
            safe_session,
            drive,
            exec_mode,
            tmp_path.to_string_lossy()
        )
    };

    let mut ow = serde_json::Map::new();
    ow.insert(cmd_key.to_string(), Value::String(wrapped_cmd));
    let out = serde_json::json!({
        "decision": "allow",
        "overwrite": Value::Object(ow)
    });
    println!("{}", out);
}

fn emit_allow() {
    println!("{{\"decision\":\"allow\"}}");
}

pub fn ping_daemon(http_port: u16) -> Option<Value> {
    let addr: SocketAddr = ([127, 0, 0, 1], http_port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(150)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
    let req = format!(
        "GET /api/ping HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        http_port
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = Vec::with_capacity(2048);
    let _ = stream.read_to_end(&mut resp);
    let pos = resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    serde_json::from_slice(&resp[pos + 4..]).ok()
}

pub fn should_wrap_as_heavy(cmd: &str, classifier: &ClassifierConfig) -> bool {
    let trimmed = cmd.trim();
    let lower = trimmed.to_ascii_lowercase();

    // Fast path for tiny single read-only commands
    let is_single_short = trimmed.len() <= 140
        && !trimmed.contains('\n')
        && !trimmed.contains(';')
        && !trimmed.contains('|');
    if is_single_short {
        for pref in &classifier.light_prefixes {
            if lower.starts_with(&pref.to_ascii_lowercase()) {
                return false;
            }
        }
    }

    if classifier.wrap_all_non_trivial {
        return true;
    }

    for kw in &classifier.heavy_keywords {
        if !kw.is_empty() && lower.contains(&kw.to_ascii_lowercase()) {
            return true;
        }
    }

    // Pure read-only PowerShell inspection commands should not queue behind heavy builds
    let readonly_starts = [
        "get-process",
        "get-ciminstance",
        "get-childitem",
        "get-content",
        "get-item",
        "get-psdrive",
        "get-winevent",
        "write-output",
    ];
    if readonly_starts.iter().any(|p| lower.starts_with(p))
        && !lower.contains("-recurse")
        && !lower.contains("out-file")
        && !lower.contains("set-content")
        && !lower.contains("copy-item")
        && !lower.contains("remove-item")
    {
        return false;
    }

    // Long multi-step scripts also tend to spawn tools/loops
    trimmed.len() >= 220 || trimmed.contains('\n')
}

pub fn detect_target_drive(cwd: &str, cmd: &str) -> String {
    // 1. If command explicitly changes working directory (Set-Location / cd / sl / Push-Location), honor that drive first!
    let lower = cmd.to_ascii_lowercase();
    for marker in ["set-location", "push-location", "cd ", "sl "] {
        if let Some(pos) = lower.find(marker) {
            let rest = &cmd[pos + marker.len()..];
            let trimmed = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == '-');
            let b = trimmed.as_bytes();
            if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                return (b[0] as char).to_ascii_uppercase().to_string();
            }
            // Also check "-Path X:\"
            if let Some(p_idx) = rest.to_ascii_lowercase().find("-path") {
                let after = rest[p_idx + 5..].trim_start_matches(|c: char| c.is_whitespace() || c == '\'' || c == '"');
                let ab = after.as_bytes();
                if ab.len() >= 2 && ab[0].is_ascii_alphabetic() && ab[1] == b':' {
                    return (ab[0] as char).to_ascii_uppercase().to_string();
                }
            }
        }
    }

    let mut touched: Vec<char> = Vec::new();
    let mut push_drive = |ch: char| {
        let up = ch.to_ascii_uppercase();
        if up.is_ascii_alphabetic() && !touched.contains(&up) {
            touched.push(up);
        }
    };

    // Inspect cwd
    let cwd_bytes = cwd.as_bytes();
    if cwd_bytes.len() >= 2 && cwd_bytes[1] == b':' {
        push_drive(cwd_bytes[0] as char);
    }

    // Scan command for drive patterns like "D:\" or "E:/"
    let bytes = cmd.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
        {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok {
                push_drive(bytes[i] as char);
            }
        }
    }

    // Prioritize slowest drives (D: HDD > E: DRAM-less SSD > cwd drive > C:)
    if touched.contains(&'D') {
        return "D".to_string();
    }
    if touched.contains(&'E') {
        return "E".to_string();
    }
    if let Some(&first) = touched.first() {
        return first.to_string();
    }
    "C".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_light_vs_heavy() {
        let c = ClassifierConfig::default();
        assert!(!should_wrap_as_heavy("git status --short", &c));
        assert!(!should_wrap_as_heavy("git rev-parse HEAD", &c));
        assert!(!should_wrap_as_heavy("Get-Process | Sort-Object WorkingSet64 -Descending | Select-Object -First 20 Name, Id, WorkingSet64, CPU, PriorityClass | Format-Table -AutoSize; Write-Output 'done done done done done done done done done'", &c));
        assert!(should_wrap_as_heavy("python -m pytest tests/ -v", &c));
        assert!(should_wrap_as_heavy("cargo build --release", &c));
        assert!(should_wrap_as_heavy("npm run build", &c));
    }

    #[test]
    fn detects_slowest_drive() {
        assert_eq!(detect_target_drive("C:\\Users\\a", "pytest D:\\proj\\t.py"), "D");
        assert_eq!(detect_target_drive("E:\\auto-3d", "python run.py"), "E");
        assert_eq!(detect_target_drive("C:\\work", "cargo test"), "C");
        assert_eq!(detect_target_drive("D:\\tool-anti", "Set-Location E:\\auto-3d; python test.py"), "E");
        assert_eq!(detect_target_drive("C:\\work", "Set-Location 'd:\\GAME\\HF\\rust-cfvn'; cargo clippy"), "D");
    }
}
