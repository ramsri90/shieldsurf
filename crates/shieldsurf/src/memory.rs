use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use webkit2gtk::{CacheModel, MemoryPressureSettings, WebContext, WebContextExt, WebsiteDataManager};

#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryStats {
    pub main_rss_kb: u64,
    pub webkit_rss_kb: u64,
    pub total_rss_kb: u64,
    pub webkit_proc_count: usize,
}

impl MemoryStats {
    pub fn total_mb(&self) -> f64 {
        self.total_rss_kb as f64 / 1024.0
    }

    pub fn main_mb(&self) -> f64 {
        self.main_rss_kb as f64 / 1024.0
    }

    pub fn webkit_mb(&self) -> f64 {
        self.webkit_rss_kb as f64 / 1024.0
    }
}

/// Returns a short label describing the memory metric used on this platform.
#[cfg(unix)]
pub fn metric_label() -> &'static str {
    "PSS"
}

/// Returns `"Private WS"` when `K32QueryWorkingSetEx` succeeds for the main process,
/// or `"Working Set"` when falling back to `PROCESS_MEMORY_COUNTERS_EX::WorkingSetSize`.
#[cfg(windows)]
pub fn metric_label() -> &'static str {
    if windows_impl::last_used_private_ws() {
        "Private WS"
    } else {
        "Working Set"
    }
}

#[cfg(unix)]
fn page_size_kb() -> u64 {
    let sz = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if sz > 0 {
        (sz as u64) / 1024
    } else {
        4
    }
}

#[cfg(unix)]
pub fn read_pid_memory_kb(pid: u32) -> u64 {
    // Prefer Proportional Set Size (PSS) from smaps_rollup so shared libraries
    // (libwebkit2gtk, libgtk-3, etc.) aren't double-counted across processes.
    let smaps_path = format!("/proc/{pid}/smaps_rollup");
    if let Ok(content) = fs::read_to_string(smaps_path) {
        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                if let Some(kb_str) = rest.split_whitespace().next() {
                    if let Ok(kb) = kb_str.parse::<u64>() {
                        return kb;
                    }
                }
            }
        }
    }

    let statm_path = format!("/proc/{pid}/statm");
    if let Ok(content) = fs::read_to_string(statm_path) {
        let mut parts = content.split_whitespace();
        let _size = parts.next();
        if let Some(resident) = parts.next() {
            if let Ok(pages) = resident.parse::<u64>() {
                return pages * page_size_kb();
            }
        }
    }
    0
}

#[cfg(unix)]
fn collect_descendant_pids(root_pid: u32) -> Vec<u32> {
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();

    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Ok(pid) = name_str.parse::<u32>() else {
                continue;
            };
            let stat_path = entry.path().join("stat");
            if let Ok(stat) = fs::read_to_string(stat_path) {
                // comm can contain spaces/parens; find last ')'
                if let Some(rparen) = stat.rfind(')') {
                    let after = &stat[rparen + 1..];
                    let mut fields = after.split_whitespace();
                    let _state = fields.next();
                    if let Some(ppid_str) = fields.next() {
                        if let Ok(ppid) = ppid_str.parse::<u32>() {
                            children_map.entry(ppid).or_default().push(pid);
                        }
                    }
                }
            }
        }
    }

    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![root_pid];
    visited.insert(root_pid);

    while let Some(curr) = stack.pop() {
        if let Some(kids) = children_map.get(&curr) {
            for &kid in kids {
                if visited.insert(kid) {
                    result.push(kid);
                    stack.push(kid);
                }
            }
        }
    }

    result
}

#[cfg(unix)]
pub fn measure_browser_memory() -> MemoryStats {
    let self_pid = std::process::id();
    let main_rss_kb = read_pid_memory_kb(self_pid);
    let descendants = collect_descendant_pids(self_pid);

    let mut webkit_rss_kb = 0u64;
    let mut webkit_proc_count = 0usize;

    for pid in descendants {
        let rss = read_pid_memory_kb(pid);
        if rss > 0 {
            webkit_rss_kb += rss;
            webkit_proc_count += 1;
        }
    }

    MemoryStats {
        main_rss_kb,
        webkit_rss_kb,
        total_rss_kb: main_rss_kb + webkit_rss_kb,
        webkit_proc_count,
    }
}

