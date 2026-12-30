use crate::config::user_home;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub root: PathBuf,
}

#[derive(Debug, Default)]
pub struct SkillsReport {
    pub loaded: Vec<SkillInfo>,
    pub broken: Vec<PathBuf>, // skill dirs with no SKILL.md -- present but not loaded
}

pub fn default_roots() -> Vec<PathBuf> {
    let home = user_home();
    vec![
        home.join(".config/opencode/skills"),
        home.join(".agents/skills"),
        home.join(".claude/skills"),
        PathBuf::from(".opencode/skills"),
    ]
}

/// Parse `name:` / `description:` from SKILL.md frontmatter (first 40 lines).
/// shortcut: proper YAML (quoted/multiline values) falls back to the dir name.
pub fn parse_frontmatter(text: &str) -> (Option<String>, Option<String>) {
    let (mut name, mut desc) = (None, None);
    for line in text.lines().take(40) {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("name:") {
            name = Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
        } else if let Some(v) = t.strip_prefix("description:") {
            desc = Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
        }
        if name.is_some() && desc.is_some() {
            break;
        }
    }
    (name, desc)
}

pub fn scan(roots: &[PathBuf]) -> SkillsReport {
    let mut report = SkillsReport::default();
    let mut seen: HashSet<String> = HashSet::new(); // first root wins on duplicate name
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let skill_md = dir.join("SKILL.md");
            if !skill_md.exists() {
                report.broken.push(dir);
                continue;
            }
            let text = std::fs::read_to_string(&skill_md).unwrap_or_default();
            let (name, desc) = parse_frontmatter(&text);
            let fallback = dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = name.filter(|n| !n.is_empty()).unwrap_or(fallback);
            if !seen.insert(name.to_lowercase()) {
                continue;
            }
            report.loaded.push(SkillInfo {
                name,
                description: desc.unwrap_or_default(),
                root: root.clone(),
            });
        }
    }
    report.loaded.sort_by(|a, b| a.name.cmp(&b.name));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_name_and_description() {
        let (n, d) = parse_frontmatter("---\nname: ponytail\ndescription: Lazy dev mode\n---\n");
        assert_eq!(n.as_deref(), Some("ponytail"));
        assert_eq!(d.as_deref(), Some("Lazy dev mode"));
    }

    #[test]
    fn scan_counts_only_dirs_with_skill_md() {
        let base = std::env::temp_dir().join("win-analytics-test-skills");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("good")).unwrap();
        std::fs::create_dir_all(base.join("broken")).unwrap();
        std::fs::write(
            base.join("good/SKILL.md"),
            "---\nname: good\ndescription: works\n---\n",
        )
        .unwrap();
        let r = scan(std::slice::from_ref(&base));
        assert_eq!(r.loaded.len(), 1);
        assert_eq!(r.loaded[0].name, "good");
        assert_eq!(r.broken.len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
