//! Finds and reads pytest configuration the same way pytest does.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::text::shlex_split;

/// Config file names in pytest's precedence order.
const CONFIG_NAMES: &[&str] =
    &["pytest.toml", ".pytest.toml", "pytest.ini", ".pytest.ini", "pyproject.toml", "tox.ini", "setup.cfg"];

#[derive(Debug, Clone)]
pub struct Config {
    pub rootdir: PathBuf,
    pub inifile: Option<PathBuf>,
    pub testpaths: Vec<String>,
    pub python_files: Vec<String>,
    pub python_classes: Vec<String>,
    pub python_functions: Vec<String>,
    pub norecursedirs: Vec<String>,
    pub addopts: Vec<String>,
    pub pythonpath: Vec<PathBuf>,
}

/// A raw config value: INI files only have strings, TOML may have lists.
#[derive(Debug, Clone)]
enum Value {
    Str(String),
    List(Vec<String>),
}

impl Value {
    /// pytest's `args` type: a list, or a shell-split string.
    fn args(&self) -> Vec<String> {
        match self {
            Value::Str(s) => shlex_split(s),
            Value::List(l) => l.clone(),
        }
    }
}

type Section = HashMap<String, Value>;

impl Config {
    /// Locates config from the CLI paths (or the invocation dir), like `pytest` would.
    pub fn load(invocation: &Path, args: &[PathBuf], rootdir: Option<&Path>) -> Config {
        let dirs: Vec<PathBuf> = if args.is_empty() {
            vec![invocation.to_path_buf()]
        } else {
            args.iter().map(|a| absolute(invocation, a)).collect()
        };

        let (found_root, inifile, section) = match locate(&dirs) {
            Some((root, file, section)) => (Some(root), Some(file), section),
            None => (None, None, Section::new()),
        };

        let rootdir = match rootdir {
            Some(r) => absolute(invocation, r),
            None => found_root.unwrap_or_else(|| guess_rootdir(invocation, &dirs)),
        };

        let get = |key: &str, default: &[&str]| -> Vec<String> {
            section.get(key).map(Value::args).unwrap_or_else(|| default.iter().map(|s| s.to_string()).collect())
        };

        let pythonpath = get("pythonpath", &[]).into_iter().map(|p| absolute(&rootdir, Path::new(&p))).collect();

        Config {
            testpaths: get("testpaths", &[]),
            python_files: get("python_files", &["test_*.py", "*_test.py"]),
            python_classes: get("python_classes", &["Test"]),
            python_functions: get("python_functions", &["test"]),
            norecursedirs: get(
                "norecursedirs",
                &["*.egg", ".*", "_darcs", "build", "CVS", "dist", "node_modules", "venv", "{arch}"],
            ),
            addopts: get("addopts", &[]),
            pythonpath,
            inifile,
            rootdir,
        }
    }
}

/// `[tool.pyox] addopts` from the closest pyproject.toml that has a `[tool.pyox]` table.
pub fn pyox_addopts(start: &Path) -> Vec<String> {
    for dir in start.ancestors() {
        let Ok(text) = fs::read_to_string(dir.join("pyproject.toml")) else { continue };
        let Ok(doc) = toml::from_str::<toml::Table>(&text) else { continue };
        let Some(table) = doc.get("tool").and_then(|t| t.get("pyox")) else { continue };
        return match table.get("addopts") {
            Some(toml::Value::String(s)) => shlex_split(s),
            Some(toml::Value::Array(items)) => items.iter().map(toml_scalar).collect(),
            _ => Vec::new(),
        };
    }
    Vec::new()
}

pub fn absolute(base: &Path, p: &Path) -> PathBuf {
    let joined = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
    normalize(&joined)
}

/// Lexical normalization: drops `.` and folds `..` without touching the filesystem.
pub fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn locate(dirs: &[PathBuf]) -> Option<(PathBuf, PathBuf, Section)> {
    let mut first_pyproject: Option<PathBuf> = None;
    for dir in dirs {
        for base in dir.ancestors() {
            for name in CONFIG_NAMES {
                let path = base.join(name);
                if !path.is_file() {
                    continue;
                }
                if *name == "pyproject.toml" && first_pyproject.is_none() {
                    first_pyproject = Some(path.clone());
                }
                if let Some(section) = load_file(&path) {
                    return Some((base.to_path_buf(), path, section));
                }
            }
        }
    }
    // A pyproject.toml without a pytest table still marks the rootdir.
    first_pyproject.map(|p| (p.parent().unwrap().to_path_buf(), p, Section::new()))
}

fn guess_rootdir(invocation: &Path, dirs: &[PathBuf]) -> PathBuf {
    let ancestor = common_ancestor(dirs).unwrap_or_else(|| invocation.to_path_buf());
    for dir in ancestor.ancestors() {
        if dir.join("setup.py").is_file() {
            return dir.to_path_buf();
        }
    }
    let both = [invocation.to_path_buf(), ancestor.clone()];
    match common_ancestor(&both) {
        Some(root) if root.parent().is_some() => root,
        _ => ancestor,
    }
}

fn common_ancestor(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut iter = paths.iter().map(|p| if p.is_file() { p.parent().unwrap_or(p) } else { p.as_path() });
    let mut common = iter.next()?.to_path_buf();
    for p in iter {
        while !p.starts_with(&common) {
            if !common.pop() {
                return None;
            }
        }
    }
    Some(common)
}

