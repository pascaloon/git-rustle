//! Lazy modal settings state and worker-side persistence.
use crate::remote::{self, Configuration, Provider};
use std::path::Path;

pub const GENERAL_PAGE: usize = 3;

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Self::Gitlab => "gitlab",
            Self::Github => "github",
        }
    }
}

pub enum Request {
    Load,
    SaveProject(Configuration),
    SaveProvider(Provider, crate::provider_settings::Draft),
}
pub enum Outcome {
    LoadedAll(Result<Loaded, String>),
    SavedPage(Result<String, String>),
}

pub struct Loaded {
    configs: Vec<Configuration>,
    providers: [crate::provider_settings::Draft; 2],
}

#[derive(Default)]
pub struct Settings {
    pub page: usize,
    pub project_selected: usize,
    pub projects: Vec<Configuration>,
    pub providers: [crate::provider_settings::Draft; 2],
    pub open: bool,
    pub session: u32,
    pub busy: bool,
    pub saving: bool,
    pub status: String,
    pub error: bool,
    pub request: Option<Request>,
}

impl Settings {
    pub fn provider_index(&self) -> Option<usize> {
        match self.page {
            1 => Some(0),
            2 => Some(1),
            _ => None,
        }
    }
    pub fn show(&mut self) {
        self.session = self.session.wrapping_add(1);
        self.open = true;
        self.busy = true;
        self.saving = false;
        self.projects.clear();
        self.providers = Default::default();
        self.status = "Loading repository remotes…".into();
        self.error = false;
        self.request = Some(Request::Load);
    }

    pub fn finish(&mut self, outcome: Outcome) {
        self.busy = false;
        self.saving = false;
        match outcome {
            Outcome::LoadedAll(Ok(loaded)) => {
                self.projects = loaded.configs;
                self.project_selected = self
                    .project_selected
                    .min(self.projects.len().saturating_sub(1));
                self.providers = loaded.providers;
                self.error = false;
                self.status.clear();
            }
            Outcome::SavedPage(Ok(message)) => {
                if let Some(index) = self.provider_index() {
                    let draft = &mut self.providers[index];
                    draft.has_token = !draft.forget && (!draft.token.is_empty() || draft.has_token);
                    draft.saved_url = draft
                        .validated_url(if self.page == 1 {
                            Provider::Gitlab
                        } else {
                            Provider::Github
                        })
                        .unwrap_or_else(|_| draft.url.clone());
                    draft.token.clear();
                    draft.forget = false;
                }
                self.status = message;
                self.error = false;
            }
            Outcome::LoadedAll(Err(error)) | Outcome::SavedPage(Err(error)) => {
                self.status = error;
                self.error = true;
            }
        }
    }

    pub fn save_page(&mut self) {
        if self.busy || self.page == GENERAL_PAGE {
            return;
        }
        self.request = if self.page == 0 {
            self.projects
                .get(self.project_selected)
                .cloned()
                .map(Request::SaveProject)
        } else if let Some(index) = self.provider_index() {
            let provider = if self.page == 1 {
                Provider::Gitlab
            } else {
                Provider::Github
            };
            let draft = self.providers[index].clone();
            if let Err(error) = draft.validated_url(provider) {
                self.status = error;
                self.error = true;
                return;
            }
            Some(Request::SaveProvider(provider, draft))
        } else {
            None
        };
        if self.request.is_some() {
            self.busy = true;
            self.saving = true;
            self.error = false;
            self.status = "Saving settings…".into();
        }
    }
}

