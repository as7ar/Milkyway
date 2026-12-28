mod runtime;

pub use runtime::{Result as RuntimeResult, ServerConfig, ServerError, ServerRuntime};

use std::sync::atomic::{AtomicBool, Ordering};

pub struct Server {
    running: AtomicBool,
}

impl Server {
    pub const fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
        }
    }

    pub fn start(&self) -> bool {
        !self.running.swap(true, Ordering::AcqRel)
    }

    pub fn stop(&self) -> bool {
        self.running.swap(false, Ordering::AcqRel)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}
