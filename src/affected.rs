//! Which test files can a set of changed files influence? Answered with a static import graph.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use rayon::prelude::*;

use crate::collect::{self, Import};
use crate::config::Config;
use crate::discover::{self, TestFile};

/// Changing any of these can change how every test behaves.
const GLOBAL_FILES: &[&str] = &[
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "tox.ini",
    "pytest.ini",
    ".pytest.ini",
    "pytest.toml",
    ".pytest.toml",
    "requirements.txt",
    "uv.lock",
    "poetry.lock",
    "Pipfile.lock",
];

pub struct Selection {
    pub tests: HashSet<PathBuf>,
    pub changed: usize,
    /// Set when a global file changed, so everything must run.
    pub everything: bool,
}

pub struct Graph {
    files: Vec<PathBuf>,
    sources: Vec<String>,
    /// Reverse edges: file index -> files that import it.
    importers: Vec<Vec<usize>>,
}

impl Graph {
    pub fn build(cfg: &Config) -> Graph {
        let files = discover::python_sources(cfg, &cfg.rootdir);
        let parsed: Vec<(String, Vec<Import>)> = files
            .par_iter()
            .map(|path| {
                let src = fs::read_to_string(path).unwrap_or_default();
                let imports = collect::module(&src, None).imports;
                (src, imports)
            })
            .collect();

        let index: HashMap<&Path, usize> = files.iter().enumerate().map(|(i, p)| (p.as_path(), i)).collect();
        let modules = ModuleIndex::new(cfg, &files);

        let mut importers = vec![Vec::new(); files.len()];
        for (i, (_, imports)) in parsed.iter().enumerate() {
            let mut deps: HashSet<usize> = HashSet::new();
            for imp in imports {
                for target in modules.resolve(&files[i], imp) {
                    if let Some(&j) = index.get(target.as_path()) {
                        deps.insert(j);
                    }
                }
            }
            // conftest.py and package __init__.py files run before a module does.
            for dir in files[i].ancestors().skip(1) {
                if !dir.starts_with(&cfg.rootdir) {
                    break;
                }
                for name in ["conftest.py", "__init__.py"] {
                    if let Some(&j) = index.get(dir.join(name).as_path()) {
                        deps.insert(j);
                    }
                }
            }
            deps.remove(&i);
            for j in deps {
                importers[j].push(i);
            }
        }

        let sources = parsed.into_iter().map(|(src, _)| src).collect();
        Graph { files, sources, importers }
    }

    /// Test files that transitively depend on any changed file.
    pub fn select(&self, cfg: &Config, changed: &[PathBuf], tests: &[TestFile]) -> Selection {
        let everything = changed.iter().any(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| GLOBAL_FILES.contains(&n))
                && p.parent() == Some(cfg.rootdir.as_path())
        });

        let index: HashMap<&Path, usize> = self.files.iter().enumerate().map(|(i, p)| (p.as_path(), i)).collect();
        let mut queue: VecDeque<usize> = VecDeque::new();
        for path in changed {
            if let Some(&i) = index.get(path.as_path()) {
                queue.push_back(i);
            } else if path.extension().is_none_or(|e| e != "py") {
                // Data files: anything that mentions the file by name may read it.
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    queue.extend(self.sources.iter().enumerate().filter(|(_, s)| s.contains(name)).map(|(i, _)| i));
                }
            }
        }

        let mut reached: HashSet<usize> = queue.iter().copied().collect();
        while let Some(i) = queue.pop_front() {
            for &j in &self.importers[i] {
                if reached.insert(j) {
                    queue.push_back(j);
                }
            }
        }

        let reached_paths: HashSet<&Path> = reached.iter().map(|&i| self.files[i].as_path()).collect();
        let changed_set: HashSet<&Path> = changed.iter().map(PathBuf::as_path).collect();
        let tests = tests
            .iter()
            .filter(|t| {
                everything || reached_paths.contains(t.path.as_path()) || changed_set.contains(t.path.as_path())
            })
            .map(|t| t.path.clone())
            .collect();
        Selection { tests, changed: changed.len(), everything }
    }
}

/// Maps dotted module names to files, for every place a module could be imported from.
struct ModuleIndex {
    by_name: HashMap<String, Vec<PathBuf>>,
}

impl ModuleIndex {
    fn new(cfg: &Config, files: &[PathBuf]) -> ModuleIndex {
        let mut roots: HashSet<PathBuf> = HashSet::new();
        roots.insert(cfg.rootdir.clone());
        roots.insert(cfg.rootdir.join("src"));
        roots.extend(cfg.pythonpath.iter().cloned());
        // pytest's default "prepend" import mode puts each test file's basedir on sys.path.
        for f in files {
            roots.insert(basedir(f));
        }

        let mut by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for f in files {
            for root in &roots {
                if let Some(name) = module_name(root, f) {
                    by_name.entry(name).or_default().push(f.clone());
                }
            }
        }
        ModuleIndex { by_name }
    }

