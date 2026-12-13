//! Reads Python sources with tree-sitter: test items and imports, no interpreter.

use std::cell::RefCell;
use std::collections::HashMap;

use tree_sitter::{Node, Parser, Tree};

use crate::config::Config;
use crate::params::{self, Params};
use crate::text::{fnmatch, has_glob};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Node id suffix after `path::`, e.g. `TestApi::test_get[1]`.
    pub name: String,
    pub line: usize,
    /// False when parametrize ids could not be fully evaluated statically.
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    /// Number of leading dots in a relative import.
    pub level: usize,
    pub module: String,
    pub names: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Module {
    pub items: Vec<Item>,
    pub imports: Vec<Import>,
    /// `collect_ignore` / `collect_ignore_glob` literals, for conftest.py.
    pub collect_ignore: Vec<String>,
    pub collect_ignore_glob: Vec<String>,
    /// The module may add tests while pytest imports it, e.g. pytest-bdd's `scenarios()`.
    pub dynamic: bool,
}

pub struct Patterns<'a> {
    pub classes: &'a [String],
    pub functions: &'a [String],
}

impl<'a> Patterns<'a> {
    pub fn from(cfg: &'a Config) -> Self {
        Patterns { classes: &cfg.python_classes, functions: &cfg.python_functions }
    }
}

thread_local! {
    static PARSER: RefCell<Parser> = RefCell::new({
        let mut p = Parser::new();
        p.set_language(&tree_sitter_python::LANGUAGE.into()).expect("python grammar");
        p
    });
}

fn parse(src: &[u8]) -> Option<Tree> {
    PARSER.with(|p| p.borrow_mut().parse(src, None))
}

/// Parses a module. Items are only collected when `patterns` is given.
pub fn module(src: &str, patterns: Option<&Patterns>) -> Module {
    let bytes = src.as_bytes();
    let Some(tree) = parse(bytes) else { return Module::default() };
    let root = tree.root_node();

    let mut out = Module::default();
    imports(root, bytes, &mut out.imports);

    let defs = definitions(root, bytes);
    for def in &defs {
        if let Def::Assign { name, value } = def {
            let target = match name.as_str() {
                "collect_ignore" => &mut out.collect_ignore,
                "collect_ignore_glob" => &mut out.collect_ignore_glob,
                _ => continue,
            };
            target.extend(string_list(*value, bytes));
        }
    }

    if let Some(patterns) = patterns
        && !has_false_test_attr(&defs, bytes)
    {
        let mut walker = Walker { src: bytes, patterns, module_classes: HashMap::new(), items: Vec::new() };
        for def in &defs {
            if let Def::Class(c) = def {
                walker.module_classes.insert(c.name.clone(), c.clone());
            }
        }
        walker.walk_module(&defs);
        out.items = walker.items;
        out.dynamic = generates_tests(root, bytes, patterns);
    }
    out
}

/// Top-level calls, or test names bound to a call result, can create tests we can't see.
fn generates_tests(root: Node, src: &[u8], patterns: &Patterns) -> bool {
    let mut cursor = root.walk();
    root.named_children(&mut cursor).filter(|n| n.kind() == "expression_statement").any(|stmt| {
        let Some(expr) = stmt.named_child(0) else { return false };
        match expr.kind() {
            "call" => true,
            "assignment" => {
                let left = expr.child_by_field_name("left");
                let right = expr.child_by_field_name("right");
                matches!((left, right), (Some(l), Some(r)) if l.kind() == "identifier"
                    && r.kind() == "call"
                    && matches_name(&text(l, src), patterns.functions))
            }
            _ => false,
        }
    })
}

#[derive(Clone)]
struct Func<'t> {
    name: String,
    line: usize,
    decorators: Vec<Node<'t>>,
}

#[derive(Clone)]
struct Class<'t> {
    name: String,
    decorators: Vec<Node<'t>>,
    bases: Vec<String>,
    body: Vec<Def<'t>>,
}

