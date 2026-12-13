//! Walks the filesystem the way pytest does and statically collects test files.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::collect::{self, Item, Patterns};
use crate::config::{Config, absolute};
use crate::text::fnmatch;

#[derive(Debug, Clone)]
pub struct TestFile {
    pub path: PathBuf,
    /// Path relative to the rootdir with `/` separators, the first part of a node id.
    pub rel: String,
    pub items: Vec<Item>,
    /// pytest may find more tests here than `items` (see `collect::Module::dynamic`).
    pub dynamic: bool,
    /// Explicit `file.py::Class::test` selections from the command line.
    pub selectors: Option<Vec<String>>,
}

impl TestFile {
    pub fn selected_items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| match &self.selectors {
            None => true,
            Some(sels) => sels
                .iter()
                .any(|s| i.name == *s || i.name.starts_with(&format!("{s}::")) || i.name.starts_with(&format!("{s}["))),
        })
    }
}

/// Resolves CLI args (or `testpaths`) to the list of test files, parsed in parallel.
pub fn discover(cfg: &Config, invocation: &Path, args: &[String], ignore: &[PathBuf]) -> Vec<TestFile> {
    let mut wanted: Vec<(PathBuf, Option<String>)> = Vec::new();
    if args.is_empty() {
        if invocation == cfg.rootdir && !cfg.testpaths.is_empty() {
            for tp in &cfg.testpaths {
                for path in expand_glob(&cfg.rootdir, tp) {
                    wanted.push((path, None));
                }
            }
        }
        if wanted.is_empty() {
            wanted.push((invocation.to_path_buf(), None));
        }
    } else {
        for arg in args {
            let (path, sel) = match arg.split_once("::") {
                Some((p, s)) => (p, Some(s.to_string())),
                None => (arg.as_str(), None),
            };
            wanted.push((absolute(invocation, Path::new(path)), sel));
        }
    }

    let walker = Walk { cfg, ignore };
    let mut files: Vec<(PathBuf, Option<Vec<String>>)> = Vec::new();
    let mut index: HashMap<PathBuf, usize> = HashMap::new();
    let mut add = |path: PathBuf, sel: Option<String>| match index.get(&path) {
        // A whole-file request wins over node id selections.
        Some(&i) => match (&mut files[i].1, sel) {
            (Some(sels), Some(s)) => sels.push(s),
            (slot, None) => *slot = None,
            (None, Some(_)) => {}
        },
        None => {
            index.insert(path.clone(), files.len());
            files.push((path, sel.map(|s| vec![s])));
        }
    };
    for (path, sel) in wanted {
        if path.is_dir() {
            let mut found = Vec::new();
            walker.dir(&path, &mut found);
            for f in found {
                add(f, None);
            }
        } else if path.is_file() {
            // Explicit files are collected even when they don't match python_files.
            add(path, sel);
        }
    }

    let patterns = Patterns::from(cfg);
    files
        .into_par_iter()
        .map(|(path, selectors)| {
            let src = fs::read_to_string(&path).unwrap_or_default();
            let module = collect::module(&src, Some(&patterns));
            TestFile {
                rel: rel_path(&cfg.rootdir, &path),
                path,
                items: module.items,
                dynamic: module.dynamic,
                selectors,
            }
        })
        .collect()
}

struct Walk<'a> {
    cfg: &'a Config,
    ignore: &'a [PathBuf],
}

impl Walk<'_> {
    fn dir(&self, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(read) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|e| e.file_name());

        let (ignored, ignored_globs) = conftest_ignores(dir);

        for entry in entries {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if self.ignore.contains(&path) || ignored.contains(&path) {
                continue;
            }
            if ignored_globs.iter().any(|g| fnmatch(g, &path.to_string_lossy())) {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let is_dir = kind.is_dir() || (kind.is_symlink() && path.is_dir());
            if is_dir {
                if name == "__pycache__" || is_venv(&path) || self.norecurse(&path, &name) {
                    continue;
                }
                self.dir(&path, out);
            } else if name.ends_with(".py") && self.is_test_file(&path, &name) {
                out.push(path);
            }
        }
    }

    fn norecurse(&self, path: &Path, name: &str) -> bool {
        self.cfg.norecursedirs.iter().any(|pat| fnmatch_ex(pat, path, name))
    }

    fn is_test_file(&self, path: &Path, name: &str) -> bool {
        self.cfg.python_files.iter().any(|pat| fnmatch_ex(pat, path, name))
    }
}

/// pytest's `fnmatch_ex`: patterns without a separator match the basename only.
fn fnmatch_ex(pattern: &str, path: &Path, name: &str) -> bool {
    if !pattern.contains('/') {
        return fnmatch(pattern, name);
    }
    let full = path.to_string_lossy();
    if Path::new(pattern).is_absolute() { fnmatch(pattern, &full) } else { fnmatch(&format!("*/{pattern}"), &full) }
}

