#![allow(non_camel_case_types, non_snake_case, dead_code)]

use crate::config::{CpuPriority, DriveIoLimit, IoPriority, MemoryPriority, TierConfig};
use std::collections::{BTreeMap, HashMap};
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

pub type HANDLE = *mut c_void;
pub type BOOL = i32;
pub type DWORD = u32;
pub type ULONG = u32;
pub type LONG = i32;
pub type WORD = u16;
pub type LPCWSTR = *const u16;
pub type LPWSTR = *mut u16;
pub type LPCSTR = *const u8;

pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
pub const INFINITE: DWORD = 0xFFFF_FFFF;
pub const WAIT_OBJECT_0: DWORD = 0x0000_0000;
pub const WAIT_TIMEOUT: DWORD = 0x0000_0102;
pub const ERROR_ALREADY_EXISTS: DWORD = 183;

// Process access rights
pub const PROCESS_TERMINATE: DWORD = 0x0001;
pub const PROCESS_SET_QUOTA: DWORD = 0x0100;
pub const PROCESS_SET_INFORMATION: DWORD = 0x0200;
pub const PROCESS_QUERY_INFORMATION: DWORD = 0x0400;
pub const PROCESS_QUERY_LIMITED_INFORMATION: DWORD = 0x1000;
pub const PROCESS_VM_READ: DWORD = 0x0010;
pub const PROCESS_GOVERN_ACCESS: DWORD =
    PROCESS_SET_QUOTA | PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION | PROCESS_TERMINATE;

// Process creation flags
pub const CREATE_SUSPENDED: DWORD = 0x0000_0004;
pub const CREATE_UNICODE_ENVIRONMENT: DWORD = 0x0000_0400;
pub const CREATE_NO_WINDOW: DWORD = 0x0800_0000;

// Priority classes
pub const IDLE_PRIORITY_CLASS: DWORD = 0x0000_0040;
pub const BELOW_NORMAL_PRIORITY_CLASS: DWORD = 0x0000_4000;
pub const NORMAL_PRIORITY_CLASS: DWORD = 0x0000_0020;
pub const ABOVE_NORMAL_PRIORITY_CLASS: DWORD = 0x0000_8000;
pub const HIGH_PRIORITY_CLASS: DWORD = 0x0000_0080;

// Job Object info classes
const JOB_OBJECT_BASIC_PROCESS_ID_LIST: i32 = 3;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const JOB_OBJECT_CPU_RATE_CONTROL_INFORMATION: i32 = 15;

// Job Object limit flags
const JOB_OBJECT_LIMIT_AFFINITY: DWORD = 0x0000_0010;
const JOB_OBJECT_LIMIT_PRIORITY_CLASS: DWORD = 0x0000_0020;
const JOB_OBJECT_LIMIT_JOB_MEMORY: DWORD = 0x0000_0200;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: DWORD = 0x0000_2000;

// Job Object CPU rate control flags
const JOB_OBJECT_CPU_RATE_CONTROL_ENABLE: DWORD = 0x0000_0001;
const JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP: DWORD = 0x0000_0004;

// Job Object IO rate control flags
const JOB_OBJECT_IO_RATE_CONTROL_ENABLE: ULONG = 0x0000_0001;

// Toolhelp flags
const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;

// NtSetInformationProcess / SetProcessInformation classes
const PROCESS_IO_PRIORITY_CLASS: ULONG = 33;
const PROCESS_MEMORY_PRIORITY_CLASS: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FILETIME {
    pub dwLowDateTime: DWORD,
    pub dwHighDateTime: DWORD,
}