#[derive(Clone)]
enum Def<'t> {
    Func(Func<'t>),
    Class(Class<'t>),
    Assign { name: String, value: Node<'t> },
}

impl Def<'_> {
    fn name(&self) -> &str {
        match self {
            Def::Func(f) => &f.name,
            Def::Class(c) => &c.name,
            Def::Assign { name, .. } => name,
        }
    }
}

/// Top-level definitions of a block, in `__dict__` order: first position, last value wins.
fn definitions<'t>(block: Node<'t>, src: &[u8]) -> Vec<Def<'t>> {
    let mut raw = Vec::new();
    gather(block, src, &mut raw);

    let mut order: Vec<String> = Vec::new();
    let mut latest: HashMap<String, Def> = HashMap::new();
    for def in raw {
        let name = def.name().to_string();
        if !latest.contains_key(&name) {
            order.push(name.clone());
        }
        latest.insert(name, def);
    }
    order.into_iter().filter_map(|n| latest.remove(&n)).collect()
}

fn gather<'t>(block: Node<'t>, src: &[u8], out: &mut Vec<Def<'t>>) {
    let mut cursor = block.walk();
    for node in block.named_children(&mut cursor) {
        match node.kind() {
            "function_definition" | "class_definition" => out.extend(definition(node, Vec::new(), src)),
            "decorated_definition" => {
                let mut c = node.walk();
                let decorators: Vec<Node> = node.named_children(&mut c).filter(|n| n.kind() == "decorator").collect();
                if let Some(def) = node.child_by_field_name("definition") {
                    out.extend(definition(def, decorators, src));
                }
            }
            "expression_statement" => {
                if let Some(assign) = node.named_child(0).filter(|n| n.kind() == "assignment")
                    && let (Some(left), Some(right)) =
                        (assign.child_by_field_name("left"), assign.child_by_field_name("right"))
                    && left.kind() == "identifier"
                {
                    out.push(Def::Assign { name: text(left, src), value: right });
                }
            }
            // Definitions under if/try/with at the top level still land in the namespace.
            "if_statement" | "try_statement" | "with_statement" | "else_clause" | "elif_clause" | "except_clause"
            | "finally_clause" | "block" => gather(node, src, out),
            _ => {}
        }
    }
}

fn definition<'t>(node: Node<'t>, decorators: Vec<Node<'t>>, src: &[u8]) -> Option<Def<'t>> {
    let name = text(node.child_by_field_name("name")?, src);
    let line = node.start_position().row + 1;
    match node.kind() {
        "function_definition" => Some(Def::Func(Func { name, line, decorators })),
        "class_definition" => {
            let bases = node
                .child_by_field_name("superclasses")
                .map(|args| {
                    let mut c = args.walk();
                    args.named_children(&mut c)
                        .filter(|n| matches!(n.kind(), "identifier" | "attribute"))
                        .map(|n| text(n, src))
                        .collect()
                })
                .unwrap_or_default();
            let body = node.child_by_field_name("body").map(|b| definitions(b, src)).unwrap_or_default();
            Some(Def::Class(Class { name, decorators, bases, body }))
        }
        _ => None,
    }
}

struct Walker<'a, 't> {
    src: &'a [u8],
    patterns: &'a Patterns<'a>,
    module_classes: HashMap<String, Class<'t>>,
    items: Vec<Item>,
}

