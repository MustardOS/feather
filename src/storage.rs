//! Flash local SharedObjects stored under the frontend's save directory.
use ruffle_core::backend::storage::StorageBackend;
use std::fs;
use std::path::{Component, PathBuf};

pub struct Saves(pub PathBuf);

impl Saves {
    fn file(&self, key: &str) -> Option<PathBuf> {
        let name = PathBuf::from(format!("{key}.sol"));
        if !name.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        Some(self.0.join(name))
    }
}

impl StorageBackend for Saves {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        fs::read(self.file(key)?).ok()
    }

    fn put(&mut self, key: &str, data: &[u8]) -> bool {
        let Some(path) = self.file(key) else {
            return false;
        };
        // Keep the previous save readable until the replacement has been written.
        let part = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| fs::write(&part, data))
            .and_then(|_| fs::rename(&part, &path));
        if result.is_err() {
            let _ = fs::remove_file(part);
        }
        result.is_ok()
    }

    fn remove_key(&mut self, key: &str) {
        if let Some(path) = self.file(key) {
            let _ = fs::remove_file(path);
        }
    }
}
