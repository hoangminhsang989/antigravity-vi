use crate::config::{Config, GuardMode, TierConfig, TierLevel};
use crate::protocol::{
    ClientMsg, DaemonSnapshot, EventEntry, ExecMode, GovernedProcessView, JobView, ServerMsg,
    SystemStats,
};
use crate::win32::{
    self, cpu_pct_delta, govern_pid_soft, kill_pid, logical_cpu_count, priority_class_label,
    sample_process, snapshot_processes, system_cpu_times, system_memory, trim_pid_ram, JobObject,
    ProcSample, SingleInstanceMutex, SystemCpuTimes,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DASHBOARD_HTML: &str = include_str!("dashboard.html");

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobState {
    Queued,
    Running,
}

struct LiveJob {
    job_id: String,
    session_id: String,
    drive: String,
    mode: ExecMode,
    state: JobState,
    wait_reason: String,
    cmd_preview: String,
    wrapper_pid: u32,
    child_pid: u32,
    enqueued_at: Instant,
    started_at: Option<Instant>,
    cpu_pct: f64,
    ram_mb: f64,
    io_read_mbps: f64,
    io_write_mbps: f64,
    process_count: usize,
    last_sent_sig: String,
    tx: Sender<ServerMsg>,
}

struct Coordinator {
    config: Config,
    config_path: PathBuf,
    started_at: Instant,
    logical_cpus: u32,
    active_tier: TierLevel,
    tier_reason: String,
    last_tier_pressure_at: Instant,
    escalate_streak: u32,
    jobs: HashMap<String, LiveJob>,
    queue_order: VecDeque<String>,
    last_granted_session: Option<String>,
    total_jobs_completed: u64,
    total_jobs_queued: u64,
    total_ram_trims: u64,
    system_stats: SystemStats,
    processes: Vec<GovernedProcessView>,
    events: VecDeque<EventEntry>,
    config_revision: u64,
}

impl Coordinator {
    fn new(config: Config, config_path: PathBuf) -> Self {
        let logical_cpus = logical_cpu_count();
        let initial_tier = match config.mode {
            GuardMode::Strict => TierLevel::Strict,
            GuardMode::Balanced => TierLevel::Balanced,
            _ => TierLevel::Solo,
        };
        let mut c = Self {
            config,
            config_path,
            started_at: Instant::now(),
            logical_cpus,
            active_tier: initial_tier,
            tier_reason: "Khởi động ổn định".to_string(),
            last_tier_pressure_at: Instant::now(),
            escalate_streak: 0,
            jobs: HashMap::new(),
            queue_order: VecDeque::new(),
            last_granted_session: None,
            total_jobs_completed: 0,
            total_jobs_queued: 0,
            total_ram_trims: 0,
            system_stats: SystemStats {
                cpu_pct: 0.0,
                logical_cpus,
                ram_used_gb: 0.0,
                ram_total_gb: 0.0,
                ram_pct: 0.0,
                worker_ram_mb: 0.0,
                worker_cpu_pct: 0.0,
                worker_io_read_mbps: 0.0,
                worker_io_write_mbps: 0.0,
                antigravity_procs: 0,
                governed_procs: 0,
            },
            processes: Vec::new(),
            events: VecDeque::with_capacity(120),
            config_revision: 1,
        };
        c.push_event(
            "info",
            format!(
                "Daemon khởi chạy ({} luồng CPU, chế độ: {}, HTTP :{}, IPC :{})",
                logical_cpus,
                c.config.mode.as_str(),
                c.config.http_port,
                c.config.ipc_port
            ),
        );
        c
    }

    fn push_event(&mut self, level: &str, message: String) {
        if self.events.len() >= 100 {
            self.events.pop_front();
        }
        self.events.push_back(EventEntry {
            ts_unix: unix_now(),
            level: level.to_string(),
            message,
        });
    }

    fn is_paused(&self) -> bool {
        self.config.mode == GuardMode::Paused
    }

    fn active_limits(&self) -> TierConfig {
        self.config.tier(self.active_tier).clone()
    }

    fn running_heavy_count(&self) -> usize {
        self.jobs
            .values()
            .filter(|j| j.state == JobState::Running && j.mode == ExecMode::Heavy)
            .count()
    }

    fn running_daemon_count(&self) -> usize {
        self.jobs
            .values()
            .filter(|j| j.state == JobState::Running && j.mode == ExecMode::Daemon)
            .count()
    }

    fn active_session_count(&self) -> usize {
        let mut sessions = HashSet::new();
        for j in self.jobs.values() {
            sessions.insert(j.session_id.as_str());
        }
        sessions.len()
    }

    fn is_job_cpu_busy(&self, j: &LiveJob) -> bool {
        if j.state != JobState::Running {
            return false;
        }
        let fresh = j
            .started_at
            .map(|t| t.elapsed() < Duration::from_secs(3))
            .unwrap_or(true);
        j.cpu_pct >= 5.0 || fresh
    }

    fn is_job_io_busy(&self, j: &LiveJob) -> bool {
        if j.state != JobState::Running {
            return false;
        }
        let fresh = j
            .started_at
            .map(|t| t.elapsed() < Duration::from_secs(3))
            .unwrap_or(true);
        // Use write bandwidth only: Windows GetProcessIoCounters ReadTransferCount includes
        // RAM page-cache hits (often 300+ MB/s on a 0% busy SSD).
        j.io_write_mbps >= 4.0 || fresh
    }

    fn busy_running_jobs_count(&self) -> usize {
        self.jobs
            .values()
            .filter(|j| j.mode == ExecMode::Heavy && (self.is_job_cpu_busy(j) || self.is_job_io_busy(j)))
            .count()
    }

    fn effective_limits_for_job(&self, job_id: &str) -> TierConfig {
        let mut lim = self.active_limits();
        if self.is_paused() || !self.config.share_speed_budget {
            return lim;
        }
        let tier_cap = lim.cpu_cap_pct as usize;
        let busy_cpu = self
            .jobs
            .values()
            .filter(|j| self.is_job_cpu_busy(j))
            .count()
            .max(1);
        if busy_cpu > 1 {
            // Work-conserving CPU budgeting: guarantee at least fair_share (>=25%),
            // and let this job borrow all unused CPU budget from siblings that are I/O-bound or light.
            let fair_cpu = ((tier_cap + busy_cpu - 1) / busy_cpu).clamp(25, tier_cap);
            let other_cpu: f64 = self
                .jobs
                .iter()
                .filter(|(id, j)| id.as_str() != job_id && j.state == JobState::Running)
                .map(|(_, j)| j.cpu_pct)
                .sum();
            let remaining_cpu = ((tier_cap as f64 - other_cpu).ceil().max(0.0)) as usize;
            let desired = fair_cpu.max(remaining_cpu).min(tier_cap);
            let quantized = if desired >= tier_cap {
                tier_cap
            } else {
                (((desired + 4) / 5) * 5).clamp(fair_cpu, tier_cap)
            };
            lim.cpu_cap_pct = quantized as u32;
        }
        for (drv, dlim) in lim.drive_io_limits.iter_mut() {
            if dlim.enabled && dlim.max_mbps > 0 {
                let max_mbps = dlim.max_mbps as usize;
                let busy_drv = self
                    .jobs
                    .values()
                    .filter(|j| j.drive.eq_ignore_ascii_case(drv) && self.is_job_io_busy(j))
                    .count()
                    .max(1);
                if busy_drv > 1 {
                    let fair_mbps = ((max_mbps + busy_drv - 1) / busy_drv).clamp(12, max_mbps);
                    let other_drv_write: f64 = self
                        .jobs
                        .iter()
                        .filter(|(id, j)| {
                            id.as_str() != job_id
                                && j.state == JobState::Running
                                && j.drive.eq_ignore_ascii_case(drv)
                        })
                        .map(|(_, j)| j.io_write_mbps)
                        .sum();
                    let remaining_mbps =
                        ((max_mbps as f64 - other_drv_write).ceil().max(0.0)) as usize;
                    let desired = fair_mbps.max(remaining_mbps).min(max_mbps);
                    let quantized = if desired >= max_mbps {
                        max_mbps
                    } else {
                        (((desired + 4) / 5) * 5).clamp(fair_mbps, max_mbps)
                    };
                    dlim.max_mbps = quantized as u64;
                }
            }
        }
        lim
    }

    fn limit_signature(&self, tier: TierLevel, paused: bool, lim: &TierConfig) -> String {
        let mut s = format!(
            "{:?}:{}:{}:{}:{:?}:{:?}:{:?}:{}",
            tier,
            paused,
            lim.cpu_cap_pct,
            lim.reserve_threads,
            lim.cpu_priority,
            lim.io_priority,
            lim.memory_priority,
            lim.job_ram_cap_mb
        );
        for (drv, d) in &lim.drive_io_limits {
            s.push_str(&format!("|{}:{}:{}:{}", drv, d.enabled as u8, d.max_mbps, d.max_iops));
        }
        s
    }

    fn can_run_heavy(&self, job: &LiveJob) -> Result<(), String> {
        if self.is_paused() || !self.config.queue_enabled {
            return Ok(());
        }
        let running_global = self.running_heavy_count();
        if running_global >= self.config.max_concurrent_global {
            return Err(format!(
                "Đạt giới hạn toàn máy ({}/{})",
                running_global, self.config.max_concurrent_global
            ));
        }

        let drive_limit = self.config.drive_limit(&job.drive);
        let running_drive = self
            .jobs
            .values()
            .filter(|j| {
                j.state == JobState::Running
                    && j.mode == ExecMode::Heavy
                    && j.drive.eq_ignore_ascii_case(&job.drive)
            })
            .count();
        if running_drive >= drive_limit {
            return Err(format!(
                "Khóa ổ đĩa {}: ({}/{})",
                job.drive, running_drive, drive_limit
            ));
        }

        let running_sess = self
            .jobs
            .values()
            .filter(|j| {
                j.state == JobState::Running
                    && j.mode == ExecMode::Heavy
                    && j.session_id == job.session_id
            })
            .count();
        if running_sess >= self.config.max_concurrent_per_session {
            // Allow if no other session is queued and global+drive still have room?
            // Keep per-session limit strict if another session is queued; otherwise still enforce cap to avoid one session starving PC.
            return Err(format!(
                "Giới hạn phiên ({}/{})",
                running_sess, self.config.max_concurrent_per_session
            ));
        }
        Ok(())
    }

    fn register_job(
        &mut self,
        job_id: String,
        session_id: String,
        drive: String,
        mode: ExecMode,
        cmd_preview: String,
        wrapper_pid: u32,
        tx: Sender<ServerMsg>,
    ) {
        let drive_norm = drive
            .trim()
            .chars()
            .next()
            .unwrap_or('C')
            .to_ascii_uppercase()
            .to_string();

        let job = LiveJob {
            job_id: job_id.clone(),
            session_id: session_id.clone(),
            drive: drive_norm.clone(),
            mode,
            state: JobState::Queued,
            wait_reason: String::new(),
            cmd_preview: cmd_preview.clone(),
            wrapper_pid,
            child_pid: 0,
            enqueued_at: Instant::now(),
            started_at: None,
            cpu_pct: 0.0,
            ram_mb: 0.0,
            io_read_mbps: 0.0,
            io_write_mbps: 0.0,
            process_count: 0,
            last_sent_sig: String::new(),
            tx,
        };

        let immediate = !self.config.queue_enabled || mode == ExecMode::Daemon || self.is_paused();
        self.jobs.insert(job_id.clone(), job);

        if immediate {
            self.grant_job(&job_id);
        } else {
            self.queue_order.push_back(job_id.clone());
            self.try_dispatch_queue();
            if let Some(j) = self.jobs.get(&job_id) {
                if j.state == JobState::Queued {
                    self.total_jobs_queued += 1;
                    self.push_event(
                        "warn",
                        format!(
                            "Xếp hàng [{}] ổ {}: ({}) — {}",
                            short_session(&session_id),
                            drive_norm,
                            j.wait_reason,
                            truncate_str(&cmd_preview, 64)
                        ),
                    );
                }
            }
        }
        self.recompute_tier_and_broadcast(0);
    }

    fn grant_job(&mut self, job_id: &str) {
        self.queue_order.retain(|id| id != job_id);
        let tier = self.active_tier;
        let paused = self.is_paused();
        let cpus = self.logical_cpus;

        let mut granted_session = None;
        let mut msg_log = None;
        // Mark Running first so effective_limits_for_job includes this job in busy counts!
        if let Some(job) = self.jobs.get_mut(job_id) {
            job.state = JobState::Running;
            job.started_at = Some(Instant::now());
            job.wait_reason.clear();
        }
        let limits = self.effective_limits_for_job(job_id);
        let sig = self.limit_signature(tier, paused, &limits);
        if let Some(job) = self.jobs.get_mut(job_id) {
            job.last_sent_sig = sig;
            granted_session = Some(job.session_id.clone());
            msg_log = Some(format!(
                "Chạy [{}] ổ {}: ({:?}, CPU≤{}%) — {}",
                short_session(&job.session_id),
                job.drive,
                job.mode,
                limits.cpu_cap_pct,
                truncate_str(&job.cmd_preview, 64)
            ));
            let _ = job.tx.send(ServerMsg::Grant {
                tier,
                paused,
                limits,
                logical_cpus: cpus,
            });
        }
        if let Some(s) = granted_session {
            self.last_granted_session = Some(s);
        }
        if let Some(m) = msg_log {
            self.push_event("info", m);
        }
        // Rebalance already-running sibling jobs so total CPU/Disk stays capped smoothly
        self.broadcast_limits_if_changed();
    }

    fn try_dispatch_queue(&mut self) {
        loop {
            // Find best eligible job: prefer a session different from last_granted_session (round-robin fairness)
            let mut chosen_idx: Option<usize> = None;
            let mut fallback_idx: Option<usize> = None;

            for (idx, jid) in self.queue_order.iter().enumerate() {
                let Some(job) = self.jobs.get(jid) else {
                    continue;
                };
                if job.state != JobState::Queued {
                    continue;
                }
                if self.can_run_heavy(job).is_ok() {
                    let is_same_as_last = self
                        .last_granted_session
                        .as_deref()
                        .map(|s| s == job.session_id)
                        .unwrap_or(false);
                    if !is_same_as_last {
                        chosen_idx = Some(idx);
                        break;
                    } else if fallback_idx.is_none() {
                        fallback_idx = Some(idx);
                    }
                }
            }

            let pick = chosen_idx.or(fallback_idx);
            let Some(idx) = pick else {
                break;
            };
            if let Some(jid) = self.queue_order.remove(idx) {
                self.grant_job(&jid);
            }
        }

        // Notify remaining queued jobs of their updated position & wait reason
        let active_global = self.running_heavy_count();
        let max_global = self.config.max_concurrent_global;
        let order_snapshot: Vec<String> = self.queue_order.iter().cloned().collect();
        for (pos, jid) in order_snapshot.iter().enumerate() {
            let reason = if let Some(job) = self.jobs.get(jid) {
                self.can_run_heavy(job).err().unwrap_or_default()
            } else {
                String::new()
            };
            if let Some(job) = self.jobs.get_mut(jid) {
                if job.state == JobState::Queued {
                    job.wait_reason = reason.clone();
                    let _ = job.tx.send(ServerMsg::Queued {
                        position: pos + 1,
                        active_global,
                        max_global,
                        reason,
                    });
                }
            }
        }
    }

    fn remove_job(&mut self, job_id: &str, exit_code: Option<i32>) {
        self.queue_order.retain(|id| id != job_id);
        if let Some(job) = self.jobs.remove(job_id) {
            self.total_jobs_completed += 1;
            let code_str = exit_code
                .map(|c| format!("exit={}", c))
                .unwrap_or_else(|| "disconnected".to_string());
            self.push_event(
                "info",
                format!(
                    "Xong [{}] ổ {}: ({}) — {}",
                    short_session(&job.session_id),
                    job.drive,
                    code_str,
                    truncate_str(&job.cmd_preview, 56)
                ),
            );
            self.try_dispatch_queue();
            self.recompute_tier_and_broadcast(0);
            self.broadcast_limits_if_changed();
        }
    }

    fn kill_job(&mut self, job_id: &str, reason: &str) -> bool {
        if let Some(job) = self.jobs.get(job_id) {
            let _ = job.tx.send(ServerMsg::Kill {
                reason: reason.to_string(),
            });
            if job.child_pid > 0 {
                let _ = kill_pid(job.child_pid);
            }
            if job.wrapper_pid > 0 {
                let _ = kill_pid(job.wrapper_pid);
            }
            self.push_event("warn", format!("Đã dừng job {}: {}", job_id, reason));
            true
        } else {
            false
        }
    }

    fn boost_job(&mut self, job_id: &str) -> bool {
        let is_queued = self
            .jobs
            .get(job_id)
            .map(|j| j.state == JobState::Queued)
            .unwrap_or(false);
        if is_queued {
            self.grant_job(job_id);
            self.try_dispatch_queue();
            self.recompute_tier_and_broadcast(0);
            true
        } else {
            false
        }
    }

    fn evaluate_auto_tier(&self, busy_unwrapped_workers: usize) -> (TierLevel, String, bool) {
        let p = &self.config.pressure;
        let active_jobs = self.busy_running_jobs_count() + self.queue_order.len();
        let effective_load_jobs = active_jobs.max(busy_unwrapped_workers);
        // Only count dirty writes for disk pressure — Windows ReadTransferCount counts RAM cache reads!
        let worker_write_io = self.system_stats.worker_io_write_mbps;
        let worker_cpu = self.system_stats.worker_cpu_pct;

        // Check Strict triggers first (real resource saturation only)
        if effective_load_jobs >= p.strict_jobs_gte {
            return (
                TierLevel::Strict,
                format!("{} tác vụ nặng đồng thời (≥ {})", effective_load_jobs, p.strict_jobs_gte),
                true,
            );
        }
        if self.system_stats.ram_pct >= p.strict_ram_pct {
            return (
                TierLevel::Strict,
                format!("RAM {:.0}% (≥ {:.0}%)", self.system_stats.ram_pct, p.strict_ram_pct),
                true,
            );
        }
        if self.system_stats.cpu_pct >= p.strict_cpu_pct && worker_cpu >= 25.0 {
            return (
                TierLevel::Strict,
                format!(
                    "CPU {:.0}% (tool {:.0}%, ≥ {:.0}%)",
                    self.system_stats.cpu_pct, worker_cpu, p.strict_cpu_pct
                ),
                false,
            );
        }
        if worker_write_io >= p.strict_worker_io_mbps {
            return (
                TierLevel::Strict,
                format!("Ghi đĩa tool {:.1} MB/s (≥ {:.0} MB/s)", worker_write_io, p.strict_worker_io_mbps),
                false,
            );
        }

        // Check Balanced triggers
        if effective_load_jobs >= p.balanced_jobs_gte {
            return (
                TierLevel::Balanced,
                format!("{} tác vụ nặng cùng lúc", effective_load_jobs),
                true,
            );
        }
        if self.system_stats.ram_pct >= p.balanced_ram_pct {
            return (
                TierLevel::Balanced,
                format!("RAM {:.0}% (≥ {:.0}%)", self.system_stats.ram_pct, p.balanced_ram_pct),
                true,
            );
        }
        if self.system_stats.cpu_pct >= p.balanced_cpu_pct && worker_cpu >= 20.0 {
            return (
                TierLevel::Balanced,
                format!(
                    "CPU {:.0}% (tool {:.0}%, ≥ {:.0}%)",
                    self.system_stats.cpu_pct, worker_cpu, p.balanced_cpu_pct
                ),
                false,
            );
        }
        if worker_write_io >= p.balanced_worker_io_mbps {
            return (
                TierLevel::Balanced,
                format!("Ghi đĩa tool {:.1} MB/s (≥ {:.0} MB/s)", worker_write_io, p.balanced_worker_io_mbps),
                false,
            );
        }

        (TierLevel::Solo, "Tài nguyên thoáng — chạy tốc độ tối đa".to_string(), true)
    }

    fn recompute_tier_and_broadcast(&mut self, busy_unwrapped_workers: usize) -> bool {
        let (target_tier, target_reason, immediate) = match self.config.mode {
            GuardMode::Auto => self.evaluate_auto_tier(busy_unwrapped_workers),
            GuardMode::Solo => (TierLevel::Solo, "Chế độ thủ công: Solo".to_string(), true),
            GuardMode::Balanced => (TierLevel::Balanced, "Chế độ thủ công: Balanced".to_string(), true),
            GuardMode::Strict => (TierLevel::Strict, "Chế độ thủ công: Strict".to_string(), true),
            GuardMode::Paused => (TierLevel::Solo, "Đang tạm dừng điều phối".to_string(), true),
        };

        let mut changed = false;
        if self.config.mode == GuardMode::Auto {
            if target_tier > self.active_tier {
                if immediate {
                    self.active_tier = target_tier;
                    self.tier_reason = target_reason;
                    self.last_tier_pressure_at = Instant::now();
                    self.escalate_streak = 0;
                    changed = true;
                } else {
                    // Debounce transient 1s CPU/IO spikes: require 3 consecutive polls before tightening
                    self.escalate_streak = self.escalate_streak.saturating_add(1);
                    if self.escalate_streak >= 3 {
                        self.active_tier = target_tier;
                        self.tier_reason = target_reason;
                        self.last_tier_pressure_at = Instant::now();
                        self.escalate_streak = 0;
                        changed = true;
                    }
                }
            } else if target_tier == self.active_tier {
                self.escalate_streak = 0;
                if target_tier > TierLevel::Solo {
                    self.last_tier_pressure_at = Instant::now();
                }
                self.tier_reason = target_reason;
            } else {
                self.escalate_streak = 0;
                // De-escalate only after cooldown
                let cooldown = Duration::from_secs(self.config.pressure.relax_cooldown_sec);
                if self.last_tier_pressure_at.elapsed() >= cooldown {
                    self.active_tier = target_tier;
                    self.tier_reason = target_reason;
                    changed = true;
                }
            }
        } else if target_tier != self.active_tier || self.tier_reason != target_reason {
            self.escalate_streak = 0;
            if target_tier != self.active_tier {
                changed = true;
            }
            self.active_tier = target_tier;
            self.tier_reason = target_reason;
        }

        if changed {
            self.push_event(
                if self.active_tier == TierLevel::Strict {
                    "warn"
                } else {
                    "info"
                },
                format!(
                    "Chuyển tầng tài nguyên → {} ({})",
                    self.active_tier.as_str().to_uppercase(),
                    self.tier_reason
                ),
            );
            self.broadcast_limits();
        } else {
            self.broadcast_limits_if_changed();
        }
        changed
    }

    fn broadcast_limits(&mut self) {
        let tier = self.active_tier;
        let paused = self.is_paused();
        let cpus = self.logical_cpus;
        let job_ids: Vec<String> = self
            .jobs
            .iter()
            .filter(|(_, j)| j.state == JobState::Running)
            .map(|(id, _)| id.clone())
            .collect();
        for id in job_ids {
            let limits = self.effective_limits_for_job(&id);
            let sig = self.limit_signature(tier, paused, &limits);
            if let Some(job) = self.jobs.get_mut(&id) {
                job.last_sent_sig = sig;
                let _ = job.tx.send(ServerMsg::UpdateLimits {
                    tier,
                    paused,
                    limits,
                    logical_cpus: cpus,
                });
            }
        }
    }

    fn broadcast_limits_if_changed(&mut self) {
        let tier = self.active_tier;
        let paused = self.is_paused();
        let cpus = self.logical_cpus;
        let job_ids: Vec<String> = self
            .jobs
            .iter()
            .filter(|(_, j)| j.state == JobState::Running)
            .map(|(id, _)| id.clone())
            .collect();
        for id in job_ids {
            let limits = self.effective_limits_for_job(&id);
            let sig = self.limit_signature(tier, paused, &limits);
            if let Some(job) = self.jobs.get_mut(&id) {
                if job.last_sent_sig != sig {
                    job.last_sent_sig = sig;
                    let _ = job.tx.send(ServerMsg::UpdateLimits {
                        tier,
                        paused,
                        limits,
                        logical_cpus: cpus,
                    });
                }
            }
        }
    }

    fn wrapped_root_pids(&self) -> HashSet<u32> {
        let mut s = HashSet::new();
        for j in self.jobs.values() {
            if j.wrapper_pid > 0 {
                s.insert(j.wrapper_pid);
            }
            if j.child_pid > 0 {
                s.insert(j.child_pid);
            }
        }
        s
    }

    fn snapshot(&self) -> DaemonSnapshot {
        let now = Instant::now();
        let mut jobs_out: Vec<JobView> = Vec::with_capacity(self.jobs.len());
        let queue_pos_map: HashMap<&String, usize> = self
            .queue_order
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i + 1))
            .collect();

        for job in self.jobs.values() {
            let (elapsed_sec, queued_sec) = match job.started_at {
                Some(st) => (
                    now.saturating_duration_since(st).as_secs(),
                    st.saturating_duration_since(job.enqueued_at).as_secs(),
                ),
                None => (0, now.saturating_duration_since(job.enqueued_at).as_secs()),
            };
            jobs_out.push(JobView {
                job_id: job.job_id.clone(),
                session_id: job.session_id.clone(),
                drive: job.drive.clone(),
                mode: job.mode,
                state: match job.state {
                    JobState::Queued => "queued".to_string(),
                    JobState::Running => "running".to_string(),
                },
                queue_pos: queue_pos_map.get(&job.job_id).copied().unwrap_or(0),
                wait_reason: job.wait_reason.clone(),
                cmd_preview: job.cmd_preview.clone(),
                wrapper_pid: job.wrapper_pid,
                child_pid: job.child_pid,
                elapsed_sec,
                queued_sec,
                cpu_pct: job.cpu_pct,
                ram_mb: job.ram_mb,
                io_read_mbps: job.io_read_mbps,
                io_write_mbps: job.io_write_mbps,
                process_count: job.process_count,
            });
        }
        jobs_out.sort_by(|a, b| {
            let oa = if a.state == "running" { 0 } else { 1 };
            let ob = if b.state == "running" { 0 } else { 1 };
            oa.cmp(&ob)
                .then(a.queue_pos.cmp(&b.queue_pos))
                .then(b.elapsed_sec.cmp(&a.elapsed_sec))
        });

        DaemonSnapshot {
            version: VERSION.to_string(),
            uptime_sec: self.started_at.elapsed().as_secs(),
            mode: self.config.mode,
            active_tier: self.active_tier,
            paused: self.is_paused(),
            tier_reason: self.tier_reason.clone(),
            active_limits: self.active_limits(),
            system: self.system_stats.clone(),
            active_sessions: self.active_session_count(),
            running_heavy: self.running_heavy_count(),
            running_daemons: self.running_daemon_count(),
            queued_jobs: self.queue_order.len(),
            total_jobs_completed: self.total_jobs_completed,
            total_jobs_queued: self.total_jobs_queued,
            total_ram_trims: self.total_ram_trims,
            jobs: jobs_out,
            processes: self.processes.clone(),
            recent_events: self.events.iter().rev().cloned().collect(),
        }
    }
}

