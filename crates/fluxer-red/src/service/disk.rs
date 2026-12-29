//! Community icons, avatars, emojis and stickers kept on disk between launches. Their addresses
//! name one version of the file, so what was saved never goes stale.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

/// How much is kept. Past it the oldest files go, down to three quarters.
const LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Disk {
    folder: PathBuf,
}

impl Disk {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn read(&self, url: &str) -> Option<Vec<u8>> {
        fs::read(self.path(url)?).ok()
    }

    /// Nothing is lost if it can't be saved, so errors are left alone.
    pub fn write(&self, url: &str, bytes: &[u8]) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let Some(path) = self.path(url) else {
            return;
        };
        let part = self.folder.join(format!(
            "{}-{}.part",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if fs::create_dir_all(&self.folder).is_ok()
            && (fs::write(&part, bytes).is_err() || fs::rename(&part, path).is_err())
        {
            let _ = fs::remove_file(part);
        }
    }

    pub fn remove(&self, url: &str) {
        if let Some(path) = self.path(url) {
            let _ = fs::remove_file(path);
        }
    }

    pub fn clear(&self) {
        let _ = fs::remove_dir_all(&self.folder);
    }

    pub fn prune(&self) {
        self.prune_to(LIMIT);
    }

    fn prune_to(&self, limit: u64) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                let age = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                Some((age, meta.len(), entry.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        if total <= limit {
            return;
        }
        files.sort();
        for (_, size, path) in files {
            if total <= limit / 4 * 3 {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }

    /// The file for an address, named after all of it. None when the name would be too long.
    fn path(&self, url: &str) -> Option<PathBuf> {
        let (_, rest) = url.split_once("://")?;
        let name: String = rest
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => c,
                _ => '~',
            })
            .collect();
        (name.len() <= 200 && !name.ends_with(".part")).then(|| self.folder.join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str) -> Disk {
        let folder = std::env::temp_dir().join(format!("fluxer-red-{name}-{}", std::process::id()));
        let disk = Disk::new(folder);
        disk.clear();
        disk
    }

    #[test]
    fn keeps_a_file_per_address_until_it_is_cleared() {
        let disk = disk("keeps");
        let small = "https://media.test/avatars/1/a.png?size=128";
        let large = "https://media.test/avatars/1/a.png?size=512";
        assert_eq!(disk.read(small), None);
        disk.write(small, b"small");
        disk.write(large, b"large");
        assert_eq!(disk.read(small).as_deref(), Some(&b"small"[..]));
        assert_eq!(disk.read(large).as_deref(), Some(&b"large"[..]));
        disk.remove(small);
        assert_eq!(disk.read(small), None);
        disk.clear();
        assert_eq!(disk.read(large), None);
    }

    #[test]
    fn an_address_cannot_leave_the_folder() {
        let disk = disk("inside");
        let path = disk.path("https://media.test/../../etc/passwd").unwrap();
        assert_eq!(path.parent(), Some(disk.folder.as_path()));
        let long = format!("https://media.test/{}", "a".repeat(300));
        assert_eq!(disk.path(&long), None);
        assert_eq!(disk.path("no address"), None);
    }

    #[test]
    fn lets_files_go_past_the_limit() {
        let disk = disk("prune");
        for i in 0..8 {
            disk.write(&format!("https://media.test/{i}"), &[0; 100]);
        }
        let left = || fs::read_dir(&disk.folder).unwrap().count();
        disk.prune_to(800);
        assert_eq!(left(), 8);
        disk.prune_to(400);
        assert_eq!(left(), 3);
        disk.clear();
    }
}
