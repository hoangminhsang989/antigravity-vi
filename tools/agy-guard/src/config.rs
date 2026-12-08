use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardMode {
    Auto,
    Solo,
    Balanced,
    Strict,
    Paused,
}

impl GuardMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            GuardMode::Auto => "auto",
            GuardMode::Solo => "solo",
            GuardMode::Balanced => "balanced",
            GuardMode::Strict => "strict",
            GuardMode::Paused => "paused",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(GuardMode::Auto),
            "solo" => Some(GuardMode::Solo),
            "balanced" => Some(GuardMode::Balanced),
            "strict" => Some(GuardMode::Strict),
            "paused" | "pause" | "off" => Some(GuardMode::Paused),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierLevel {
    Solo,
    Balanced,
    Strict,
}

impl TierLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            TierLevel::Solo => "solo",
            TierLevel::Balanced => "balanced",
            TierLevel::Strict => "strict",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuPriority {
    Normal,
    BelowNormal,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IoPriority {
    Normal,
    Low,
    VeryLow,
}

impl IoPriority {
    pub fn as_win32(&self) -> u32 {
        match self {
            IoPriority::VeryLow => 0,
            IoPriority::Low => 1,
            IoPriority::Normal => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryPriority {
    Normal,
    BelowNormal,
    Low,
    VeryLow,
}

impl MemoryPriority {
    pub fn as_win32(&self) -> u32 {
        match self {
            MemoryPriority::VeryLow => 1,
            MemoryPriority::Low => 2,
            MemoryPriority::BelowNormal => 4,
            MemoryPriority::Normal => 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveIoLimit {
    pub enabled: bool,
    pub max_mbps: u64,
    pub max_iops: u64,
}

impl Default for DriveIoLimit {
    fn default() -> Self {
        Self {
            enabled: false,
            max_mbps: 100,
            max_iops: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TierConfig {
    pub cpu_cap_pct: u32,
    pub reserve_threads: u32,
    pub cpu_priority: CpuPriority,
    pub io_priority: IoPriority,
    pub memory_priority: MemoryPriority,
    pub job_ram_cap_mb: u64,
    pub pool_ram_cap_mb: u64,
    pub env_max_threads: u32,
    pub node_max_old_space_mb: u32,
    pub drive_io_limits: BTreeMap<String, DriveIoLimit>,
}

impl Default for TierConfig {
    fn default() -> Self {
        Self::balanced_default()
    }
}

impl TierConfig {
    pub fn solo_default() -> Self {
        let mut drives = BTreeMap::new();
        drives.insert(
            "C".to_string(),
            DriveIoLimit {
                enabled: false,
                max_mbps: 400,
                max_iops: 0,
            },
        );
        drives.insert(
            "E".to_string(),
            DriveIoLimit {
                enabled: false,
                max_mbps: 300,
                max_iops: 0,
            },
        );
        drives.insert(
            "D".to_string(),
            DriveIoLimit {
                enabled: true,
                max_mbps: 120,
                max_iops: 0,
            },
        );
        Self {
            cpu_cap_pct: 98,
            reserve_threads: 0,
            cpu_priority: CpuPriority::Normal,
            io_priority: IoPriority::Normal,
            memory_priority: MemoryPriority::Normal,
            job_ram_cap_mb: 12288,
            pool_ram_cap_mb: 24576,
            env_max_threads: 10,
            node_max_old_space_mb: 6144,
            drive_io_limits: drives,
        }
    }

    pub fn balanced_default() -> Self {
        let mut drives = BTreeMap::new();
        drives.insert(
            "C".to_string(),
            DriveIoLimit {
                enabled: false,
                max_mbps: 350,
                max_iops: 0,
            },
        );
        drives.insert(
            "E".to_string(),
            DriveIoLimit {
                enabled: false,
                max_mbps: 250,
                max_iops: 0,
            },
        );
        drives.insert(
            "D".to_string(),
            DriveIoLimit {
                enabled: true,
                max_mbps: 75,
                max_iops: 0,
            },
        );
        Self {
            cpu_cap_pct: 90,
            reserve_threads: 1,
            cpu_priority: CpuPriority::BelowNormal,
            io_priority: IoPriority::Normal,
            memory_priority: MemoryPriority::Normal,
            job_ram_cap_mb: 8192,
            pool_ram_cap_mb: 22528,
            env_max_threads: 8,
            node_max_old_space_mb: 4096,
            drive_io_limits: drives,
        }
    }

    pub fn strict_default() -> Self {
        let mut drives = BTreeMap::new();
        drives.insert(
            "C".to_string(),
            DriveIoLimit {
                enabled: true,
                max_mbps: 250,
                max_iops: 0,
            },
        );
        drives.insert(
            "E".to_string(),
            DriveIoLimit {
                enabled: true,
                max_mbps: 150,
                max_iops: 0,
            },
        );
        drives.insert(
            "D".to_string(),
            DriveIoLimit {
                enabled: true,
                max_mbps: 40,
                max_iops: 0,
            },
        );
        Self {
            cpu_cap_pct: 82,
            reserve_threads: 1,
            cpu_priority: CpuPriority::BelowNormal,
            io_priority: IoPriority::Low,
            memory_priority: MemoryPriority::Normal,
            job_ram_cap_mb: 6144,
            pool_ram_cap_mb: 18432,
            env_max_threads: 6,
            node_max_old_space_mb: 4096,
            drive_io_limits: drives,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PressureConfig {
    pub balanced_jobs_gte: usize,
    pub strict_jobs_gte: usize,
    pub balanced_cpu_pct: f64,
    pub strict_cpu_pct: f64,
    pub balanced_ram_pct: f64,
    pub strict_ram_pct: f64,
    pub balanced_worker_io_mbps: f64,
    pub strict_worker_io_mbps: f64,
    pub relax_cooldown_sec: u64,
    pub ram_trim_threshold_pct: f64,
    pub ram_trim_min_process_mb: u64,
}

impl Default for PressureConfig {
    fn default() -> Self {
        Self {
            balanced_jobs_gte: 6,
            strict_jobs_gte: 10,
            balanced_cpu_pct: 82.0,
            strict_cpu_pct: 93.0,
            balanced_ram_pct: 82.0,
            strict_ram_pct: 90.0,
            balanced_worker_io_mbps: 120.0,
            strict_worker_io_mbps: 250.0,
            relax_cooldown_sec: 3,
            ram_trim_threshold_pct: 88.0,
            ram_trim_min_process_mb: 384,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClassifierConfig {
    pub wrap_all_non_trivial: bool,
    pub heavy_keywords: Vec<String>,
    pub light_prefixes: Vec<String>,
}

impl Default for ClassifierConfig {
    fn default() -> Self {
        Self {
            wrap_all_non_trivial: false,
            heavy_keywords: vec![
                "pytest",
                "cargo",
                "rustc",
                "npm",
                "npx",
                "pnpm",
                "yarn",
                "node",
                "python",
                "py ",
                "pip",
                "uv ",
                "pyinstaller",
                "msbuild",
                "dotnet",
                "tsc",
                "vite",
                "webpack",
                "esbuild",
                "next ",
                "cmake",
                "ninja",
                "make",
                "gcc",
                "clang",
                "cl.exe",
                "git clone",
                "git fetch",
                "git pull",
                "git gc",
                "git grep",
                "robocopy",
                "xcopy",
                "compress-archive",
                "expand-archive",
                "tar ",
                "7z",
                "rg ",
                "ripgrep",
                "select-string",
                "findstr",
                "ffmpeg",
                "docker",
                "playwright",
                "vitest",
                "jest",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            light_prefixes: vec![
                "git status",
                "git rev-parse",
                "git branch",
                "git log -1",
                "git log -n",
                "git diff --stat",
                "git diff --name-only",
                "pwd",
                "get-location",
                "echo ",
                "write-output ",
                "test-path ",
                "where.exe ",
                "get-command ",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub http_port: u16,
    pub ipc_port: u16,
    pub mode: GuardMode,
    pub poll_interval_ms: u64,
    pub hook_enabled: bool,
    pub queue_enabled: bool,
    pub share_speed_budget: bool,
    pub watchdog_enabled: bool,
    pub max_concurrent_global: usize,
    pub max_concurrent_per_session: usize,
    pub per_drive_concurrency: BTreeMap<String, usize>,
    pub govern_root_processes: Vec<String>,
    pub govern_extra_processes: Vec<String>,
    pub protected_processes: Vec<String>,
    pub pressure: PressureConfig,
    pub classifier: ClassifierConfig,
    pub tiers: TiersConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TiersConfig {
    pub solo: TierConfig,
    pub balanced: TierConfig,
    pub strict: TierConfig,
}

impl Default for TiersConfig {
    fn default() -> Self {
        Self {
            solo: TierConfig::solo_default(),
            balanced: TierConfig::balanced_default(),
            strict: TierConfig::strict_default(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut per_drive = BTreeMap::new();
        per_drive.insert("C".to_string(), 4);
        per_drive.insert("D".to_string(), 2);
        per_drive.insert("E".to_string(), 2);

        Self {
            http_port: 47890,
            ipc_port: 47891,
            mode: GuardMode::Auto,
            poll_interval_ms: 1000,
            hook_enabled: true,
            queue_enabled: false,
            share_speed_budget: true,
            watchdog_enabled: true,
            max_concurrent_global: 6,
            max_concurrent_per_session: 2,
            per_drive_concurrency: per_drive,
            govern_root_processes: vec!["language_server.exe".to_string()],
            govern_extra_processes: vec![],
            protected_processes: vec![
                "antigravity.exe".to_string(),
                "language_server.exe".to_string(),
                "agy-guard.exe".to_string(),
                "explorer.exe".to_string(),
                "dwm.exe".to_string(),
                "csrss.exe".to_string(),
                "system".to_string(),
                "conhost.exe".to_string(),
            ],
            pressure: PressureConfig::default(),
            classifier: ClassifierConfig::default(),
            tiers: TiersConfig::default(),
        }
    }
}

impl Config {
    pub fn tier(&self, level: TierLevel) -> &TierConfig {
        match level {
            TierLevel::Solo => &self.tiers.solo,
            TierLevel::Balanced => &self.tiers.balanced,
            TierLevel::Strict => &self.tiers.strict,
        }
    }

    pub fn drive_limit(&self, drive: &str) -> usize {
        let key = drive.trim().to_ascii_uppercase();
        self.per_drive_concurrency
            .get(&key)
            .copied()
            .unwrap_or(self.max_concurrent_global)
            .max(1)
    }

    pub fn sanitize(&mut self) {
        self.poll_interval_ms = self.poll_interval_ms.clamp(250, 10_000);
        self.max_concurrent_global = self.max_concurrent_global.clamp(1, 16);
        self.max_concurrent_per_session = self.max_concurrent_per_session.clamp(1, 8);
        for tier in [&mut self.tiers.solo, &mut self.tiers.balanced, &mut self.tiers.strict] {
            tier.cpu_cap_pct = tier.cpu_cap_pct.clamp(10, 100);
            tier.job_ram_cap_mb = tier.job_ram_cap_mb.clamp(512, 65536);
            tier.pool_ram_cap_mb = tier.pool_ram_cap_mb.clamp(1024, 65536);
            tier.env_max_threads = tier.env_max_threads.clamp(1, 32);
            tier.node_max_old_space_mb = tier.node_max_old_space_mb.clamp(256, 16384);
        }
    }

    pub fn load_or_create(path: &Path) -> Self {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<Config>(&raw) {
                cfg.sanitize();
                return cfg;
            }
        }
        let mut cfg = Config::default();
        cfg.sanitize();
        let _ = cfg.save(path);
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes())?;
        fs::rename(&tmp, path).or_else(|_| {
            fs::write(path, json.as_bytes())?;
            let _ = fs::remove_file(&tmp);
            Ok(())
        })
    }
}

pub fn default_config_path() -> PathBuf {
    if let Ok(p) = std::env::var("AGY_GUARD_CONFIG") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        // If running from target/release/agy-guard.exe, walk up to project root if Cargo.toml exists
        if let Some(dir) = exe.parent() {
            let direct = dir.join("config.json");
            if direct.exists() {
                return direct;
            }
            if let Some(p2) = dir.parent().and_then(|d| d.parent()) {
                if p2.join("Cargo.toml").exists() {
                    return p2.join("config.json");
                }
            }
            return direct;
        }
    }
    PathBuf::from("config.json")
}