fn short_session(s: &str) -> &str {
    if s.len() > 8 {
        &s[..8]
    } else if s.is_empty() {
        "default"
    } else {
        s
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let clean: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let mut out: String = clean.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

pub fn run_daemon(config_path: PathBuf) -> Result<(), String> {
    let config = Config::load_or_create(&config_path);
    let http_port = config.http_port;
    let ipc_port = config.ipc_port;
    let mutex_name = format!("Local\\AgyGuardDaemonMutex_v1_{}", http_port);
    let _singleton = SingleInstanceMutex::acquire(&mutex_name).map_err(|e| {
        if e == "already_running" {
            "agy-guard daemon đang chạy sẵn trên máy này.".to_string()
        } else {
            e
        }
    })?;

    let http_listener = TcpListener::bind(("127.0.0.1", http_port))
        .map_err(|e| format!("Không thể mở cổng HTTP 127.0.0.1:{}: {}", http_port, e))?;
    let ipc_listener = TcpListener::bind(("127.0.0.1", ipc_port))
        .map_err(|e| format!("Không thể mở cổng IPC 127.0.0.1:{}: {}", ipc_port, e))?;

    let state = Arc::new(Mutex::new(Coordinator::new(config, config_path)));

    // 1. Start OS Watchdog thread
    {
        let st = Arc::clone(&state);
        thread::spawn(move || watchdog_loop(st));
    }

    // 2. Start IPC Queue/Orchestrator thread
    {
        let st = Arc::clone(&state);
        thread::spawn(move || ipc_accept_loop(ipc_listener, st));
    }

    eprintln!(
        "[agy-guard] Dashboard: http://127.0.0.1:{} | IPC: 127.0.0.1:{}",
        http_port, ipc_port
    );

    // 3. Run HTTP Control & Dashboard server on main thread
    for stream in http_listener.incoming() {
        if let Ok(stream) = stream {
            let st = Arc::clone(&state);
            thread::spawn(move || handle_http_client(stream, st));
        }
    }
    Ok(())
}

fn watchdog_loop(state: Arc<Mutex<Coordinator>>) {
    // Shared Job Object for OS-level watchdog (NO KILL_ON_JOB_CLOSE so restarting daemon never kills MCPs!)
    let pool_job = JobObject::create(false).ok();
    let mut assigned_pool_pids: HashSet<u32> = HashSet::new();
    let mut governed_pids: HashSet<u32> = HashSet::new();
    let mut prev_sys_cpu: SystemCpuTimes = system_cpu_times();
    let mut prev_proc_samples: HashMap<u32, (ProcSample, Instant)> = HashMap::new();
    let mut last_trim_at: HashMap<u32, Instant> = HashMap::new();
    let mut last_applied_tier: Option<(TierLevel, bool, u64)> = None;
    let self_pid = std::process::id();

    loop {
        let poll_ms = {
            let g = state.lock().unwrap();
            g.config.poll_interval_ms
        };
        thread::sleep(Duration::from_millis(poll_ms));

        let now = Instant::now();
        let curr_sys_cpu = system_cpu_times();
        let sys_cpu_pct = cpu_pct_delta(prev_sys_cpu, curr_sys_cpu);
        prev_sys_cpu = curr_sys_cpu;
        let mem = system_memory();

        let entries = snapshot_processes();
        let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut entry_map: HashMap<u32, &win32::ProcEntry> = HashMap::new();
        for e in &entries {
            children_map.entry(e.parent_pid).or_default().push(e.pid);
            entry_map.insert(e.pid, e);
        }

        let (
            root_names,
            extra_names,
            protected_names,
            watchdog_enabled,
            wrapped_roots,
            logical_cpus,
        ) = {
            let g = state.lock().unwrap();
            (
                g.config
                    .govern_root_processes
                    .iter()
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<HashSet<_>>(),
                g.config
                    .govern_extra_processes
                    .iter()
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<HashSet<_>>(),
                g.config
                    .protected_processes
                    .iter()
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<HashSet<_>>(),
                g.config.watchdog_enabled,
                g.wrapped_root_pids(),
                g.logical_cpus,
            )
        };

        // Count Antigravity GUI processes
        let antigravity_procs = entries
            .iter()
            .filter(|e| e.name.eq_ignore_ascii_case("antigravity.exe"))
            .count();

        // Find all PIDs inside wrapped `agy-guard exec` subtrees
        let mut wrapped_tree: HashSet<u32> = HashSet::new();
        {
            let mut q: VecDeque<u32> = wrapped_roots.into_iter().collect();
            while let Some(pid) = q.pop_front() {
                if wrapped_tree.insert(pid) {
                    if let Some(kids) = children_map.get(&pid) {
                        for &k in kids {
                            q.push_back(k);
                        }
                    }
                }
            }
        }

        // BFS from root processes (e.g. language_server.exe) to discover all descendant worker processes
        let mut target_pids: Vec<u32> = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        let mut bfs: VecDeque<u32> = VecDeque::new();

        for e in &entries {
            let lname = e.name.to_ascii_lowercase();
            if root_names.contains(&lname) {
                if let Some(kids) = children_map.get(&e.pid) {
                    for &k in kids {
                        if seen.insert(k) {
                            bfs.push_back(k);
                        }
                    }
                }
            } else if extra_names.contains(&lname) && e.pid != self_pid {
                if seen.insert(e.pid) {
                    bfs.push_back(e.pid);
                }
            }
        }

        while let Some(pid) = bfs.pop_front() {
            if pid != self_pid {
                if let Some(ent) = entry_map.get(&pid) {
                    let lname = ent.name.to_ascii_lowercase();
                    if !protected_names.contains(&lname) {
                        target_pids.push(pid);
                    }
                }
            }
            if let Some(kids) = children_map.get(&pid) {
                for &k in kids {
                    if seen.insert(k) {
                        bfs.push_back(k);
                    }
                }
            }
        }

        // Prune dead PIDs from tracking maps
        let alive_set: HashSet<u32> = entries.iter().map(|e| e.pid).collect();
        assigned_pool_pids.retain(|p| alive_set.contains(p));
        governed_pids.retain(|p| alive_set.contains(p));
        prev_proc_samples.retain(|p, _| alive_set.contains(p));
        last_trim_at.retain(|p, _| alive_set.contains(p));

        // Sample metrics for each governed process
        let mut views: Vec<GovernedProcessView> = Vec::with_capacity(target_pids.len());
        let mut total_worker_ram_mb = 0.0f64;
        let mut total_worker_cpu = 0.0f64;
        let mut total_worker_read_mbps = 0.0f64;
        let mut total_worker_write_mbps = 0.0f64;
        let mut unwrapped_pool_ram_mb = 0.0f64;
        let mut busy_unwrapped_workers = 0usize;

        for &pid in &target_pids {
            let Some(ent) = entry_map.get(&pid) else {
                continue;
            };
            let Some(sample) = sample_process(pid) else {
                continue;
            };
            let (cpu_pct, read_kbps, write_kbps) = if let Some((prev, prev_t)) =
                prev_proc_samples.get(&pid)
            {
                let dt_sec = now.saturating_duration_since(*prev_t).as_secs_f64().max(0.05);
                let d_cpu_sec = sample.cpu_100ns.saturating_sub(prev.cpu_100ns) as f64 / 10_000_000.0;
                let pct = ((d_cpu_sec / (dt_sec * logical_cpus as f64)) * 100.0).clamp(0.0, 100.0);
                let r_kbps =
                    sample.io_read_bytes.saturating_sub(prev.io_read_bytes) as f64 / 1024.0 / dt_sec;
                let w_kbps = sample
                    .io_write_bytes
                    .saturating_sub(prev.io_write_bytes) as f64
                    / 1024.0
                    / dt_sec;
                (pct, r_kbps, w_kbps)
            } else {
                (0.0, 0.0, 0.0)
            };
            prev_proc_samples.insert(pid, (sample, now));

            let ram_mb = sample.working_set_bytes as f64 / (1024.0 * 1024.0);
            let wrapped = wrapped_tree.contains(&pid);
            total_worker_ram_mb += ram_mb;
            total_worker_cpu += cpu_pct;
            total_worker_read_mbps += read_kbps / 1024.0;
            total_worker_write_mbps += write_kbps / 1024.0;
            if !wrapped {
                unwrapped_pool_ram_mb += ram_mb;
                if cpu_pct >= 12.0 || write_kbps >= 16384.0 {
                    busy_unwrapped_workers += 1;
                }
            }

            views.push(GovernedProcessView {
                pid,
                parent_pid: ent.parent_pid,
                name: ent.name.clone(),
                ram_mb: (ram_mb * 10.0).round() / 10.0,
                cpu_pct: (cpu_pct * 10.0).round() / 10.0,
                io_read_kbps: read_kbps.round(),
                io_write_kbps: write_kbps.round(),
                priority: priority_class_label(sample.priority_class).to_string(),
                in_pool_job: assigned_pool_pids.contains(&pid),
                wrapped_by_exec: wrapped,
            });
        }

        views.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    b.ram_mb
                        .partial_cmp(&a.ram_mb)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });

        // Update state metrics & recompute adaptive tier
        let (active_tier, paused, limits, cfg_rev, ram_trim_thresh, ram_trim_min_mb) = {
            let mut g = state.lock().unwrap();
            g.system_stats = SystemStats {
                cpu_pct: (sys_cpu_pct * 10.0).round() / 10.0,
                logical_cpus,
                ram_used_gb: (mem.used_gb * 100.0).round() / 100.0,
                ram_total_gb: (mem.total_gb * 100.0).round() / 100.0,
                ram_pct: (mem.pct * 10.0).round() / 10.0,
                worker_ram_mb: (total_worker_ram_mb * 10.0).round() / 10.0,
                worker_cpu_pct: (total_worker_cpu.min(100.0) * 10.0).round() / 10.0,
                worker_io_read_mbps: (total_worker_read_mbps * 100.0).round() / 100.0,
                worker_io_write_mbps: (total_worker_write_mbps * 100.0).round() / 100.0,
                antigravity_procs,
                governed_procs: views.len(),
            };
            g.processes = views;
            g.recompute_tier_and_broadcast(busy_unwrapped_workers);
            (
                g.active_tier,
                g.is_paused(),
                g.active_limits(),
                g.config_revision,
                g.config.pressure.ram_trim_threshold_pct,
                g.config.pressure.ram_trim_min_process_mb,
            )
        };

        // Enforce OS-level limits on uncovered Antigravity descendants
        if watchdog_enabled {
            let tier_key = (active_tier, paused, cfg_rev);
            let policy_changed = last_applied_tier != Some(tier_key);

            if let Some(ref job) = pool_job {
                if policy_changed {
                    // Never drop shared pool hard RAM limit below current usage + 2GB to avoid crashing live MCP servers
                    let safe_pool_cap = limits
                        .pool_ram_cap_mb
                        .max(unwrapped_pool_ram_mb as u64 + 2048);
                    job.apply_tier(&limits, logical_cpus, paused, Some(safe_pool_cap));
                    last_applied_tier = Some(tier_key);
                }
            }

            let high_ram_pressure = !paused && mem.pct >= ram_trim_thresh;
            let mut trims_this_tick = 0u64;

            for v in {
                let g = state.lock().unwrap();
                g.processes.clone()
            } {
                if v.wrapped_by_exec {
                    continue;
                }
                if !paused && !assigned_pool_pids.contains(&v.pid) {
                    if let Some(ref job) = pool_job {
                        if job.assign_pid(v.pid).is_ok() {
                            assigned_pool_pids.insert(v.pid);
                        }
                    }
                }
                let is_new = !governed_pids.contains(&v.pid);
                let should_trim = high_ram_pressure
                    && v.ram_mb >= ram_trim_min_mb as f64
                    && v.cpu_pct < 6.0
                    && last_trim_at
                        .get(&v.pid)
                        .map(|t| t.elapsed() >= Duration::from_secs(15))
                        .unwrap_or(true);

                if is_new || policy_changed || should_trim {
                    if govern_pid_soft(v.pid, &limits, logical_cpus, paused, should_trim) {
                        governed_pids.insert(v.pid);
                        if should_trim {
                            last_trim_at.insert(v.pid, now);
                            trims_this_tick += 1;
                        }
                    }
                }
            }

            if trims_this_tick > 0 {
                let mut g = state.lock().unwrap();
                g.total_ram_trims += trims_this_tick;
                g.push_event(
                    "info",
                    format!(
                        "Tự động giải phóng Working Set RAM cho {} tiến trình nền (RAM máy {:.0}%)",
                        trims_this_tick, mem.pct
                    ),
                );
            }
        }
    }
}

