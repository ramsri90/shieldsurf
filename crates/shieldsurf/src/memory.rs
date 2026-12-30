use std::collections::HashSet;
use std::fs;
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

fn page_size_kb() -> u64 {
    let sz = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if sz > 0 {
        (sz as u64) / 1024
    } else {
        4
    }
}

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

fn collect_descendant_pids(root_pid: u32) -> Vec<u32> {
    let mut children_map: std::collections::HashMap<u32, Vec<u32>> =
        std::collections::HashMap::new();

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

pub fn configure_web_context_memory(context: &WebContext, _low_memory_mode: bool) {
    context.set_cache_model(CacheModel::WebBrowser);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_measure_memory_self() {
        let stats = measure_browser_memory();
        assert!(stats.main_rss_kb > 0);
        assert!(stats.total_rss_kb >= stats.main_rss_kb);
    }
}
