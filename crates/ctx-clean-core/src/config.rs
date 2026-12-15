use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Deserialize;

use crate::actions::AgentKind;
use crate::model::Tier;

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tokenizer {
    #[default]
    Chars,
    Cl100kBase,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub tokenizer: Tokenizer,
    pub review_threshold: u8,
    pub safe_threshold: u8,
    pub protected_patterns: Vec<String>,
    pub noise_patterns: Vec<String>,
    pub dependency_allowlist: Vec<String>,
    pub drift_allowlist: Vec<String>,
    pub agents: Option<Vec<AgentKind>>,
    #[serde(skip)]
    protection: Gitignore,
    #[serde(skip)]
    noise: Vec<(String, Gitignore)>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tokenizer: Tokenizer::default(),
            review_threshold: 40,
            safe_threshold: 70,
            protected_patterns: Vec::new(),
            noise_patterns: Vec::new(),
            dependency_allowlist: Vec::new(),
            drift_allowlist: Vec::new(),
            agents: None,
            protection: Gitignore::empty(),
            noise: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(".ctxcleanrc.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let mut config: Self =
            serde_json::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;
        if !(40..=100).contains(&config.review_threshold)
            || !(70..=100).contains(&config.safe_threshold)
            || config.review_threshold >= config.safe_threshold
        {
            bail!(
                "{}: require 40 <= review_threshold < safe_threshold <= 100 and safe_threshold >= 70",
                path.display()
            );
        }
        let mut builder = GitignoreBuilder::new(root);
        for pattern in &config.protected_patterns {
            if pattern.trim().is_empty() || pattern.starts_with('!') {
                bail!(
                    "{}: protected_patterns must be nonempty additive patterns (no ! negation)",
                    path.display()
                );
            }
            builder.add_line(None, pattern).with_context(|| {
                format!("{}: invalid protection pattern {pattern:?}", path.display())
            })?;
        }
        config.protection = builder.build()?;
        for pattern in &config.noise_patterns {
            if pattern.trim().is_empty()
                || pattern.starts_with(['!', '#'])
                || pattern.contains(['\n', '\r'])
            {
                bail!(
                    "{}: noise_patterns must be nonempty single-line additive patterns (no ! negation or # comments)",
                    path.display()
                );
            }
            let mut builder = GitignoreBuilder::new(root);
            builder.add_line(None, pattern).with_context(|| {
                format!("{}: invalid noise pattern {pattern:?}", path.display())
            })?;
            config.noise.push((pattern.clone(), builder.build()?));
        }
        Ok(config)
    }

    pub fn protects(&self, path: &str) -> bool {
        path == ".ctxcleanrc.json"
            || self
                .protection
                .matched_path_or_any_parents(path, false)
                .is_ignore()
    }

    pub fn noise_pattern(&self, path: &str) -> Option<&str> {
        self.noise.iter().find_map(|(pattern, matcher)| {
            matcher
                .matched_path_or_any_parents(path, false)
                .is_ignore()
                .then_some(pattern.as_str())
        })
    }

    pub fn tier(&self, score: u8) -> Tier {
        if score >= self.safe_threshold {
            Tier::Safe
        } else if score >= self.review_threshold {
            Tier::Review
        } else {
            Tier::Healthy
        }
    }
}