fn conftest_ignores(dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let conftest = dir.join("conftest.py");
    let Ok(src) = fs::read_to_string(&conftest) else { return Default::default() };
    if !src.contains("collect_ignore") {
        return Default::default();
    }
    let m = collect::module(&src, None);
    let paths = m.collect_ignore.iter().map(|p| absolute(dir, Path::new(p))).collect();
    let globs =
        m.collect_ignore_glob.iter().map(|g| absolute(dir, Path::new(g)).to_string_lossy().into_owned()).collect();
    (paths, globs)
}

pub fn is_venv(path: &Path) -> bool {
    path.join("pyvenv.cfg").is_file() || path.join("conda-meta").join("history").is_file()
}

pub fn rel_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

fn expand_glob(root: &Path, pattern: &str) -> Vec<PathBuf> {
    if !crate::text::has_glob(pattern) {
        return vec![absolute(root, Path::new(pattern))];
    }
    // testpaths globs are rare; support a single wildcard level per component.
    let mut current = vec![root.to_path_buf()];
    for part in Path::new(pattern).components() {
        let part = part.as_os_str().to_string_lossy();
        let mut next = Vec::new();
        for base in &current {
            if crate::text::has_glob(&part) {
                if let Ok(read) = fs::read_dir(base) {
                    let mut names: Vec<_> = read.flatten().map(|e| e.path()).collect();
                    names.sort();
                    next.extend(
                        names
                            .into_iter()
                            .filter(|p| p.file_name().map(|n| fnmatch(&part, &n.to_string_lossy())).unwrap_or(false)),
                    );
                }
            } else {
                next.push(base.join(part.as_ref()));
            }
        }
        current = next;
    }
    current.into_iter().filter(|p| p.exists()).collect()
}

/// Every Python file under `root` that pytest would not skip, for the import graph.
pub fn python_sources(cfg: &Config, root: &Path) -> Vec<PathBuf> {
    fn walk(cfg: &Config, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(read) = fs::read_dir(dir) else { return };
        for entry in read.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                let skip = name == "__pycache__"
                    || name == ".git"
                    || is_venv(&path)
                    || (name != "src" && cfg.norecursedirs.iter().any(|p| fnmatch_ex(p, &path, &name)));
                if !skip {
                    walk(cfg, &path, out);
                }
            } else if name.ends_with(".py") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(cfg, root, &mut out);
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (name, body) in files {
            let p = tmp.path().join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        tmp
    }

    #[test]
    fn walks_like_pytest() {
        let tmp = tree(&[
            ("pytest.ini", "[pytest]\n"),
            ("tests/test_b.py", "def test_x(): pass\n"),
            ("tests/test_a.py", "def test_y(): pass\n"),
            ("tests/helper.py", "def test_no(): pass\n"),
            ("tests/sub/thing_test.py", "def test_z(): pass\n"),
            ("build/test_built.py", "def test_no(): pass\n"),
            (".hidden/test_h.py", "def test_no(): pass\n"),
            ("venv2/pyvenv.cfg", ""),
            ("venv2/test_v.py", "def test_no(): pass\n"),
            ("tests/skipme/test_s.py", "def test_no(): pass\n"),
            ("tests/conftest.py", "collect_ignore = ['skipme']\n"),
        ]);
        let cfg = Config::load(tmp.path(), &[], None);
        let files = discover(&cfg, tmp.path(), &[], &[]);
        let rels: Vec<&str> = files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, vec!["tests/sub/thing_test.py", "tests/test_a.py", "tests/test_b.py"]);
    }

    #[test]
    fn explicit_node_ids() {
        let tmp = tree(&[("test_m.py", "def test_a(): pass\ndef test_b(): pass\n")]);
        let cfg = Config::load(tmp.path(), &[], None);
        let files = discover(&cfg, tmp.path(), &["test_m.py::test_b".into()], &[]);
        let ids: Vec<String> = files[0].selected_items().map(|i| format!("{}::{}", files[0].rel, i.name)).collect();
        assert_eq!(ids, vec!["test_m.py::test_b"]);
    }

    #[test]
    fn testpaths_used_from_rootdir() {
        let tmp = tree(&[
            ("pyproject.toml", "[tool.pytest.ini_options]\ntestpaths = [\"unit\"]\n"),
            ("unit/test_u.py", "def test_u(): pass\n"),
            ("other/test_o.py", "def test_o(): pass\n"),
        ]);
        let cfg = Config::load(tmp.path(), &[], None);
        let files = discover(&cfg, tmp.path(), &[], &[]);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel, "unit/test_u.py");
    }
}