fn ipc_accept_loop(listener: TcpListener, state: Arc<Mutex<Coordinator>>) {
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            let st = Arc::clone(&state);
            thread::spawn(move || handle_ipc_client(stream, st));
        }
    }
}

fn handle_ipc_client(stream: TcpStream, state: Arc<Mutex<Coordinator>>) {
    let _ = stream.set_nodelay(true);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(stream);
    let (tx, rx) = mpsc::channel::<ServerMsg>();

    // Writer thread: pushes server messages immediately (Queued, Grant, UpdateLimits, Kill)
    let writer_handle = thread::spawn(move || {
        while let Ok(msg) = rx.recv() {
            if let Ok(line) = serde_json::to_string(&msg) {
                if writer.write_all(line.as_bytes()).is_err()
                    || writer.write_all(b"\n").is_err()
                    || writer.flush().is_err()
                {
                    break;
                }
            }
        }
    });

    let mut registered_job_id: Option<String> = None;
    let mut exit_code_seen: Option<i32> = None;

    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<ClientMsg>(&line) else {
            continue;
        };
        match msg {
            ClientMsg::Acquire {
                job_id,
                session_id,
                drive,
                mode,
                cmd_preview,
                wrapper_pid,
            } => {
                registered_job_id = Some(job_id.clone());
                let mut g = state.lock().unwrap();
                g.register_job(
                    job_id,
                    session_id,
                    drive,
                    mode,
                    cmd_preview,
                    wrapper_pid,
                    tx.clone(),
                );
            }
            ClientMsg::Started { job_id, child_pid } => {
                let mut g = state.lock().unwrap();
                if let Some(job) = g.jobs.get_mut(&job_id) {
                    job.child_pid = child_pid;
                }
            }
            ClientMsg::Metrics {
                job_id,
                cpu_pct,
                ram_mb,
                io_read_mbps,
                io_write_mbps,
                process_count,
            } => {
                let mut g = state.lock().unwrap();
                if let Some(job) = g.jobs.get_mut(&job_id) {
                    job.cpu_pct = cpu_pct;
                    job.ram_mb = ram_mb;
                    job.io_read_mbps = io_read_mbps;
                    job.io_write_mbps = io_write_mbps;
                    job.process_count = process_count;
                }
            }
            ClientMsg::Done { job_id, exit_code } => {
                exit_code_seen = Some(exit_code);
                if registered_job_id.is_none() {
                    registered_job_id = Some(job_id);
                }
                break;
            }
        }
    }

    if let Some(jid) = registered_job_id {
        let mut g = state.lock().unwrap();
        g.remove_job(&jid, exit_code_seen);
    }
    drop(tx);
    let _ = writer_handle.join();
}