pub fn execute(path: &Path, request: Request) -> Outcome {
    match request {
        Request::Load => Outcome::LoadedAll((|| {
            let settings = crate::provider_settings::load()?;
            Ok(Loaded {
                configs: remote::configurations(path)?,
                providers: [
                    crate::provider_settings::Draft::load(&settings, Provider::Gitlab)?,
                    crate::provider_settings::Draft::load(&settings, Provider::Github)?,
                ],
            })
        })()),
        Request::SaveProvider(provider, draft) => {
            Outcome::SavedPage(crate::provider_settings::save(provider, &draft))
        }
        Request::SaveProject(mut config) => Outcome::SavedPage((|| {
            config.project = config
                .project
                .filter(|p| !p.trim().is_empty())
                .map(|p| p.trim().to_string());
            let mut resolved = config.clone();
            crate::provider_settings::load()?.apply(&mut resolved);
            resolved.remote()?;
            save_config(path, &config)?;
            Ok("Saved for this project. Remote branches will refresh automatically.".into())
        })()),
    }
}

fn save_config(path: &Path, config: &Configuration) -> Result<(), String> {
    use crate::git::command;
    use std::io::Write;
    let worktree = command::checked(
        path,
        &["config", "--bool", "--get", "extensions.worktreeConfig"],
    )
    .is_ok_and(|v| v.starts_with(b"true"));
    let raw = command::checked(
        path,
        &[
            "rev-parse",
            "--git-path",
            if worktree {
                "config.worktree"
            } else {
                "config"
            },
        ],
    )?;
    let file = path.join(String::from_utf8_lossy(&raw).trim());
    let lock = std::path::PathBuf::from(format!("{}.lock", file.display()));
    let mut handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(|_| {
            "Cannot lock repository config. Another Git operation may be running.".to_string()
        })?;
    struct Guard(std::path::PathBuf);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _guard = Guard(lock.clone());
    let current = remote::configurations(path)?;
    if !current
        .iter()
        .any(|c| c.name == config.name && c.url == config.url)
    {
        return Err("Remote changed while settings were open; close and reopen settings.".into());
    }
    let original = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if worktree && e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Err("Cannot read repository config".into()),
    };
    handle
        .write_all(&original)
        .map_err(|_| "Cannot prepare updated config")?;
    drop(handle);
    for (key, value) in [
        ("rustle-provider", config.provider.as_deref()),
        ("rustle-api-url", config.api_url.as_deref()),
        ("rustle-project", config.project.as_deref()),
    ] {
        command::checked(
            path,
            &[
                "config",
                "--file",
                lock.to_str().ok_or("Config path is not UTF-8")?,
                "--replace-all",
                &format!("remote.{}.{key}", config.name),
                value.unwrap_or_default(),
            ],
        )?;
    }
    std::fs::rename(&lock, &file)
        .map_err(|_| "Cannot replace repository config. Original config retained.".to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::command::checked;

    fn config() -> Configuration {
        Configuration {
            name: "origin".into(),
            url: "git@work-alias:team/project.git".into(),
            provider: Some("gitlab".into()),
            api_url: Some("https://code.example:8443/gitlab".into()),
            project: Some("team/subgroup/project".into()),
        }
    }
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        checked(dir.path(), &["init", "--quiet"]).unwrap();
        checked(dir.path(), &["remote", "add", "origin", &config().url]).unwrap();
        checked(
            dir.path(),
            &[
                "config",
                "remote.origin.pushurl",
                "git@push-alias:team/project.git",
            ],
        )
        .unwrap();
        dir
    }

    #[test]
    fn saves_on_premise_config_without_changing_git_transport() {
        let dir = fixture();
        assert!(matches!(
            execute(dir.path(), Request::SaveProject(config())),
            Outcome::SavedPage(Ok(_))
        ));
        let configs = remote::configurations(dir.path()).unwrap();
        assert_eq!(configs[0].url, config().url);
        assert_eq!(
            configs[0].remote().unwrap().endpoint,
            "https://code.example:8443/gitlab/api/v4/projects/team%2Fsubgroup%2Fproject/repository/branches"
        );
        assert_eq!(
            checked(dir.path(), &["config", "remote.origin.pushurl"]).unwrap(),
            b"git@push-alias:team/project.git\n"
        );
        assert!(!dir.path().join(".git/config.lock").exists());
    }

    #[test]
    fn locked_stale_or_failed_save_preserves_config() {
        let dir = fixture();
        let file = dir.path().join(".git/config");
        let lock = dir.path().join(".git/config.lock");
        let original = std::fs::read(&file).unwrap();
        std::fs::write(&lock, b"other git process").unwrap();
        assert!(save_config(dir.path(), &config()).is_err());
        assert_eq!(std::fs::read(&lock).unwrap(), b"other git process");
        std::fs::remove_file(lock).unwrap();
        let mut stale = config();
        stale.url.push_str("-changed");
        assert!(save_config(dir.path(), &stale).is_err());
        let mut invalid = config();
        invalid.project = Some("invalid\0project".into());
        assert!(save_config(dir.path(), &invalid).is_err());
        assert_eq!(std::fs::read(file).unwrap(), original);
        assert!(!dir.path().join(".git/config.lock").exists());
    }

    #[test]
    fn worktree_configuration_is_saved_to_its_own_file() {
        let dir = fixture();
        checked(dir.path(), &["config", "extensions.worktreeConfig", "true"]).unwrap();
        let original = std::fs::read(dir.path().join(".git/config")).unwrap();
        assert!(matches!(
            execute(dir.path(), Request::SaveProject(config())),
            Outcome::SavedPage(Ok(_))
        ));
        assert_eq!(
            std::fs::read(dir.path().join(".git/config")).unwrap(),
            original
        );
        assert!(dir.path().join(".git/config.worktree").exists());
        assert_eq!(
            remote::configurations(dir.path()).unwrap()[0]
                .project
                .as_deref(),
            Some("team/subgroup/project")
        );
    }

    #[test]
    fn project_save_keeps_transport_and_existing_api_override() {
        let dir = fixture();
        let mut config = config();
        config.provider = Some("gitlab".into());
        config.project = Some("team/renamed".into());
        match execute(dir.path(), Request::SaveProject(config)) {
            Outcome::SavedPage(Ok(_)) => {}
            _ => panic!("project save failed"),
        }
        let configs = remote::configurations(dir.path()).unwrap();
        assert_eq!(configs[0].url, self::config().url);
        assert_eq!(configs[0].api_url, self::config().api_url);
        assert_eq!(configs[0].project.as_deref(), Some("team/renamed"));
        assert!(configs[0].remote().is_ok());
    }

    #[test]
    fn global_drafts_can_save_without_project_remotes_and_remain_independent() {
        let mut settings = Settings {
            page: 1,
            ..Default::default()
        };
        settings.providers[0].url = "https://gitlab.com".into();
        settings.providers[1].url = "https://github.com".into();
        settings.providers[0].token = "new-token".into();
        settings.save_page();
        assert!(matches!(
            settings.request,
            Some(Request::SaveProvider(Provider::Gitlab, _))
        ));
        settings.finish(Outcome::SavedPage(Ok("saved".into())));
        assert!(settings.providers[0].has_token);
        assert!(settings.providers[0].token.is_empty());
        assert_eq!(
            settings.providers[0].token_text(),
            crate::provider_settings::MASK
        );
        assert!(!settings.providers[1].has_token);
        assert_eq!(settings.providers[1].url, "https://github.com");
    }

    #[test]
    fn general_page_never_indexes_or_saves_provider_drafts() {
        let mut settings = Settings {
            page: GENERAL_PAGE,
            ..Default::default()
        };
        settings.providers[0].url = "https://gitlab.example".into();
        settings.providers[1].url = "https://github.example".into();
        assert_eq!(settings.provider_index(), None);
        settings.save_page();
        assert!(settings.request.is_none());
        assert!(!settings.busy && !settings.saving);
        settings.finish(Outcome::SavedPage(Ok("unrelated completion".into())));
        assert_eq!(settings.providers[0].url, "https://gitlab.example");
        assert_eq!(settings.providers[1].url, "https://github.example");
        settings.page = 1;
        assert_eq!(settings.provider_index(), Some(0));
        settings.page = 2;
        assert_eq!(settings.provider_index(), Some(1));
    }
}
