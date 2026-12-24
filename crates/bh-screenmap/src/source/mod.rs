mod lex;
mod parse;

use crate::{Accumulator, ScreenMap};
use parse::{Facts, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

const EXTENSIONS: [&str; 4] = ["ts", "tsx", "js", "jsx"];
const SKIPPED_ANYWHERE: [&str; 3] = ["node_modules", "__tests__", "__mocks__"];
const SKIPPED_AT_ROOT: [&str; 6] = ["android", "ios", "build", "dist", "coverage", "vendor"];
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_HOPS: u8 = 16;

struct Project {
    files: BTreeMap<PathBuf, Facts>,
    aliases: Vec<(String, PathBuf)>,
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn is_source(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e))
        && !name.contains(".test.")
        && !name.contains(".spec.")
}

fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Facts>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            let skipped = name.starts_with('.')
                || SKIPPED_ANYWHERE.contains(&name.as_str())
                || (dir == root && SKIPPED_AT_ROOT.contains(&name.as_str()));
            if !skipped {
                walk(root, &path, files);
            }
        } else if kind.is_file()
            && files.len() < MAX_FILES
            && is_source(&path)
            && entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE_BYTES)
        {
            if let Ok(source) = std::fs::read_to_string(&path) {
                files.insert(path, parse::parse(&lex::lex(&source)));
            }
        }
    }
}

fn read_aliases(root: &Path) -> Vec<(String, PathBuf)> {
    use lex::Token;
    let Ok(raw) = std::fs::read_to_string(root.join("tsconfig.json")) else { return Vec::new() };
    let tokens = lex::lex(&raw);
    let after = |key: &str| {
        tokens
            .iter()
            .position(|t| matches!(t, Token::Text(k) if k == key))
            .map(|at| at + 2)
    };
    let base = match after("baseUrl").and_then(|at| tokens.get(at)) {
        Some(Token::Text(base)) => root.join(base),
        _ => root.to_path_buf(),
    };
    let Some(open) = after("paths") else { return Vec::new() };
    let mut aliases = Vec::new();
    let mut pattern: Option<&str> = None;
    let mut inside = false;
    for token in tokens.iter().skip(open + 1) {
        match token {
            Token::Punct('}') => break,
            Token::Punct('[') => inside = true,
            Token::Punct(']') => (inside, pattern) = (false, None),
            Token::Text(text) if !inside => pattern = Some(text),
            Token::Text(target) => {
                if let Some(pattern) = pattern.take() {
                    aliases.push((pattern.to_string(), base.join(target)));
                }
            }
            _ => {}
        }
    }
    aliases
}

impl Project {
    fn file_at(&self, base: &Path) -> Option<PathBuf> {
        let base = normalize(base);
        let with = |suffix: &str| {
            let mut path = base.clone().into_os_string();
            path.push(suffix);
            PathBuf::from(path)
        };
        std::iter::once(base.clone())
            .chain(EXTENSIONS.iter().map(|e| with(&format!(".{e}"))))
            .chain(EXTENSIONS.iter().map(|e| base.join(format!("index.{e}"))))
            .find(|candidate| self.files.contains_key(candidate))
    }

    fn module(&self, from: &Path, specifier: &str) -> Option<PathBuf> {
        if specifier.starts_with('.') {
            return self.file_at(&from.parent()?.join(specifier));
        }
        self.aliases.iter().find_map(|(pattern, target)| match pattern.strip_suffix('*') {
            Some(prefix) => {
                let rest = specifier.strip_prefix(prefix)?;
                self.file_at(Path::new(&target.to_str()?.replace('*', rest)))
            }
            None => (pattern == specifier).then(|| self.file_at(target))?,
        })
    }

    fn binding(&self, file: &Path, local: &str, hops: u8) -> Option<(PathBuf, String)> {
        self.binding_in(file, local, hops, &mut HashSet::new())
    }