impl<'t> Walker<'_, 't> {
    fn walk_module(&mut self, defs: &[Def<'t>]) {
        for def in defs {
            match def {
                Def::Func(f) if matches_name(&f.name, self.patterns.functions) => {
                    self.push_function(&f.name, f, &[]);
                }
                Def::Class(c) if matches_name(&c.name, self.patterns.classes) => {
                    self.walk_class(c, &c.name, &[]);
                }
                _ => {}
            }
        }
    }

    fn walk_class(&mut self, class: &Class<'t>, prefix: &str, outer: &[Params]) {
        if has_false_test_attr(&class.body, self.src) {
            return;
        }
        // pytest refuses to collect classes with a constructor.
        if class.body.iter().any(|d| matches!(d, Def::Func(f) if f.name == "__init__" || f.name == "__new__")) {
            return;
        }

        let mut marks = self.parametrize_marks(&class.decorators);
        marks.extend_from_slice(outer);

        // Base classes from this module come first (reverse MRO order).
        let mut groups: Vec<Vec<Def<'t>>> = vec![class.body.clone()];
        let mut seen_bases = Vec::new();
        self.base_bodies(class, &mut groups, &mut seen_bases);

        let mut seen = std::collections::HashSet::new();
        let mut ordered: Vec<Vec<Def<'t>>> = Vec::new();
        for group in groups {
            let fresh: Vec<Def<'t>> = group.into_iter().filter(|d| seen.insert(d.name().to_string())).collect();
            ordered.push(fresh);
        }

        for group in ordered.into_iter().rev() {
            for def in &group {
                match def {
                    Def::Func(f) if matches_name(&f.name, self.patterns.functions) => {
                        self.push_function(&format!("{prefix}::{}", f.name), f, &marks);
                    }
                    Def::Class(c) if matches_name(&c.name, self.patterns.classes) => {
                        self.walk_class(c, &format!("{prefix}::{}", c.name), &marks);
                    }
                    _ => {}
                }
            }
        }
    }

    fn base_bodies(&self, class: &Class<'t>, out: &mut Vec<Vec<Def<'t>>>, seen: &mut Vec<String>) {
        for base in &class.bases {
            if seen.contains(base) {
                continue;
            }
            seen.push(base.clone());
            if let Some(b) = self.module_classes.get(base) {
                out.push(b.body.clone());
                self.base_bodies(b, out, seen);
            }
        }
    }

    fn push_function(&mut self, name: &str, f: &Func<'t>, class_marks: &[Params]) {
        let mut marks = self.parametrize_marks(&f.decorators);
        marks.extend_from_slice(class_marks);
        let (names, exact) = params::expand(name, &marks);
        for n in names {
            self.items.push(Item { name: n, line: f.line, exact });
        }
    }

    /// Parametrize marks closest to the definition first, matching `iter_markers`.
    fn parametrize_marks(&self, decorators: &[Node]) -> Vec<Params> {
        decorators.iter().rev().filter_map(|d| params::parametrize(*d, self.src)).collect()
    }
}

fn has_false_test_attr(defs: &[Def], src: &[u8]) -> bool {
    defs.iter().any(|d| matches!(d, Def::Assign { name, value } if name == "__test__" && text(*value, src) == "False"))
}

/// pytest's `_matches_prefix_or_glob_option`.
pub fn matches_name(name: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| name.starts_with(p.as_str()) || (has_glob(p) && fnmatch(p, name)))
}

fn imports(node: Node, src: &[u8], out: &mut Vec<Import>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "import_statement" => {
                let mut c = child.walk();
                for name in child.named_children(&mut c) {
                    let dotted = match name.kind() {
                        "dotted_name" => Some(name),
                        "aliased_import" => name.child_by_field_name("name"),
                        _ => None,
                    };
                    if let Some(d) = dotted {
                        out.push(Import { level: 0, module: text(d, src), names: Vec::new() });
                    }
                }
            }
            "import_from_statement" => {
                let Some(module) = child.child_by_field_name("module_name") else { continue };
                let (level, module) = match module.kind() {
                    "relative_import" => {
                        let raw = text(module, src);
                        let level = raw.chars().take_while(|&c| c == '.').count();
                        (level, raw[level..].to_string())
                    }
                    _ => (0, text(module, src)),
                };
                let mut names = Vec::new();
                let mut c = child.walk();
                for name in child.children_by_field_name("name", &mut c) {
                    let n = match name.kind() {
                        "aliased_import" => name.child_by_field_name("name").map(|n| text(n, src)),
                        _ => Some(text(name, src)),
                    };
                    names.extend(n);
                }
                out.push(Import { level, module, names });
            }
            // Imports inside functions and blocks count too.
            _ => imports(child, src, out),
        }
    }
}