impl FILETIME {
    pub fn to_u64(self) -> u64 {
        ((self.dwHighDateTime as u64) << 32) | (self.dwLowDateTime as u64)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct IO_COUNTERS {
    pub ReadOperationCount: u64,
    pub WriteOperationCount: u64,
    pub OtherOperationCount: u64,
    pub ReadTransferCount: u64,
    pub WriteTransferCount: u64,
    pub OtherTransferCount: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct JOBOBJECT_BASIC_LIMIT_INFORMATION {
    pub PerProcessUserTimeLimit: i64,
    pub PerJobUserTimeLimit: i64,
    pub LimitFlags: DWORD,
    pub MinimumWorkingSetSize: usize,
    pub MaximumWorkingSetSize: usize,
    pub ActiveProcessLimit: DWORD,
    pub Affinity: usize,
    pub PriorityClass: DWORD,
    pub SchedulingClass: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
    pub BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION,
    pub IoInfo: IO_COUNTERS,
    pub ProcessMemoryLimit: usize,
    pub JobMemoryLimit: usize,
    pub PeakProcessMemoryUsed: usize,
    pub PeakJobMemoryUsed: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
    pub ControlFlags: DWORD,
    pub CpuRate: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct JOBOBJECT_IO_RATE_CONTROL_INFORMATION {
    pub MaxIops: i64,
    pub MaxBandwidth: i64,
    pub ReservationIops: i64,
    pub VolumeName: LPCWSTR,
    pub BaseIoSize: ULONG,
    pub ControlFlags: ULONG,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROCESSENTRY32W {
    pub dwSize: DWORD,
    pub cntUsage: DWORD,
    pub th32ProcessID: DWORD,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: DWORD,
    pub cntThreads: DWORD,
    pub th32ParentProcessID: DWORD,
    pub pcPriClassBase: LONG,
    pub dwFlags: DWORD,
    pub szExeFile: [u16; 260],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MEMORYSTATUSEX {
    pub dwLength: DWORD,
    pub dwMemoryLoad: DWORD,
    pub ullTotalPhys: u64,
    pub ullAvailPhys: u64,
    pub ullTotalPageFile: u64,
    pub ullAvailPageFile: u64,
    pub ullTotalVirtual: u64,
    pub ullAvailVirtual: u64,
    pub ullAvailExtendedVirtual: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PROCESS_MEMORY_COUNTERS {
    pub cb: DWORD,
    pub PageFaultCount: DWORD,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SYSTEM_INFO {
    pub wProcessorArchitecture: WORD,
    pub wReserved: WORD,
    pub dwPageSize: DWORD,
    pub lpMinimumApplicationAddress: *mut c_void,
    pub lpMaximumApplicationAddress: *mut c_void,
    pub dwActiveProcessorMask: usize,
    pub dwNumberOfProcessors: DWORD,
    pub dwProcessorType: DWORD,
    pub dwAllocationGranularity: DWORD,
    pub wProcessorLevel: WORD,
    pub wProcessorRevision: WORD,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct STARTUPINFOW {
    pub cb: DWORD,
    pub lpReserved: LPWSTR,
    pub lpDesktop: LPWSTR,
    pub lpTitle: LPWSTR,
    pub dwX: DWORD,
    pub dwY: DWORD,
    pub dwXSize: DWORD,
    pub dwYSize: DWORD,
    pub dwXCountChars: DWORD,
    pub dwYCountChars: DWORD,
    pub dwFillAttribute: DWORD,
    pub dwFlags: DWORD,
    pub wShowWindow: WORD,
    pub cbReserved2: WORD,
    pub lpReserved2: *mut u8,
    pub hStdInput: HANDLE,
    pub hStdOutput: HANDLE,
    pub hStdError: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROCESS_INFORMATION {
    pub hProcess: HANDLE,
    pub hThread: HANDLE,
    pub dwProcessId: DWORD,
    pub dwThreadId: DWORD,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> DWORD;
    fn CloseHandle(hObject: HANDLE) -> BOOL;
    fn GetModuleHandleW(lpModuleName: LPCWSTR) -> HANDLE;
    fn GetProcAddress(hModule: HANDLE, lpProcName: LPCSTR) -> *const c_void;
    fn CreateMutexW(lpMutexAttributes: *mut c_void, bInitialOwner: BOOL, lpName: LPCWSTR) -> HANDLE;
    fn CreateJobObjectW(lpJobAttributes: *mut c_void, lpName: LPCWSTR) -> HANDLE;
    fn AssignProcessToJobObject(hJob: HANDLE, hProcess: HANDLE) -> BOOL;
    fn SetInformationJobObject(
        hJob: HANDLE,
        JobObjectInformationClass: i32,
        lpJobObjectInformation: *const c_void,
        cbJobObjectInformationLength: DWORD,
    ) -> BOOL;
    fn QueryInformationJobObject(
        hJob: HANDLE,
        JobObjectInformationClass: i32,
        lpJobObjectInformation: *mut c_void,
        cbJobObjectInformationLength: DWORD,
        lpReturnLength: *mut DWORD,
    ) -> BOOL;
    fn TerminateJobObject(hJob: HANDLE, uExitCode: u32) -> BOOL;
    fn OpenProcess(dwDesiredAccess: DWORD, bInheritHandle: BOOL, dwProcessId: DWORD) -> HANDLE;
    fn TerminateProcess(hProcess: HANDLE, uExitCode: u32) -> BOOL;
    fn SetPriorityClass(hProcess: HANDLE, dwPriorityClass: DWORD) -> BOOL;
    fn GetPriorityClass(hProcess: HANDLE) -> DWORD;
    fn SetProcessAffinityMask(hProcess: HANDLE, dwProcessAffinityMask: usize) -> BOOL;
    fn CreateToolhelp32Snapshot(dwFlags: DWORD, th32ProcessID: DWORD) -> HANDLE;
    fn Process32FirstW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn Process32NextW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn GlobalMemoryStatusEx(lpBuffer: *mut MEMORYSTATUSEX) -> BOOL;
    fn GetSystemTimes(
        lpIdleTime: *mut FILETIME,
        lpKernelTime: *mut FILETIME,
        lpUserTime: *mut FILETIME,
    ) -> BOOL;
    fn GetSystemInfo(lpSystemInfo: *mut SYSTEM_INFO);
    fn GetProcessTimes(
        hProcess: HANDLE,
        lpCreationTime: *mut FILETIME,
        lpExitTime: *mut FILETIME,
        lpKernelTime: *mut FILETIME,
        lpUserTime: *mut FILETIME,
    ) -> BOOL;
    fn GetProcessIoCounters(hProcess: HANDLE, lpIoCounters: *mut IO_COUNTERS) -> BOOL;
    fn CreateProcessW(
        lpApplicationName: LPCWSTR,
        lpCommandLine: LPWSTR,
        lpProcessAttributes: *mut c_void,
        lpThreadAttributes: *mut c_void,
        bInheritHandles: BOOL,
        dwCreationFlags: DWORD,
        lpEnvironment: *mut c_void,
        lpCurrentDirectory: LPCWSTR,
        lpStartupInfo: *const STARTUPINFOW,
        lpProcessInformation: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    fn ResumeThread(hThread: HANDLE) -> DWORD;
    fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: DWORD) -> DWORD;
    fn GetExitCodeProcess(hProcess: HANDLE, lpExitCode: *mut DWORD) -> BOOL;
    fn K32GetProcessMemoryInfo(
        hProcess: HANDLE,
        ppsmemCounters: *mut PROCESS_MEMORY_COUNTERS,
        cb: DWORD,
    ) -> BOOL;
    fn K32EmptyWorkingSet(hProcess: HANDLE) -> BOOL;
    fn QueryDosDeviceW(
        lpDeviceName: LPCWSTR,
        lpTargetPath: LPWSTR,
        ucchMax: DWORD,
    ) -> DWORD;
}

pub fn drive_to_nt_device(drive_letter: char) -> Option<String> {
    let dev = format!("{}:", drive_letter.to_ascii_uppercase());
    let w_dev = to_wide(&dev);
    let mut buf = [0u16; 260];
    unsafe {
        let n = QueryDosDeviceW(w_dev.as_ptr(), buf.as_mut_ptr(), buf.len() as DWORD);
        if n == 0 {
            return None;
        }
        let s = from_wide_buf(&buf);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

type FnSetIoRateControl =
    unsafe extern "system" fn(HANDLE, *const JOBOBJECT_IO_RATE_CONTROL_INFORMATION) -> DWORD;
type FnSetProcessInformation =
    unsafe extern "system" fn(HANDLE, i32, *const c_void, DWORD) -> BOOL;
type FnNtSetInformationProcess =
    unsafe extern "system" fn(HANDLE, ULONG, *const c_void, ULONG) -> LONG;

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide_buf(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn get_proc_addr(module: &str, proc_name: &[u8]) -> Option<*const c_void> {
    unsafe {
        let m = GetModuleHandleW(to_wide(module).as_ptr());
        if m.is_null() {
            return None;
        }
        let p = GetProcAddress(m, proc_name.as_ptr());
        if p.is_null() {
            None
        } else {
            Some(p)
        }
    }
}

pub fn logical_cpu_count() -> u32 {
    unsafe {
        let mut info: SYSTEM_INFO = zeroed();
        GetSystemInfo(&mut info);
        info.dwNumberOfProcessors.max(1)
    }
}

pub fn worker_affinity_mask(logical_cpus: u32, reserve_threads: u32) -> usize {
    let n = logical_cpus.clamp(1, 64);
    let r = reserve_threads.min(n.saturating_sub(1));
    let mut mask: usize = 0;
    for i in r..n {
        mask |= 1usize << i;
    }
    if mask == 0 {
        1
    } else {
        mask
    }
}

pub fn full_affinity_mask(logical_cpus: u32) -> usize {
    let n = logical_cpus.clamp(1, 64);
    if n == 64 {
        usize::MAX
    } else {
        (1usize << n) - 1
    }
}

pub fn priority_class_dword(p: CpuPriority) -> DWORD {
    match p {
        CpuPriority::Normal => NORMAL_PRIORITY_CLASS,
        CpuPriority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        CpuPriority::Idle => IDLE_PRIORITY_CLASS,
    }
}

pub fn priority_class_label(dw: DWORD) -> &'static str {
    match dw {
        IDLE_PRIORITY_CLASS => "Idle",
        BELOW_NORMAL_PRIORITY_CLASS => "BelowNormal",
        NORMAL_PRIORITY_CLASS => "Normal",
        ABOVE_NORMAL_PRIORITY_CLASS => "AboveNormal",
        HIGH_PRIORITY_CLASS => "High",
        _ => "Other",
    }
}

pub struct SingleInstanceMutex {
    handle: HANDLE,
}

unsafe impl Send for SingleInstanceMutex {}
unsafe impl Sync for SingleInstanceMutex {}

impl SingleInstanceMutex {
    pub fn acquire(name: &str) -> Result<Self, String> {
        unsafe {
            let w = to_wide(name);
            let h = CreateMutexW(null_mut(), 1, w.as_ptr());
            if h.is_null() {
                return Err(format!("CreateMutexW failed: err={}", GetLastError()));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return Err("already_running".to_string());
            }
            Ok(Self { handle: h })
        }
    }
}

impl Drop for SingleInstanceMutex {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

pub struct JobObject {
    handle: HANDLE,
    kill_on_close: bool,
}

unsafe impl Send for JobObject {}
unsafe impl Sync for JobObject {}

impl JobObject {
    pub fn create(kill_on_close: bool) -> Result<Self, String> {
        unsafe {
            let h = CreateJobObjectW(null_mut(), null());
            if h.is_null() {
                return Err(format!("CreateJobObjectW failed: err={}", GetLastError()));
            }
            let job = Self {
                handle: h,
                kill_on_close,
            };
            if kill_on_close {
                let mut ext: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                ext.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job.handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                    &ext as *const _ as *const c_void,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as DWORD,
                );
            }
            Ok(job)
        }
    }

    pub fn assign_handle(&self, process_handle: HANDLE) -> Result<(), DWORD> {
        unsafe {
            if AssignProcessToJobObject(self.handle, process_handle) != 0 {
                Ok(())
            } else {
                Err(GetLastError())
            }
        }
    }

    pub fn assign_pid(&self, pid: u32) -> Result<(), DWORD> {
        unsafe {
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                return Err(GetLastError());
            }
            let res = self.assign_handle(h);
            CloseHandle(h);
            res
        }
    }

    pub fn apply_tier(
        &self,
        tier: &TierConfig,
        logical_cpus: u32,
        paused: bool,
        ram_cap_mb: Option<u64>,
    ) {
        unsafe {
            // 1. Extended limits: Affinity + Priority + optional Job Memory cap + optional Kill on close
            let mut ext: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            let mut flags: DWORD = if self.kill_on_close {
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            } else {
                0
            };

            if paused {
                flags |= JOB_OBJECT_LIMIT_AFFINITY | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                ext.BasicLimitInformation.Affinity = full_affinity_mask(logical_cpus);
                ext.BasicLimitInformation.PriorityClass = NORMAL_PRIORITY_CLASS;
            } else {
                flags |= JOB_OBJECT_LIMIT_AFFINITY | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                ext.BasicLimitInformation.Affinity =
                    worker_affinity_mask(logical_cpus, tier.reserve_threads);
                ext.BasicLimitInformation.PriorityClass = priority_class_dword(tier.cpu_priority);
                if let Some(mb) = ram_cap_mb {
                    if mb >= 512 {
                        flags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                        ext.JobMemoryLimit = (mb as usize).saturating_mul(1024 * 1024);
                    }
                }
            }
            ext.BasicLimitInformation.LimitFlags = flags;
            let _ = SetInformationJobObject(
                self.handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &ext as *const _ as *const c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as DWORD,
            );

            // 2. CPU Hard Rate Cap
            let cpu_info = if paused || tier.cpu_cap_pct >= 100 {
                JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                    ControlFlags: 0,
                    CpuRate: 0,
                }
            } else {
                JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                    ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE
                        | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                    CpuRate: (tier.cpu_cap_pct.clamp(10, 100)) * 100,
                }
            };
            let _ = SetInformationJobObject(
                self.handle,
                JOB_OBJECT_CPU_RATE_CONTROL_INFORMATION,
                &cpu_info as *const _ as *const c_void,
                size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as DWORD,
            );

            // 3. Kernel Disk I/O Rate Control per volume (C:\, D:\, E:\, ...)
            self.apply_io_limits(&tier.drive_io_limits, paused);
        }
    }

    pub fn apply_io_limits(&self, drive_limits: &BTreeMap<String, DriveIoLimit>, paused: bool) -> usize {
        let Some(raw_fn) = get_proc_addr("kernel32.dll", b"SetIoRateControlInformationJobObject\0")
        else {
            return 0;
        };
        let set_io_rate: FnSetIoRateControl = unsafe { std::mem::transmute(raw_fn) };
        let mut applied = 0usize;

        for (drive, lim) in drive_limits {
            let letter = drive.trim().chars().next().unwrap_or('C').to_ascii_uppercase();
            let Some(nt_dev) = drive_to_nt_device(letter) else {
                continue;
            };
            let w_vol = to_wide(&nt_dev);

            let info = if paused || !lim.enabled || (lim.max_mbps == 0 && lim.max_iops == 0) {
                JOBOBJECT_IO_RATE_CONTROL_INFORMATION {
                    MaxIops: 0,
                    MaxBandwidth: 0,
                    ReservationIops: 0,
                    VolumeName: w_vol.as_ptr(),
                    BaseIoSize: 0,
                    ControlFlags: 0,
                }
            } else {
                JOBOBJECT_IO_RATE_CONTROL_INFORMATION {
                    MaxIops: lim.max_iops as i64,
                    MaxBandwidth: (lim.max_mbps.saturating_mul(1024 * 1024)) as i64,
                    ReservationIops: 0,
                    VolumeName: w_vol.as_ptr(),
                    BaseIoSize: if lim.max_iops > 0 { 8192 } else { 0 },
                    ControlFlags: JOB_OBJECT_IO_RATE_CONTROL_ENABLE,
                }
            };
            unsafe {
                // Non-zero return value means SUCCESS in SetIoRateControlInformationJobObject
                if set_io_rate(self.handle, &info) != 0 {
                    applied += 1;
                }
            }
        }
        applied
    }

    pub fn pids(&self) -> Vec<u32> {
        // Struct layout: DWORD NumberOfAssignedProcesses, DWORD NumberOfProcessIdsInList, ULONG_PTR ProcessIdList[N]
        const MAX_PIDS: usize = 256;
        let header_size = 8usize;
        let buf_len = header_size + MAX_PIDS * size_of::<usize>();
        let mut buf = vec![0u8; buf_len];
        let mut ret_len: DWORD = 0;
        unsafe {
            let ok = QueryInformationJobObject(
                self.handle,
                JOB_OBJECT_BASIC_PROCESS_ID_LIST,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as DWORD,
                &mut ret_len,
            );
            if ok == 0 {
                return Vec::new();
            }
            let count = u32::from_ne_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
            let count = count.min(MAX_PIDS);
            let mut out = Vec::with_capacity(count);
            for i in 0..count {
                let off = header_size + i * size_of::<usize>();
                let ptr = buf.as_ptr().add(off) as *const usize;
                out.push((*ptr) as u32);
            }
            out
        }
    }

    pub fn terminate(&self, exit_code: u32) {
        unsafe {
            let _ = TerminateJobObject(self.handle, exit_code);
        }
    }
}

impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

pub fn set_process_io_priority(h_proc: HANDLE, prio: IoPriority) -> bool {
    let Some(raw_fn) = get_proc_addr("ntdll.dll", b"NtSetInformationProcess\0") else {
        return false;
    };
    let nt_set: FnNtSetInformationProcess = unsafe { std::mem::transmute(raw_fn) };
    let val: ULONG = prio.as_win32();
    unsafe {
        nt_set(
            h_proc,
            PROCESS_IO_PRIORITY_CLASS,
            &val as *const _ as *const c_void,
            size_of::<ULONG>() as ULONG,
        ) == 0
    }
}

pub fn set_process_memory_priority(h_proc: HANDLE, prio: MemoryPriority) -> bool {
    let Some(raw_fn) = get_proc_addr("kernel32.dll", b"SetProcessInformation\0") else {
        return false;
    };
    let set_info: FnSetProcessInformation = unsafe { std::mem::transmute(raw_fn) };
    let val: ULONG = prio.as_win32();
    unsafe {
        set_info(
            h_proc,
            PROCESS_MEMORY_PRIORITY_CLASS,
            &val as *const _ as *const c_void,
            size_of::<ULONG>() as DWORD,
        ) != 0
    }
}

pub fn govern_pid_soft(
    pid: u32,
    tier: &TierConfig,
    logical_cpus: u32,
    paused: bool,
    trim_ram: bool,
) -> bool {
    unsafe {
        let h = OpenProcess(
            PROCESS_SET_INFORMATION | PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION,
            0,
            pid,
        );
        if h.is_null() {
            return false;
        }
        if paused {
            let _ = SetPriorityClass(h, NORMAL_PRIORITY_CLASS);
            let _ = SetProcessAffinityMask(h, full_affinity_mask(logical_cpus));
            let _ = set_process_io_priority(h, IoPriority::Normal);
            let _ = set_process_memory_priority(h, MemoryPriority::Normal);
        } else {
            let _ = SetPriorityClass(h, priority_class_dword(tier.cpu_priority));
            let _ = SetProcessAffinityMask(
                h,
                worker_affinity_mask(logical_cpus, tier.reserve_threads),
            );
            let _ = set_process_io_priority(h, tier.io_priority);
            let _ = set_process_memory_priority(h, tier.memory_priority);
            if trim_ram {
                let _ = K32EmptyWorkingSet(h);
            }
        }
        CloseHandle(h);
        true
    }
}

pub fn kill_pid(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1) != 0;
        CloseHandle(h);
        ok
    }
}

pub fn trim_pid_ram(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = K32EmptyWorkingSet(h) != 0;
        CloseHandle(h);
        ok
    }
}

#[derive(Debug, Clone)]
pub struct ProcEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
}

pub fn snapshot_processes() -> Vec<ProcEntry> {
    let mut out = Vec::with_capacity(256);
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as DWORD;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                out.push(ProcEntry {
                    pid: pe.th32ProcessID,
                    parent_pid: pe.th32ParentProcessID,
                    name: from_wide_buf(&pe.szExeFile),
                });
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ProcSample {
    pub working_set_bytes: u64,
    pub commit_bytes: u64,
    pub cpu_100ns: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub priority_class: DWORD,
}

pub fn sample_process(pid: u32) -> Option<ProcSample> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        let h = if h.is_null() {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
        } else {
            h
        };
        if h.is_null() {
            return None;
        }

        let mut mem: PROCESS_MEMORY_COUNTERS = zeroed();
        mem.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as DWORD;
        let _ = K32GetProcessMemoryInfo(h, &mut mem, mem.cb);

        let mut ct = FILETIME::default();
        let mut et = FILETIME::default();
        let mut kt = FILETIME::default();
        let mut ut = FILETIME::default();
        let _ = GetProcessTimes(h, &mut ct, &mut et, &mut kt, &mut ut);

        let mut io = IO_COUNTERS::default();
        let _ = GetProcessIoCounters(h, &mut io);

        let prio = GetPriorityClass(h);
        CloseHandle(h);

        Some(ProcSample {
            working_set_bytes: mem.WorkingSetSize as u64,
            commit_bytes: mem.PagefileUsage as u64,
            cpu_100ns: kt.to_u64().saturating_add(ut.to_u64()),
            io_read_bytes: io.ReadTransferCount,
            io_write_bytes: io.WriteTransferCount,
            priority_class: prio,
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMemory {
    pub total_gb: f64,
    pub used_gb: f64,
    pub pct: f64,
}

pub fn system_memory() -> SystemMemory {
    unsafe {
        let mut ms: MEMORYSTATUSEX = zeroed();
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as DWORD;
        if GlobalMemoryStatusEx(&mut ms) == 0 || ms.ullTotalPhys == 0 {
            return SystemMemory::default();
        }
        let used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys);
        let gb = (1024.0 * 1024.0 * 1024.0) as f64;
        SystemMemory {
            total_gb: ms.ullTotalPhys as f64 / gb,
            used_gb: used as f64 / gb,
            pct: (used as f64 / ms.ullTotalPhys as f64) * 100.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemCpuTimes {
    pub idle: u64,
    pub total: u64,
}

pub fn system_cpu_times() -> SystemCpuTimes {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
            return SystemCpuTimes::default();
        }
        let idle_u = idle.to_u64();
        let total_u = kernel.to_u64().saturating_add(user.to_u64());
        SystemCpuTimes {
            idle: idle_u,
            total: total_u,
        }
    }
}

pub fn cpu_pct_delta(prev: SystemCpuTimes, curr: SystemCpuTimes) -> f64 {
    let dt = curr.total.saturating_sub(prev.total);
    if dt == 0 {
        return 0.0;
    }
    let di = curr.idle.saturating_sub(prev.idle);
    let busy = dt.saturating_sub(di);
    ((busy as f64 / dt as f64) * 100.0).clamp(0.0, 100.0)
}

pub struct SpawnedProcess {
    pub h_process: HANDLE,
    pub h_thread: HANDLE,
    pub pid: u32,
}

unsafe impl Send for SpawnedProcess {}

impl SpawnedProcess {
    pub fn spawn_suspended(
        command_line: &str,
        cwd: Option<&str>,
        env_overrides: &HashMap<String, String>,
    ) -> Result<Self, String> {
        let mut cmd_w = to_wide(command_line);
        let cwd_w = cwd.map(to_wide);

        // Build full merged UTF-16 environment block (case-insensitive key merge on Windows)
        let mut merged: BTreeMap<String, (String, String)> = BTreeMap::new();
        for (k, v) in std::env::vars() {
            merged.insert(k.to_ascii_uppercase(), (k, v));
        }
        for (k, v) in env_overrides {
            merged.insert(k.to_ascii_uppercase(), (k.clone(), v.clone()));
        }
        let mut env_block: Vec<u16> = Vec::new();
        for (_, (k, v)) in merged {
            let pair = format!("{}={}", k, v);
            env_block.extend(OsStr::new(&pair).encode_wide());
            env_block.push(0);
        }
        env_block.push(0);

        unsafe {
            let mut si: STARTUPINFOW = zeroed();
            si.cb = size_of::<STARTUPINFOW>() as DWORD;
            let mut pi: PROCESS_INFORMATION = zeroed();

            let ok = CreateProcessW(
                null(),
                cmd_w.as_mut_ptr(),
                null_mut(),
                null_mut(),
                1, // inherit stdout/stderr/stdin handles!
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                env_block.as_mut_ptr() as *mut c_void,
                cwd_w.as_ref().map(|v| v.as_ptr()).unwrap_or(null()),
                &si,
                &mut pi,
            );
            if ok == 0 {
                return Err(format!("CreateProcessW failed: err={}", GetLastError()));
            }
            Ok(Self {
                h_process: pi.hProcess,
                h_thread: pi.hThread,
                pid: pi.dwProcessId,
            })
        }
    }

    pub fn resume(&self) {
        unsafe {
            let _ = ResumeThread(self.h_thread);
        }
    }

    pub fn wait_timeout_ms(&self, ms: DWORD) -> bool {
        unsafe { WaitForSingleObject(self.h_process, ms) == WAIT_OBJECT_0 }
    }

    pub fn exit_code(&self) -> i32 {
        unsafe {
            let mut code: DWORD = 1;
            if GetExitCodeProcess(self.h_process, &mut code) != 0 {
                code as i32
            } else {
                1
            }
        }
    }
}

impl Drop for SpawnedProcess {
    fn drop(&mut self) {
        unsafe {
            if !self.h_thread.is_null() {
                CloseHandle(self.h_thread);
            }
            if !self.h_process.is_null() {
                CloseHandle(self.h_process);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_struct_sizes_x64() {
        assert_eq!(size_of::<IO_COUNTERS>(), 48);
        assert_eq!(size_of::<JOBOBJECT_BASIC_LIMIT_INFORMATION>(), 64);
        assert_eq!(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(), 144);
        assert_eq!(size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>(), 8);
        assert_eq!(size_of::<JOBOBJECT_IO_RATE_CONTROL_INFORMATION>(), 40);
        assert_eq!(size_of::<MEMORYSTATUSEX>(), 64);
        assert_eq!(size_of::<PROCESS_MEMORY_COUNTERS>(), 72);
    }

    #[test]
    fn affinity_mask_reserves_low_threads() {
        assert_eq!(worker_affinity_mask(12, 2), 0b1111_1111_1100);
        assert_eq!(worker_affinity_mask(12, 4), 0b1111_1111_0000);
        assert_eq!(worker_affinity_mask(12, 6), 0b1111_1100_0000);
        assert_eq!(worker_affinity_mask(12, 12), 0b1000_0000_0000);
    }

    #[test]
    fn live_job_object_applies_tier_and_runs_child() {
        let job = JobObject::create(true).expect("create job");
        let tier = TierConfig::balanced_default();
        let cpus = logical_cpu_count();
        job.apply_tier(&tier, cpus, false, Some(2048));
        assert!(drive_to_nt_device('C').is_some());
        assert!(job.apply_io_limits(&tier.drive_io_limits, false) >= 1);

        let child = SpawnedProcess::spawn_suspended(
            "cmd.exe /c exit 0",
            None,
            &HashMap::new(),
        )
        .expect("spawn child");
        job.assign_handle(child.h_process).expect("assign job");
        assert!(set_process_io_priority(child.h_process, IoPriority::Low));
        assert!(set_process_memory_priority(
            child.h_process,
            MemoryPriority::Low
        ));
        child.resume();
        assert!(child.wait_timeout_ms(5000));
        assert_eq!(child.exit_code(), 0);
    }
}