fn handle_http_client(mut stream: TcpStream, state: Arc<Mutex<Coordinator>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut req_buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                req_buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&req_buf) {
                    header_end = pos;
                    break;
                }
                if req_buf.len() > 256 * 1024 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let header_str = String::from_utf8_lossy(&req_buf[..header_end]).to_string();
    let mut lines = header_str.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or("/");

    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let body_start = header_end + 4;
    let mut body = if req_buf.len() > body_start {
        req_buf[body_start..].to_vec()
    } else {
        Vec::new()
    };
    while body.len() < content_len && body.len() < 512 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    if body.len() > content_len {
        body.truncate(content_len);
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            write_http(&mut stream, 200, "text/html; charset=utf-8", DASHBOARD_HTML.as_bytes());
        }
        ("GET", "/api/ping") => {
            let g = state.lock().unwrap();
            let resp = serde_json::json!({
                "ok": true,
                "version": VERSION,
                "mode": g.config.mode,
                "active_tier": g.active_tier,
                "paused": g.is_paused(),
                "hook_enabled": g.config.hook_enabled,
                "ipc_port": g.config.ipc_port,
                "classifier": g.config.classifier,
            });
            write_json(&mut stream, 200, &resp);
        }
        ("GET", "/api/status") => {
            let snap = {
                let g = state.lock().unwrap();
                g.snapshot()
            };
            write_json(&mut stream, 200, &snap);
        }
        ("GET", "/api/config") => {
            let cfg = {
                let g = state.lock().unwrap();
                g.config.clone()
            };
            write_json(&mut stream, 200, &cfg);
        }
        ("POST", "/api/config") => {
            match serde_json::from_slice::<Config>(&body) {
                Ok(mut new_cfg) => {
                    new_cfg.sanitize();
                    let mut g = state.lock().unwrap();
                    // Preserve bound ports while running
                    new_cfg.http_port = g.config.http_port;
                    new_cfg.ipc_port = g.config.ipc_port;
                    if let Err(e) = new_cfg.save(&g.config_path) {
                        write_json(&mut stream, 500, &serde_json::json!({"ok": false, "error": e.to_string()}));
                        return;
                    }
                    g.config = new_cfg.clone();
                    g.config_revision += 1;
                    g.push_event("info", "Đã cập nhật cấu hình trực tiếp (live apply)".to_string());
                    g.try_dispatch_queue();
                    g.recompute_tier_and_broadcast(0);
                    g.broadcast_limits();
                    write_json(&mut stream, 200, &serde_json::json!({"ok": true, "config": new_cfg}));
                }
                Err(e) => {
                    write_json(&mut stream, 400, &serde_json::json!({"ok": false, "error": e.to_string()}));
                }
            }
        }
        ("POST", "/api/mode") => {
            let val: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let mode_str = val.get("mode").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(m) = GuardMode::from_str(mode_str) {
                let mut g = state.lock().unwrap();
                g.config.mode = m;
                g.config_revision += 1;
                let _ = g.config.save(&g.config_path);
                g.push_event("info", format!("Đổi chế độ → {}", m.as_str().to_uppercase()));
                g.try_dispatch_queue();
                g.recompute_tier_and_broadcast(0);
                g.broadcast_limits();
                write_json(&mut stream, 200, &serde_json::json!({"ok": true, "mode": m}));
            } else {
                write_json(&mut stream, 400, &serde_json::json!({"ok": false, "error": "invalid mode"}));
            }
        }
        ("POST", "/api/jobs/kill") => {
            let val: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let jid = val.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
            let ok = {
                let mut g = state.lock().unwrap();
                g.kill_job(jid, "Dừng từ Dashboard")
            };
            write_json(&mut stream, 200, &serde_json::json!({"ok": ok}));
        }
        ("POST", "/api/jobs/boost") => {
            let val: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let jid = val.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
            let ok = {
                let mut g = state.lock().unwrap();
                g.boost_job(jid)
            };
            write_json(&mut stream, 200, &serde_json::json!({"ok": ok}));
        }
        ("POST", "/api/procs/kill") => {
            let val: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let pid = val.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let ok = if pid > 0 { kill_pid(pid) } else { false };
            if ok {
                let mut g = state.lock().unwrap();
                g.push_event("warn", format!("Đã kết thúc tiến trình PID {}", pid));
            }
            write_json(&mut stream, 200, &serde_json::json!({"ok": ok}));
        }
        ("POST", "/api/procs/trim") => {
            let pids: Vec<u32> = {
                let g = state.lock().unwrap();
                g.processes.iter().map(|p| p.pid).collect()
            };
            let mut trimmed = 0u64;
            for pid in pids {
                if trim_pid_ram(pid) {
                    trimmed += 1;
                }
            }
            {
                let mut g = state.lock().unwrap();
                g.total_ram_trims += trimmed;
                g.push_event(
                    "info",
                    format!("Đã giải phóng Working Set RAM thủ công cho {} tiến trình", trimmed),
                );
            }
            write_json(&mut stream, 200, &serde_json::json!({"ok": true, "trimmed": trimmed}));
        }
        _ => {
            write_json(&mut stream, 404, &serde_json::json!({"ok": false, "error": "not found"}));
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn write_json<T: serde::Serialize>(stream: &mut TcpStream, status: u16, data: &T) {
    let body = serde_json::to_vec(data).unwrap_or_else(|_| b"{}".to_vec());
    write_http(stream, status, "application/json; charset=utf-8", &body);
}

fn write_http(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        reason,
        content_type,
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_runs_all_jobs_concurrently_and_shares_speed_budget() {
        let cfg = Config::default();
        assert!(!cfg.queue_enabled, "Queue should be disabled by default so all tasks run immediately");
        assert!(cfg.share_speed_budget, "Speed budget sharing should be enabled by default");

        let mut coord = Coordinator::new(cfg, PathBuf::from("test-config.json"));
        let (tx1, _rx1) = mpsc::channel();
        let (tx2, _rx2) = mpsc::channel();
        let (tx3, _rx3) = mpsc::channel();

        coord.register_job("j1".into(), "s1".into(), "D".into(), ExecMode::Heavy, "cmd1".into(), 1, tx1);
        coord.register_job("j2".into(), "s2".into(), "D".into(), ExecMode::Heavy, "cmd2".into(), 2, tx2);
        coord.register_job("j3".into(), "s3".into(), "D".into(), ExecMode::Heavy, "cmd3".into(), 3, tx3);

        // All 3 jobs on D: run immediately with zero queued and stay in Solo!
        assert_eq!(coord.running_heavy_count(), 3);
        assert_eq!(coord.queue_order.len(), 0);
        assert_eq!(coord.active_tier, TierLevel::Solo);

        // Work-conserving check: when sibling jobs are light (j2=6%, j3=8%), j1 borrows
        // their unused CPU budget (98 - 14 = 84 -> 85%) instead of being choked to 98/3=33%!
        coord.jobs.get_mut("j1").unwrap().cpu_pct = 20.0;
        coord.jobs.get_mut("j2").unwrap().cpu_pct = 6.0;
        coord.jobs.get_mut("j3").unwrap().cpu_pct = 8.0;
        let lim_wc = coord.effective_limits_for_job("j1");
        assert_eq!(lim_wc.cpu_cap_pct, 85);
        assert_eq!(lim_wc.drive_io_limits.get("D").unwrap().max_mbps, 120);

        // Adding 3 more busy jobs (6 total) escalates smoothly to Balanced (90% CPU, 75 MB/s D:)
        for (id, s, pid) in [("j4", "s4", 4), ("j5", "s5", 5), ("j6", "s6", 6)] {
            let (tx, _rx) = mpsc::channel();
            coord.register_job(id.into(), s.into(), "D".into(), ExecMode::Heavy, id.into(), pid, tx);
        }
        assert_eq!(coord.running_heavy_count(), 6);
        assert_eq!(coord.queue_order.len(), 0);
        assert_eq!(coord.active_tier, TierLevel::Balanced);

        // Under genuine heavy contention (all 6 jobs burning 25% CPU and 20 MB/s write on D:),
        // work-conserving cap smoothly converges to guaranteed fair floor (25% CPU, 15 MB/s D:)
        for id in ["j1", "j2", "j3", "j4", "j5", "j6"] {
            if let Some(j) = coord.jobs.get_mut(id) {
                j.cpu_pct = 25.0;
                j.io_write_mbps = 20.0;
            }
        }
        let lim_busy = coord.effective_limits_for_job("j1");
        assert_eq!(lim_busy.cpu_cap_pct, 25);
        assert_eq!(lim_busy.drive_io_limits.get("D").unwrap().max_mbps, 15);

        // If 5 jobs are idle sleepers (>3s old, 0% CPU, 0 write IO), the 1 busy job gets full speed!
        let old = Instant::now() - Duration::from_secs(10);
        for id in ["j2", "j3", "j4", "j5", "j6"] {
            if let Some(j) = coord.jobs.get_mut(id) {
                j.started_at = Some(old);
                j.cpu_pct = 0.0;
                j.io_read_mbps = 350.0; // RAM page-cache read MUST NOT count as disk contention!
                j.io_write_mbps = 0.0;
            }
        }
        assert_eq!(coord.busy_running_jobs_count(), 1);
        let lim_solo_busy = coord.effective_limits_for_job("j1");
        assert_eq!(lim_solo_busy.cpu_cap_pct, coord.active_limits().cpu_cap_pct);
        assert_eq!(
            lim_solo_busy.drive_io_limits.get("D").unwrap().max_mbps,
            coord.active_limits().drive_io_limits.get("D").unwrap().max_mbps
        );
    }
}
