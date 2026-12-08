use crate::config::{GuardMode, TierConfig, TierLevel};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecMode {
    Heavy,
    Daemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Acquire {
        job_id: String,
        session_id: String,
        drive: String,
        mode: ExecMode,
        cmd_preview: String,
        wrapper_pid: u32,
    },
    Started {
        job_id: String,
        child_pid: u32,
    },
    Metrics {
        job_id: String,
        cpu_pct: f64,
        ram_mb: f64,
        io_read_mbps: f64,
        io_write_mbps: f64,
        process_count: usize,
    },
    Done {
        job_id: String,
        exit_code: i32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Queued {
        position: usize,
        active_global: usize,
        max_global: usize,
        reason: String,
    },
    Grant {
        tier: TierLevel,
        paused: bool,
        limits: TierConfig,
        logical_cpus: u32,
    },
    UpdateLimits {
        tier: TierLevel,
        paused: bool,
        limits: TierConfig,
        logical_cpus: u32,
    },
    Kill {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobView {
    pub job_id: String,
    pub session_id: String,
    pub drive: String,
    pub mode: ExecMode,
    pub state: String,
    pub queue_pos: usize,
    pub wait_reason: String,
    pub cmd_preview: String,
    pub wrapper_pid: u32,
    pub child_pid: u32,
    pub elapsed_sec: u64,
    pub queued_sec: u64,
    pub cpu_pct: f64,
    pub ram_mb: f64,
    pub io_read_mbps: f64,
    pub io_write_mbps: f64,
    pub process_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovernedProcessView {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub ram_mb: f64,
    pub cpu_pct: f64,
    pub io_read_kbps: f64,
    pub io_write_kbps: f64,
    pub priority: String,
    pub in_pool_job: bool,
    pub wrapped_by_exec: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEntry {
    pub ts_unix: u64,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStats {
    pub cpu_pct: f64,
    pub logical_cpus: u32,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_pct: f64,
    pub worker_ram_mb: f64,
    pub worker_cpu_pct: f64,
    pub worker_io_read_mbps: f64,
    pub worker_io_write_mbps: f64,
    pub antigravity_procs: usize,
    pub governed_procs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonSnapshot {
    pub version: String,
    pub uptime_sec: u64,
    pub mode: GuardMode,
    pub active_tier: TierLevel,
    pub paused: bool,
    pub tier_reason: String,
    pub active_limits: TierConfig,
    pub system: SystemStats,
    pub active_sessions: usize,
    pub running_heavy: usize,
    pub running_daemons: usize,
    pub queued_jobs: usize,
    pub total_jobs_completed: u64,
    pub total_jobs_queued: u64,
    pub total_ram_trims: u64,
    pub jobs: Vec<JobView>,
    pub processes: Vec<GovernedProcessView>,
    pub recent_events: Vec<EventEntry>,
}