    fn resolve(&self, from: &Path, imp: &Import) -> Vec<PathBuf> {
        if imp.level > 0 {
            return resolve_relative(from, imp);
        }
        let mut out = Vec::new();
        let mut candidates: Vec<String> = imp.names.iter().map(|n| format!("{}.{n}", imp.module)).collect();
        // Importing a.b.c runs a/__init__.py and a/b/__init__.py too.
        let mut name = imp.module.as_str();
        loop {
            candidates.push(name.to_string());
            match name.rsplit_once('.') {
                Some((parent, _)) => name = parent,
                None => break,
            }
        }
        for c in candidates {
            if let Some(paths) = self.by_name.get(&c) {
                out.extend(paths.iter().cloned());
            }
        }
        out
    }
}

fn resolve_relative(from: &Path, imp: &Import) -> Vec<PathBuf> {
    let mut base = from.parent().unwrap_or(from).to_path_buf();
    for _ in 1..imp.level {
        base.pop();
    }
    let module_dir = imp.module.split('.').filter(|p| !p.is_empty()).fold(base, |acc, part| acc.join(part));

    let mut candidates = vec![module_dir.with_extension("py"), module_dir.join("__init__.py")];
    for n in &imp.names {
        candidates.push(module_dir.join(format!("{n}.py")));
        candidates.push(module_dir.join(n).join("__init__.py"));
    }
    candidates.into_iter().filter(|p| p.is_file()).collect()
}

/// First directory upwards that is not a package.
fn basedir(file: &Path) -> PathBuf {
    let mut dir = file.parent().unwrap_or(file).to_path_buf();
    while dir.join("__init__.py").is_file() {
        if !dir.pop() {
            break;
        }
    }
    dir
}

fn module_name(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    let mut parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let last = parts.pop()?;
    let stem = last.strip_suffix(".py")?;
    if stem != "__init__" {
        parts.push(stem.to_string());
    }
    if parts.is_empty() || parts.iter().any(|p| p.contains(['.', '-', ' '])) {
        return None;
    }
    Some(parts.join("."))
}

/// Files changed relative to `base`, including untracked ones. Absolute paths.
pub fn git_changes(dir: &Path, base: &str) -> Result<Vec<PathBuf>> {
    let top = git(dir, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(top.trim());
    let mut paths: Vec<PathBuf> = Vec::new();
    let diff = git(&top, &["diff", "--name-only", "--no-renames", base, "--"])?;
    let untracked = git(&top, &["ls-files", "--others", "--exclude-standard", "--full-name"])?;
    for line in diff.lines().chain(untracked.lines()) {
        if !line.is_empty() {
            paths.push(top.join(line));
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().context("could not run git")?;
    if !out.status.success() {
        bail!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Config) {
        let tmp = tempfile::tempdir().unwrap();
        for (name, body) in files {
            let p = tmp.path().join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        let cfg = Config::load(tmp.path(), &[], None);
        (tmp, cfg)
    }

    fn selected(files: &[(&str, &str)], changed: &[&str]) -> Vec<String> {
        let (tmp, cfg) = project(files);
        let tests = discover::discover(&cfg, tmp.path(), &[], &[]);
        let graph = Graph::build(&cfg);
        let changed: Vec<PathBuf> = changed.iter().map(|c| tmp.path().join(c)).collect();
        let sel = graph.select(&cfg, &changed, &tests);
        let mut out: Vec<String> =
            tests.iter().filter(|t| sel.tests.contains(&t.path)).map(|t| t.rel.clone()).collect();
        out.sort();
        out
    }

    const APP: &[(&str, &str)] = &[
        ("pyproject.toml", "[project]\nname='app'\n"),
        ("src/app/__init__.py", ""),
        ("src/app/models.py", "X = 1\n"),
        ("src/app/api.py", "from .models import X\n"),
        ("src/app/util.py", "import json\n"),
        ("tests/test_api.py", "from app.api import X\ndef test_a(): pass\n"),
        ("tests/test_util.py", "from app import util\ndef test_u(): pass\n"),
        ("tests/test_data.py", "def test_d():\n    open('fixture.json')\n"),
        ("tests/fixture.json", "{}"),
    ];

    #[test]
    fn follows_imports_transitively() {
        assert_eq!(selected(APP, &["src/app/models.py"]), vec!["tests/test_api.py"]);
        assert_eq!(selected(APP, &["src/app/util.py"]), vec!["tests/test_util.py"]);
    }

    #[test]
    fn package_init_affects_all_importers() {
        assert_eq!(selected(APP, &["src/app/__init__.py"]), vec!["tests/test_api.py", "tests/test_util.py"]);
    }

    #[test]
    fn data_files_by_name() {
        assert_eq!(selected(APP, &["tests/fixture.json"]), vec!["tests/test_data.py"]);
    }

    #[test]
    fn config_changes_select_everything() {
        assert_eq!(selected(APP, &["pyproject.toml"]).len(), 3);
    }

    #[test]
    fn conftest_affects_its_directory() {
        let mut files = APP.to_vec();
        files.push(("tests/conftest.py", "import pytest\n"));
        assert_eq!(selected(&files, &["tests/conftest.py"]).len(), 3);
    }
}