fn load_file(path: &Path) -> Option<Section> {
    let text = fs::read_to_string(path).ok()?;
    let name = path.file_name()?.to_str()?;
    match name {
        "pytest.toml" | ".pytest.toml" => {
            let doc: toml::Table = toml::from_str(&text).ok()?;
            // These files are the config even when empty.
            Some(doc.get("pytest").and_then(toml::Value::as_table).map(from_toml).unwrap_or_default())
        }
        "pyproject.toml" => {
            let doc: toml::Table = toml::from_str(&text).ok()?;
            let tool = doc.get("tool")?.get("pytest")?.as_table()?;
            if let Some(ini) = tool.get("ini_options").and_then(toml::Value::as_table) {
                return Some(from_toml(ini));
            }
            let native: toml::Table =
                tool.iter().filter(|(k, _)| *k != "ini_options").map(|(k, v)| (k.clone(), v.clone())).collect();
            if native.is_empty() { None } else { Some(from_toml(&native)) }
        }
        "pytest.ini" | ".pytest.ini" => {
            // pytest.ini wins even without a [pytest] section.
            Some(parse_ini(&text).remove("pytest").unwrap_or_default())
        }
        "tox.ini" => parse_ini(&text).remove("pytest"),
        "setup.cfg" => parse_ini(&text).remove("tool:pytest"),
        _ => None,
    }
}

fn from_toml(table: &toml::Table) -> Section {
    table
        .iter()
        .map(|(k, v)| {
            let value = match v {
                toml::Value::Array(items) => Value::List(items.iter().map(toml_scalar).collect()),
                other => Value::Str(toml_scalar(other)),
            };
            (k.clone(), value)
        })
        .collect()
}

fn toml_scalar(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        toml::Value::Boolean(b) => if *b { "True" } else { "False" }.to_string(),
        other => other.to_string(),
    }
}

/// Minimal iniconfig-compatible parser: sections, `key = value`, indented continuations.
fn parse_ini(text: &str) -> HashMap<String, Section> {
    let mut sections: HashMap<String, Section> = HashMap::new();
    let mut current: Option<String> = None;
    let mut last_key: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let indented = line.len() != trimmed.len();

        if indented {
            if let (Some(sec), Some(key)) = (&current, &last_key)
                && let Some(Value::Str(v)) = sections.get_mut(sec).and_then(|s| s.get_mut(key))
            {
                if !v.is_empty() {
                    v.push('\n');
                }
                v.push_str(trimmed);
            }
            continue;
        }

        if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = Some(name.trim().to_string());
            sections.entry(name.trim().to_string()).or_default();
            last_key = None;
            continue;
        }

        let Some(sec) = &current else { continue };
        let split = trimmed.find(['=', ':']);
        let (key, value) = match split {
            Some(i) => (trimmed[..i].trim(), trimmed[i + 1..].trim()),
            None => (trimmed, ""),
        };
        sections.get_mut(sec).unwrap().insert(key.to_string(), Value::Str(value.to_string()));
        last_key = Some(key.to_string());
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn pyox_addopts_from_closest_pyproject() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "pyproject.toml", "[tool.pyox]\naddopts = [\"--timeout\", \"30\"]\n");
        write(tmp.path(), "pkg/pyproject.toml", "[project]\nname = \"x\"\n");
        write(tmp.path(), "other/pyproject.toml", "[tool.pyox]\naddopts = \"-n 2 --reruns 1\"\n");
        assert_eq!(pyox_addopts(&tmp.path().join("pkg")), vec!["--timeout", "30"]);
        assert_eq!(pyox_addopts(&tmp.path().join("other")), vec!["-n", "2", "--reruns", "1"]);
    }

    #[test]
    fn ini_continuation_lines() {
        let ini = parse_ini("[pytest]\naddopts = -ra\n    -q\ntestpaths =\n    tests\n    integration\n");
        let s = &ini["pytest"];
        assert_eq!(s["addopts"].args(), vec!["-ra", "-q"]);
        assert_eq!(s["testpaths"].args(), vec!["tests", "integration"]);
    }

    #[test]
    fn pyproject_ini_options() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "pyproject.toml",
            "[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\npython_files = \"check_*.py\"\n",
        );
        write(tmp.path(), "tests/x.py", "");
        let cfg = Config::load(&tmp.path().join("tests"), &[], None);
        assert_eq!(cfg.rootdir, tmp.path());
        assert_eq!(cfg.testpaths, vec!["tests"]);
        assert_eq!(cfg.python_files, vec!["check_*.py"]);
    }

    #[test]
    fn native_toml_mode() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "pyproject.toml", "[tool.pytest]\naddopts = [\"-ra\"]\n");
        let cfg = Config::load(tmp.path(), &[], None);
        assert_eq!(cfg.addopts, vec!["-ra"]);
    }

    #[test]
    fn pytest_ini_beats_pyproject() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "pyproject.toml", "[tool.pytest.ini_options]\naddopts = \"-x\"\n");
        write(tmp.path(), "pytest.ini", "[pytest]\naddopts = -q\n");
        let cfg = Config::load(tmp.path(), &[], None);
        assert_eq!(cfg.inifile.unwrap().file_name().unwrap(), "pytest.ini");
        assert_eq!(cfg.addopts, vec!["-q"]);
    }

    #[test]
    fn setup_cfg_needs_tool_section() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "setup.cfg", "[metadata]\nname = x\n");
        let cfg = Config::load(tmp.path(), &[], None);
        assert!(cfg.inifile.is_none());
        assert_eq!(cfg.python_classes, vec!["Test"]);
    }
}