#[cfg(unix)]
pub fn apply_memory_pressure_settings(memory_limit_mb: u32, low_memory_mode: bool) {
    let mut settings = MemoryPressureSettings::new();
    // Keep at least 512 MB per WebKit process so media/YouTube tabs don't get killed.
    let limit = memory_limit_mb.max(512);
    settings.set_memory_limit(limit);
    if low_memory_mode {
        settings.set_poll_interval(2.0);
        settings.set_kill_threshold(0.97);
        settings.set_strict_threshold(0.78);
        settings.set_conservative_threshold(0.55);
    } else {
        settings.set_poll_interval(3.0);
        settings.set_kill_threshold(0.98);
        settings.set_strict_threshold(0.85);
        settings.set_conservative_threshold(0.65);
    }
    WebsiteDataManager::set_memory_pressure_settings(&mut settings);
}

#[cfg(unix)]
pub fn configure_web_context_memory(context: &WebContext, _low_memory_mode: bool) {
    context.set_cache_model(CacheModel::WebBrowser);
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Memory::{VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT};
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, K32QueryWorkingSetEx, PROCESS_MEMORY_COUNTERS,
        PROCESS_MEMORY_COUNTERS_EX, PSAPI_WORKING_SET_EX_INFORMATION,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    const PAGE_SIZE_BYTES: usize = 4096;
    const PAGE_SIZE_KB: u64 = 4;
    const QUERY_CHUNK_PAGES: usize = 4096;
    // PSAPI_WORKING_SET_EX_BLOCK bitfield layout:
    // bit 0: Valid, bits 1..=3: ShareCount, bits 4..=14: Win32Protection, bit 15: Shared
    const WS_EX_VALID_MASK: usize = 1;
    const WS_EX_SHARED_MASK: usize = 1 << 15;

    static LAST_USED_PRIVATE_WS: AtomicBool = AtomicBool::new(true);

    pub fn last_used_private_ws() -> bool {
        LAST_USED_PRIVATE_WS.load(Ordering::Relaxed)
    }

    struct HandleGuard(HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn read_private_ws_kb(handle: HANDLE) -> Option<u64> {
        let mut addr: usize = 0;
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let mbi_size = size_of::<MEMORY_BASIC_INFORMATION>();
        let mut query_buf: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = Vec::new();
        let mut private_pages: u64 = 0;
        let mut valid_pages: u64 = 0;
        let mut saw_commit_region = false;

        loop {
            let ret = unsafe {
                VirtualQueryEx(
                    handle,
                    Some(addr as *const c_void),
                    &mut mbi,
                    mbi_size,
                )
            };
            if ret == 0 {
                break;
            }

            if mbi.State == MEM_COMMIT && mbi.RegionSize > 0 {
                saw_commit_region = true;
                let region_base = mbi.BaseAddress as usize;
                let page_count = mbi.RegionSize.div_ceil(PAGE_SIZE_BYTES);
                let mut offset = 0usize;

                while offset < page_count {
                    let batch = (page_count - offset).min(QUERY_CHUNK_PAGES);
                    query_buf.clear();
                    query_buf.resize(batch, PSAPI_WORKING_SET_EX_INFORMATION::default());
                    for (i, entry) in query_buf.iter_mut().enumerate() {
                        entry.VirtualAddress =
                            (region_base + (offset + i) * PAGE_SIZE_BYTES) as *mut c_void;
                    }

                    let cb = (batch * size_of::<PSAPI_WORKING_SET_EX_INFORMATION>()) as u32;
                    let ok = unsafe {
                        K32QueryWorkingSetEx(handle, query_buf.as_mut_ptr() as *mut c_void, cb)
                    };
                    if !ok.as_bool() {
                        return None;
                    }

                    for entry in &query_buf {
                        let flags = unsafe { entry.VirtualAttributes.Flags };
                        if (flags & WS_EX_VALID_MASK) != 0 {
                            valid_pages += 1;
                            if (flags & WS_EX_SHARED_MASK) == 0 {
                                private_pages += 1;
                            }
                        }
                    }

                    offset += batch;
                }
            }

            let region_base = mbi.BaseAddress as usize;
            let Some(next) = region_base.checked_add(mbi.RegionSize) else {
                break;
            };
            if next <= addr {
                break;
            }
            addr = next;
        }

        if saw_commit_region && valid_pages == 0 {
            return None;
        }
        Some(private_pages * PAGE_SIZE_KB)
    }

    fn read_working_set_kb(handle: HANDLE) -> u64 {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            GetProcessMemoryInfo(
                handle,
                &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
                counters.cb,
            )
        };
        if ok.is_ok() {
            (counters.WorkingSetSize as u64) / 1024
        } else {
            0
        }
    }

    /// Reads memory usage in KB for `pid`.
    /// Prefers true Private Working Set via `K32QueryWorkingSetEx`; if `K32QueryWorkingSetEx`
    /// fails (e.g. sandboxed/protected process lacking `PROCESS_VM_READ`), falls back to
    /// `PROCESS_MEMORY_COUNTERS_EX::WorkingSetSize` via `GetProcessMemoryInfo`.
    pub fn read_pid_memory_kb_ex(pid: u32) -> (u64, bool) {
        if let Ok(handle) =
            unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) }
        {
            let guard = HandleGuard(handle);
            if let Some(private_ws_kb) = read_private_ws_kb(guard.0) {
                return (private_ws_kb, true);
            }
            return (read_working_set_kb(guard.0), false);
        }

        if let Ok(handle) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            let guard = HandleGuard(handle);
            return (read_working_set_kb(guard.0), false);
        }

        (0, false)
    }

    fn build_children_map() -> HashMap<u32, Vec<u32>> {
        let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
        let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return children_map;
        };
        let _guard = HandleGuard(snapshot);

        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok() {
            loop {
                children_map
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                    break;
                }
            }
        }

        children_map
    }

    pub fn collect_tree_pids(roots: &[u32]) -> HashSet<u32> {
        let children_map = build_children_map();
        let mut visited = HashSet::new();
        let mut stack: Vec<u32> = Vec::with_capacity(roots.len());

        for &root in roots {
            if root != 0 && visited.insert(root) {
                stack.push(root);
            }
        }

        while let Some(curr) = stack.pop() {
            if let Some(kids) = children_map.get(&curr) {
                for &kid in kids {
                    if visited.insert(kid) {
                        stack.push(kid);
                    }
                }
            }
        }

        visited
    }

    pub fn set_last_used_private_ws(val: bool) {
        LAST_USED_PRIVATE_WS.store(val, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub fn read_pid_memory_kb(pid: u32) -> u64 {
    windows_impl::read_pid_memory_kb_ex(pid).0
}

#[cfg(windows)]
pub fn measure_browser_memory() -> MemoryStats {
    measure_browser_memory_with_pids(&[])
}

#[cfg(windows)]
pub fn measure_browser_memory_with_pids(extra_root_pids: &[u32]) -> MemoryStats {
    let self_pid = std::process::id();
    let (main_rss_kb, used_private_ws) = windows_impl::read_pid_memory_kb_ex(self_pid);
    windows_impl::set_last_used_private_ws(used_private_ws);

    let mut roots = Vec::with_capacity(1 + extra_root_pids.len());
    roots.push(self_pid);
    roots.extend_from_slice(extra_root_pids);

    let mut all_pids = windows_impl::collect_tree_pids(&roots);
    all_pids.remove(&self_pid);

    let mut webkit_rss_kb = 0u64;
    let mut webkit_proc_count = 0usize;

    for pid in all_pids {
        let kb = read_pid_memory_kb(pid);
        if kb > 0 {
            webkit_rss_kb += kb;
            webkit_proc_count += 1;
        }
    }

    MemoryStats {
        main_rss_kb,
        webkit_rss_kb,
        total_rss_kb: main_rss_kb + webkit_rss_kb,
        webkit_proc_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_measure_memory_self() {
        let stats = measure_browser_memory();
        assert!(stats.main_rss_kb > 0);
        assert!(stats.total_rss_kb >= stats.main_rss_kb);
        assert!(!metric_label().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn test_measure_memory_with_extra_self_pid_deduplicates() {
        let self_pid = std::process::id();
        let baseline = measure_browser_memory();
        let with_dup = measure_browser_memory_with_pids(&[self_pid, self_pid]);
        assert_eq!(with_dup.webkit_proc_count, baseline.webkit_proc_count);
        assert!(
            matches!(metric_label(), "Private WS" | "Working Set"),
            "unexpected metric label: {}",
            metric_label()
        );
        eprintln!(
            "metric={} main_kb={} webkit_kb={} webkit_procs={}",
            metric_label(),
            baseline.main_rss_kb,
            baseline.webkit_rss_kb,
            baseline.webkit_proc_count
        );
    }
}
