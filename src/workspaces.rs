//! The user's pinned checkouts. Mutations merge under a cross-process lock.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Store {
    pub repositories: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_group: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub repositories: Vec<PathBuf>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Single(Store),
    Grouped { groups: Vec<LegacyGroup> },
}

#[derive(Deserialize)]
struct LegacyGroup {
    repositories: Vec<PathBuf>,
}

pub enum Change {
    Pin(PathBuf),
    Unpin(PathBuf),
    CreateGroup(String),
    RenameGroup(u64, String),
    RemoveGroup(u64),
    Move(PathBuf, Option<u64>),
}

pub fn file() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("git-rustle/workspaces.json"))
        .ok_or_else(|| io::Error::other("Cannot locate the workspace settings directory"))
}

impl Store {
    pub fn pins(&self) -> impl Iterator<Item = &PathBuf> {
        self.repositories
            .iter()
            .chain(self.groups.iter().flat_map(|group| &group.repositories))
    }

    pub fn group_of(&self, path: &Path) -> Option<u64> {
        self.groups
            .iter()
            .find(|group| {
                group
                    .repositories
                    .iter()
                    .any(|pin| crate::recent::same(pin, path))
            })
            .map(|group| group.id)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut store = match serde_json::from_slice(&bytes)? {
            Stored::Single(store) => store,
            Stored::Grouped { groups } => Self {
                repositories: groups
                    .into_iter()
                    .flat_map(|group| group.repositories)
                    .collect(),
                ..Self::default()
            },
        };
        let mut ids = HashSet::new();
        if store
            .groups
            .iter()
            .any(|group| group.id >= store.next_group || !ids.insert(group.id))
        {
            return Err(io::Error::other("Invalid repository group IDs"));
        }
        let mut seen = HashSet::new();
        store
            .repositories
            .retain(|path| seen.insert(crate::recent::path_key(path)));
        for group in &mut store.groups {
            group
                .repositories
                .retain(|path| seen.insert(crate::recent::path_key(path)));
        }
        Ok(store)
    }