fn string_list(node: Node, src: &[u8]) -> Vec<String> {
    let mut cursor = node.walk();
    match node.kind() {
        "list" | "tuple" => node.named_children(&mut cursor).filter_map(|n| params::string_value(n, src)).collect(),
        _ => Vec::new(),
    }
}

fn text(node: Node, src: &[u8]) -> String {
    node.utf8_text(src).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(src: &str) -> Vec<String> {
        let classes = vec!["Test".to_string()];
        let functions = vec!["test".to_string()];
        let p = Patterns { classes: &classes, functions: &functions };
        module(src, Some(&p)).items.into_iter().map(|i| i.name).collect()
    }

    #[test]
    fn functions_and_classes() {
        let src = r#"
import pytest

def helper(): pass

def test_a(): pass

async def test_async(): pass

class TestThing:
    def test_one(self): pass
    def not_a_test(self): pass

    class TestNested:
        def test_deep(self): pass

class Helper:
    def test_ignored(self): pass
"#;
        assert_eq!(names(src), vec!["test_a", "test_async", "TestThing::test_one", "TestThing::TestNested::test_deep"]);
    }

    #[test]
    fn skips_constructor_classes_and_dunder_test() {
        let src = "class TestA:\n    def __init__(self): pass\n    def test_x(self): pass\n\nclass TestB:\n    __test__ = False\n    def test_y(self): pass\n";
        assert!(names(src).is_empty());
        assert!(names("__test__ = False\ndef test_x(): pass\n").is_empty());
    }

    #[test]
    fn inherited_methods_come_first() {
        let src = "class Base:\n    def test_base(self): pass\n    def test_over(self): pass\n\nclass TestChild(Base):\n    def test_over(self): pass\n    def test_own(self): pass\n";
        assert_eq!(names(src), vec!["TestChild::test_base", "TestChild::test_over", "TestChild::test_own"]);
    }

    #[test]
    fn redefinition_keeps_first_position() {
        let src = "def test_a(): pass\ndef test_b(): pass\ndef test_a(): pass\n";
        assert_eq!(names(src), vec!["test_a", "test_b"]);
    }

    #[test]
    fn class_parametrize_applies_to_methods() {
        let src = "import pytest\n@pytest.mark.parametrize('x', [1, 2])\nclass TestP:\n    @pytest.mark.parametrize('y', ['a'])\n    def test_m(self, x, y): pass\n";
        assert_eq!(names(src), vec!["TestP::test_m[a-1]", "TestP::test_m[a-2]"]);
    }

    #[test]
    fn runtime_generated_tests() {
        let classes = vec!["Test".to_string()];
        let functions = vec!["test".to_string()];
        let p = Patterns { classes: &classes, functions: &functions };
        let dynamic = |src: &str| module(src, Some(&p)).dynamic;
        assert!(dynamic("from pytest_bdd import scenarios\nscenarios('a.feature')\n"));
        assert!(dynamic("test_generated = make_test(1)\n"));
        assert!(!dynamic("import pytest\npytestmark = pytest.mark.slow\nnp = pytest.importorskip('numpy')\n"));
        assert!(!dynamic("def test_a():\n    run()\n"));
    }

    #[test]
    fn imports_and_ignores() {
        let src = "import os, a.b as c\nfrom ..pkg import x, y as z\nfrom . import sib\ndef f():\n    import lazy\ncollect_ignore = ['setup.py']\n";
        let m = module(src, None);
        let mods: Vec<(usize, &str)> = m.imports.iter().map(|i| (i.level, i.module.as_str())).collect();
        assert_eq!(mods, vec![(0, "os"), (0, "a.b"), (2, "pkg"), (1, ""), (0, "lazy")]);
        assert_eq!(m.imports[2].names, vec!["x", "y"]);
        assert_eq!(m.imports[3].names, vec!["sib"]);
        assert_eq!(m.collect_ignore, vec!["setup.py"]);
    }
}
