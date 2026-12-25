use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveBucket {
    Accounts,
    Economy,
    Ranks,
    Locations,
    Guilds,
    Security,
}

#[derive(Debug)]
pub struct CoreEngine {
    pub version: &'static str,
    pub cmd_count: u64,
    pub chat_locked: bool,
    pub slowchat_secs: u64,
    pub maintenance: bool,
    pub sound_enabled: bool,
    pub auto_clearlag_secs: u64,
    pub clearlag_timer: u64,
    pub dirty: HashSet<SaveBucket>,
}

impl Default for CoreEngine {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            cmd_count: 0,
            chat_locked: false,
            slowchat_secs: 0,
            maintenance: false,
            sound_enabled: true,
            auto_clearlag_secs: 600,
            clearlag_timer: 600,
            dirty: HashSet::new(),
        }
    }
}

impl CoreEngine {
    pub fn ensure_dirs() {
        let _ = fs::create_dir_all("data");
    }

    #[inline]
    pub fn mark(&mut self, bucket: SaveBucket) {
        self.dirty.insert(bucket);
    }

    pub fn drain_dirty(&mut self) -> HashSet<SaveBucket> {
        std::mem::take(&mut self.dirty)
    }

    pub fn write_json_atomic<T: Serialize>(path: &str, value: &T) -> Result<(), String> {
        if let Some(parent) = Path::new(path).parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
        let payload = serde_json::to_string_pretty(value).map_err(|e| format!("json: {e}"))?;
        let tmp = format!("{path}.tmp");
        if fs::write(&tmp, payload.as_bytes()).is_ok() {
            if fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(&tmp);
        }
        fs::write(path, payload.as_bytes()).map_err(|e| format!("write: {e}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfMode {
    Optimal,
    Balanced,
    Eco,
}

#[derive(Debug)]
pub struct PerfMonitor {
    pub avg_mspt: f64,
    pub ticks: u64,
    pub tab_period_ticks: u64,
    pub animations: bool,
    pub mode: PerfMode,
}

impl Default for PerfMonitor {
    fn default() -> Self {
        Self {
            avg_mspt: 5.0,
            ticks: 0,
            tab_period_ticks: 20,
            animations: true,
            mode: PerfMode::Optimal,
        }
    }
}

impl PerfMonitor {
    pub fn sample(&mut self, mspt: f64) -> PerfMode {
        let c = mspt.clamp(0.1, 500.0);
        self.avg_mspt = self.avg_mspt * 0.75 + c * 0.25;
        if self.avg_mspt < 28.0 {
            self.mode = PerfMode::Optimal;
            self.tab_period_ticks = 20;
            self.animations = true;
        } else if self.avg_mspt < 45.0 {
            self.mode = PerfMode::Balanced;
            self.tab_period_ticks = 40;
            self.animations = true;
        } else {
            self.mode = PerfMode::Eco;
            self.tab_period_ticks = 60;
            self.animations = false;
        }
        self.mode
    }

    pub fn tps(&self) -> f64 {
        if self.avg_mspt <= 50.0 {
            20.0
        } else {
            (1000.0 / self.avg_mspt).clamp(1.0, 20.0)
        }
    }

    #[inline]
    pub fn high_load(&self) -> bool {
        self.avg_mspt >= 40.0
    }
}