    pub fn update(path: &Path, change: Change) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid workspace settings path"))?;
        fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        let mut store = Self::load(path)?;
        store.apply(change)?;
        let temporary = path.with_extension("tmp");
        let result = (|| {
            let mut file = File::create(&temporary)?;
            serde_json::to_writer_pretty(&mut file, &store)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        Ok(store)
    }

    fn apply(&mut self, change: Change) -> io::Result<()> {
        match change {
            Change::Pin(path) => {
                if !self.pins().any(|pin| crate::recent::same(pin, &path)) {
                    self.repositories.push(path);
                }
            }
            Change::Unpin(path) => {
                self.take_pin(&path);
            }
            Change::CreateGroup(name) => {
                let name = self.group_name(&name, None)?;
                let id = self.next_group;
                self.next_group = id
                    .checked_add(1)
                    .ok_or_else(|| io::Error::other("Repository group IDs exhausted"))?;
                self.groups.push(Group {
                    id,
                    name,
                    repositories: Vec::new(),
                });
            }
            Change::RenameGroup(id, name) => {
                let name = self.group_name(&name, Some(id))?;
                let index = self.group_index(id)?;
                self.groups[index].name = name;
            }
            Change::RemoveGroup(id) => {
                let index = self.group_index(id)?;
                self.repositories
                    .extend(self.groups.remove(index).repositories);
            }
            Change::Move(path, destination) => {
                let destination_index = destination.map(|id| self.group_index(id)).transpose()?;
                if destination != self.group_of(&path)
                    && let Some(pin) = self.take_pin(&path)
                {
                    match destination_index {
                        Some(index) => self.groups[index].repositories.push(pin),
                        None => self.repositories.push(pin),
                    }
                }
            }
        }
        Ok(())
    }

    fn group_index(&self, id: u64) -> io::Result<usize> {
        self.groups
            .iter()
            .position(|group| group.id == id)
            .ok_or_else(|| io::Error::other("This repository group was removed in another window."))
    }

    fn group_name(&self, name: &str, except: Option<u64>) -> io::Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(io::Error::other("Enter a group name."));
        }
        let key = name.to_lowercase();
        if key == "ungrouped"
            || self
                .groups
                .iter()
                .any(|group| Some(group.id) != except && group.name.to_lowercase() == key)
        {
            return Err(io::Error::other("Choose a different group name."));
        }
        Ok(name.to_owned())
    }

    fn take_pin(&mut self, path: &Path) -> Option<PathBuf> {
        std::iter::once(&mut self.repositories)
            .chain(self.groups.iter_mut().map(|group| &mut group.repositories))
            .find_map(|pins| {
                let index = pins.iter().position(|pin| crate::recent::same(pin, path))?;
                Some(pins.remove(index))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_settings_merge_aliases_and_keep_distinct_checkouts() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("workspaces.json");
        let client = PathBuf::from(r"C:\client\same-repo");
        let personal = PathBuf::from(r"C:\personal\same-repo");
        fs::write(
            &file,
            serde_json::to_vec(&serde_json::json!({
                "next_id": 3,
                "groups": [
                    {"id":0, "name":"Default", "repositories":[client]},
                    {"id":2, "name":"Work", "repositories":[r"\\?\c:\Client\same-repo", personal]},
                ],
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            Store::load(&file).unwrap().repositories,
            [client.clone(), personal.clone()]
        );
        let updated = Store::update(&file, Change::Unpin(r"c:/CLIENT/same-repo".into())).unwrap();
        assert_eq!(updated.repositories, std::slice::from_ref(&personal));
        assert_eq!(Store::load(&file).unwrap().repositories, [personal]);
        assert!(!fs::read_to_string(&file).unwrap().contains("groups"));
    }

    #[test]
    fn independent_writers_merge_and_preserve_corrupt_settings() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("workspaces.json");
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let file = file.clone();
                std::thread::spawn(move || {
                    Store::update(
                        &file,
                        Change::Pin(PathBuf::from(format!(r"C:\fixture-{i}"))),
                    )
                    .unwrap()
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        assert_eq!(Store::load(&file).unwrap().repositories.len(), 8);
        fs::write(&file, b"broken json").unwrap();
        assert!(Store::update(&file, Change::Pin(r"C:\fixture".into())).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"broken json");
    }

    #[test]
    fn flat_pins_can_be_grouped_by_path_and_survive_group_removal() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("workspaces.json");
        let client = PathBuf::from(r"C:\client\project");
        let release = PathBuf::from(r"C:\release\project");
        fs::write(
            &file,
            serde_json::to_vec(&serde_json::json!({
                "repositories": [client, release],
            }))
            .unwrap(),
        )
        .unwrap();
        let update = |change| Store::update(&file, change).unwrap();
        let work = update(Change::CreateGroup(" Client Work ".into())).groups[0].id;
        let review = update(Change::CreateGroup("Release Review".into())).groups[1].id;
        update(Change::Move(r"\\?\c:\Client\project".into(), Some(work)));
        update(Change::Move(release.clone(), Some(review)));
        update(Change::Pin(client.clone()));
        assert!(Store::update(&file, Change::RenameGroup(review, "client work".into())).is_err());
        let renamed = update(Change::RenameGroup(review, "Release".into()));
        assert_eq!(renamed.groups[1].name, "Release");
        assert!(renamed.repositories.is_empty());
        assert_eq!(renamed.group_of(&client), Some(work));
        assert_eq!(renamed.group_of(&release), Some(review));
        assert!(Store::update(&file, Change::Move(client.clone(), Some(999))).is_err());
        let removed = update(Change::RemoveGroup(work));
        assert_eq!(removed.repositories, std::slice::from_ref(&client));
        assert_eq!(removed.group_of(&release), Some(review));
        update(Change::Unpin(release));
        let reloaded = Store::load(&file).unwrap();
        assert_eq!(reloaded.pins().collect::<Vec<_>>(), [&client]);
        assert!(reloaded.groups[0].repositories.is_empty());
        let new_id = update(Change::CreateGroup("New work".into())).groups[1].id;
        assert_ne!(new_id, work);
    }
}
