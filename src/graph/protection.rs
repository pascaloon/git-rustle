//! Match provider branch protection to local and remote-tracking tips.
//! Git refs alone have no server-side protection bit.
use crate::git::{RefKind, RefSnapshot};
use gix::ObjectId;
use std::collections::{BTreeMap, HashSet};

#[derive(Default, PartialEq)]
struct Rules {
    names: HashSet<String>,
    patterns: Vec<String>,
}

impl Rules {
    fn matches(&self, branch: &str) -> bool {
        self.names.contains(branch)
            || self
                .patterns
                .iter()
                .any(|pattern| wildcard(pattern, branch))
    }
    fn empty(&self) -> bool {
        self.names.is_empty() && self.patterns.is_empty()
    }
}

// GitLab returns wildcard rules verbatim. Match the entire, case-sensitive
// branch name, including slashes, without interpreting regex metacharacters.
fn wildcard(pattern: &str, name: &str) -> bool {
    let (start, rest) = pattern.split_once('*').unwrap();
    let Some(mut name) = name.strip_prefix(start) else {
        return false;
    };
    let mut parts = rest.split('*');
    let end = parts.next_back().unwrap();
    let Some(middle) = name.strip_suffix(end) else {
        return false;
    };
    name = middle;
    for part in parts {
        let Some((_, tail)) = name.split_once(part) else {
            return false;
        };
        name = tail;
    }
    true
}

#[derive(Default)]
pub struct Protection {
    remotes: BTreeMap<String, (String, Rules)>,
    pub revision: u64,
}
impl Protection {
    pub fn configure(&mut self, remotes: &[(String, String)]) {
        let old = self.remotes.len();
        self.remotes
            .retain(|name, (url, _)| remotes.iter().any(|(n, u)| n == name && u == url));
        let retained = self.remotes.len();
        for (name, url) in remotes {
            self.remotes
                .entry(name.clone())
                .or_insert_with(|| (url.clone(), Rules::default()));
        }
        if old != retained || retained != self.remotes.len() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn update(&mut self, remote: String, rules: Vec<String>) {
        let Some((_, current)) = self.remotes.get_mut(&remote) else {
            return;
        };
        let (patterns, exact): (Vec<_>, Vec<_>) = rules.into_iter().partition(|r| r.contains('*'));
        let next = Rules {
            names: exact.into_iter().collect(),
            patterns,
        };
        if next != *current {
            *current = next;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn matches(&self, remote: Option<&str>, name: &str) -> bool {
        let fallback = matches!(name, "main" | "master");
        if let Some(remote) = remote {
            return match self.remotes.get(remote) {
                Some((_, rules)) if !rules.empty() => rules.matches(name),
                _ => fallback,
            };
        }
        let mut known = false;
        for (_, rules) in self.remotes.values() {
            known |= !rules.empty();
            if rules.matches(name) {
                return true;
            }
        }
        !known && fallback
    }

    pub fn tips(
        &self,
        refs: Option<&RefSnapshot>,
        ghosts: &[(ObjectId, String)],
    ) -> HashSet<ObjectId> {
        let remote_matches = |label: &str| {
            let Some((remote, branch)) = label.split_once('/') else {
                return false;
            };
            branch != "HEAD" && self.matches(Some(remote), branch)
        };
        let mut tips = HashSet::new();
        if let Some(refs) = refs {
            for r in &refs.refs {
                let protected = match r.kind {
                    RefKind::Head if refs.head_branch.as_ref() != Some(&r.name) => false,
                    RefKind::Head | RefKind::Branch => {
                        let upstream = refs
                            .upstreams
                            .get(&r.name)
                            .filter(|(remote, _)| remote != ".");
                        self.matches(upstream.map(|(remote, _)| remote.as_str()), &r.name)
                    }
                    RefKind::Remote => remote_matches(&r.name),
                    _ => false,
                };
                if protected {
                    tips.insert(r.id);
                }
            }
        }
        tips.extend(
            ghosts
                .iter()
                .filter(|(_, name)| remote_matches(name))
                .map(|(id, _)| *id),
        );
        tips
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::RefEntry;

    #[test]
    fn fallback_and_provider_rules_are_scoped_to_their_remote() {
        let mut p = Protection::default();
        let id = |n| ObjectId::from_bytes_or_panic(&[n; 20]);
        let refs = RefSnapshot {
            refs: [
                (1, "main", RefKind::Head),
                (2, "origin/master", RefKind::Remote),
                (3, "origin/release/1.x", RefKind::Remote),
                (4, "fork/release/1.x", RefKind::Remote),
                (5, "master", RefKind::Tag),
                (6, "dev/main", RefKind::Branch),
                (7, "stable", RefKind::Branch),
                (8, "origin/HEAD", RefKind::Remote),
            ]
            .into_iter()
            .map(|(n, name, kind)| RefEntry {
                id: id(n),
                name: name.into(),
                kind,
            })
            .collect(),
            head_branch: Some("main".into()),
            ..Default::default()
        };
        assert_eq!(p.tips(Some(&refs), &[]), HashSet::from([id(1), id(2)]));
        p.configure(&[("origin".into(), "old".into())]);
        p.update("origin".into(), vec!["stable".into(), "release/*".into()]);
        let ghosts = [(id(9), "origin/stable".into())];
        assert_eq!(
            p.tips(Some(&refs), &ghosts),
            HashSet::from([id(3), id(7), id(9)])
        );
        assert!(wildcard("release/*/v*.x", "release/a/b/v2.x"));
        assert!(!wildcard("release/*/v*.x", "release/a/v2.X"));
        p.configure(&[("origin".into(), "new".into())]);
        assert_eq!(p.tips(Some(&refs), &ghosts), HashSet::from([id(1), id(2)]));
    }
}
