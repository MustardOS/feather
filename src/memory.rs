use std::fs;

const ROOM: u64 = 32 << 10;
const TIDY_EVERY: u32 = 10;
const CHECK_EVERY: u32 = 30;

#[cfg(target_env = "gnu")]
mod heap {
    unsafe extern "C" {
        fn mallopt(parameter: i32, value: i32) -> i32;
        fn malloc_trim(keep: usize) -> i32;
    }
    const M_TRIM_THRESHOLD: i32 = -1;
    const M_MMAP_THRESHOLD: i32 = -3;

    pub fn prepare() {
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
            mallopt(M_TRIM_THRESHOLD, 8 << 20);
        }
    }

    pub fn trim() {
        unsafe {
            malloc_trim(0);
        }
    }
}

#[cfg(not(target_env = "gnu"))]
mod heap {
    pub fn prepare() {}
    pub fn trim() {}
}

pub struct Watch {
    kept: u64,
    steps: u32,
}

impl Watch {
    pub fn new() -> Self {
        heap::prepare();
        Self { kept: in_use(), steps: 0 }
    }

    pub fn look(&mut self) -> (bool, bool) {
        self.steps = (self.steps + 1) % CHECK_EVERY;
        let grown = self.steps == 0 && in_use() > self.kept + ROOM;
        (self.steps % TIDY_EVERY == 0, grown)
    }

    pub fn trim(&mut self) {
        heap::trim();
        self.kept = in_use();
    }
}

fn in_use() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
    line.and_then(|line| line.trim().trim_end_matches(" kB").parse().ok()).unwrap_or(0)
}