    fn binding_in(
        &self,
        file: &Path,
        local: &str,
        hops: u8,
        seen: &mut HashSet<(PathBuf, String)>,
    ) -> Option<(PathBuf, String)> {
        match self.files.get(file)?.imports.get(local) {
            Some((specifier, imported)) => self.export(&self.module(file, specifier)?, imported, hops + 1, seen),
            None => Some((file.to_path_buf(), local.to_string())),
        }
    }

    fn export(
        &self,
        file: &Path,
        name: &str,
        hops: u8,
        seen: &mut HashSet<(PathBuf, String)>,
    ) -> Option<(PathBuf, String)> {
        if hops > MAX_HOPS || !seen.insert((file.to_path_buf(), name.to_string())) {
            return None;
        }
        let facts = self.files.get(file)?;
        if let Some((specifier, original)) = facts.reexports.get(name) {
            return self.export(&self.module(file, specifier)?, original, hops + 1, seen);
        }
        if let Some(local) = facts.exports.get(name) {
            return self.binding_in(file, local, hops + 1, seen);
        }
        let here = Some((file.to_path_buf(), name.to_string()));
        if name == "default" || facts.declared.contains(name) || facts.stars.is_empty() {
            return here;
        }
        facts.stars.iter().find_map(|specifier| {
            let target = self.module(file, specifier)?;
            let found = self.export(&target, name, hops + 1, seen)?;
            self.files.get(&found.0)?.declared.contains(&found.1).then_some(found)
        })
    }

    fn resolve(&self, file: &Path, value: &Value) -> Option<String> {
        let text = match value {
            Value::Literal(text) => text.clone(),
            Value::Reference(path) => {
                let (owner, members) = path.split_first()?;
                let (defined, name) = self.binding(file, owner, 0)?;
                let key = std::iter::once(&name).chain(members).cloned().collect::<Vec<_>>().join(".");
                self.files.get(&defined)?.constants.get(&key)?.clone()
            }
        };
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }
}

fn owners<'a>(
    components: &'a HashMap<PathBuf, BTreeSet<String>>,
    root: &Path,
    file: &Path,
) -> Option<&'a BTreeSet<String>> {
    if let Some(screens) = components.get(file) {
        return Some(screens);
    }
    for folder in file.ancestors().skip(1) {
        let mut held = components.iter().filter(|(component, _)| component.parent() == Some(folder));
        if let Some((_, screens)) = held.next() {
            return held.next().is_none().then_some(screens);
        }
        if folder == root {
            break;
        }
    }
    None
}

pub fn read_project(root: &Path) -> Result<ScreenMap, String> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(format!("project must be an absolute folder path: {}", root.display()));
    }
    let root = normalize(root);
    let mut files = BTreeMap::new();
    walk(&root, &root, &mut files);
    let project = Project { aliases: read_aliases(&root), files };

    let mut map = Accumulator::default();
    let mut components: HashMap<PathBuf, BTreeSet<String>> = HashMap::new();
    for (path, facts) in &project.files {
        for declaration in &facts.screens {
            let Some(name) = project.resolve(path, &declaration.name) else { continue };
            let entry = map.screens.entry(name.clone()).or_default();
            if entry.navigator.is_none() {
                entry.navigator = path.file_stem().map(|s| s.to_string_lossy().into_owned());
            }
            let component = declaration.component.as_ref().and_then(|c| project.binding(path, c, 0));
            if let Some((file, _)) = component {
                components.entry(file).or_default().insert(name);
            }
        }
    }
    for (path, facts) in &project.files {
        if facts.calls.is_empty() {
            continue;
        }
        let Some(sources) = owners(&components, &root, path) else { continue };
        for call in &facts.calls {
            let Some(to) = project.resolve(path, call).filter(|to| map.screens.contains_key(to)) else {
                continue;
            };
            for from in sources.iter().filter(|from| **from != to) {
                map.transitions.entry((from.clone(), to.clone())).or_default().declared = true;
            }
        }
    }
    Ok(map.finish(String::new(), 0))
}

#[cfg(test)]
mod tests;
