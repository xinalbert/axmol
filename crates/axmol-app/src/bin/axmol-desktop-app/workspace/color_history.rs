//! The desktop's shared list of explicitly applied colors.

use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct ColorUse {
    pub rgb: [u8; 3],
    pub count: u64,
}

#[derive(Default)]
pub(crate) struct ColorHistory {
    path: Option<PathBuf>,
    entries: Vec<ColorUse>,
}

impl ColorHistory {
    pub(crate) fn user_path() -> Option<PathBuf> {
        let directory = if cfg!(target_os = "macos") {
            std::env::home_dir()?.join("Library/Application Support/AXMol")
        } else if cfg!(target_os = "windows") {
            PathBuf::from(std::env::var_os("APPDATA")?).join("AXMol")
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| std::env::home_dir().map(|home| home.join(".local/share")))?
                .join("axmol")
        };
        Some(directory.join("color-history.json"))
    }

    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let entries = read_entries(&path)?;
        Ok(Self {
            path: Some(path),
            entries,
        })
    }

    pub(crate) fn entries(&self) -> &[ColorUse] {
        &self.entries
    }

    pub(crate) fn record(&mut self, rgb: [u8; 3]) -> io::Result<()> {
        if let Some(path) = &self.path {
            match record_on_disk(path, rgb) {
                Ok(entries) => {
                    self.entries = entries;
                    return Ok(());
                }
                Err(error) => {
                    record(&mut self.entries, rgb);
                    return Err(error);
                }
            }
        }
        record(&mut self.entries, rgb);
        Ok(())
    }
}

fn record(entries: &mut Vec<ColorUse>, rgb: [u8; 3]) {
    let count = entries
        .iter()
        .position(|entry| entry.rgb == rgb)
        .map_or(1, |index| entries.remove(index).count.saturating_add(1));
    if entries.len() == LIMIT {
        entries.pop();
    }
    let index = entries.partition_point(|entry| entry.count > count);
    entries.insert(index, ColorUse { rgb, count });
}

fn read_entries(path: &Path) -> io::Result<Vec<ColorUse>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries: Vec<ColorUse> = serde_json::from_reader(file)?;
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.count));
    entries.truncate(LIMIT);
    Ok(entries)
}

fn record_on_disk(path: &Path, rgb: [u8; 3]) -> io::Result<Vec<ColorUse>> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut entries = read_entries(path)?;
    record(&mut entries, rgb);
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut pending, &entries)?;
    pending.flush()?;
    pending.persist(path)?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_and_recency_survive_reopen_and_merge_separate_instances() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("color-history.json");
        let red = [240, 0, 0];
        let blue = [0, 0, 240];
        let green = [0, 240, 0];
        let mut first = ColorHistory::open(path.clone()).unwrap();
        let mut second = ColorHistory::open(path.clone()).unwrap();
        for rgb in [blue, red, blue] {
            first.record(rgb).unwrap();
        }
        second.record(green).unwrap();
        assert_eq!(
            second
                .entries
                .iter()
                .map(|entry| entry.rgb)
                .collect::<Vec<_>>(),
            [blue, green, red]
        );
        second.record(red).unwrap();
        let history = ColorHistory::open(path).unwrap();
        assert_eq!(
            history.entries,
            [
                ColorUse { rgb: red, count: 2 },
                ColorUse {
                    rgb: blue,
                    count: 2
                },
                ColorUse {
                    rgb: green,
                    count: 1
                },
            ]
        );
    }
}
