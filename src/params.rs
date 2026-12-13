//! Static expansion of `@pytest.mark.parametrize` into pytest's test ids.
//!
//! Follows `_pytest.python.IdMaker`: explicit ids first, then ids derived from
//! literal values, then `<argname><index>`. Anything we cannot evaluate from the
//! source is marked as inexact.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

/// Ids produced by a single parametrize call.
#[derive(Debug, Clone, PartialEq)]
pub enum Params {
    Ids {
        ids: Vec<String>,
        exact: bool,
    },
    /// argvalues is not a literal, so the set is only known at runtime.
    Dynamic,
}

/// Returns `None` when the decorator is not a parametrize mark.
pub fn parametrize(decorator: Node, src: &[u8]) -> Option<Params> {
    let call = named_children(decorator).into_iter().find(|n| n.kind() == "call")?;
    let func = text(call.child_by_field_name("function")?, src);
    if !(func.ends_with("mark.parametrize") || func == "parametrize") {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;

    let mut positional = Vec::new();
    let mut keywords = HashMap::new();
    for arg in named_children(args) {
        match arg.kind() {
            "keyword_argument" => {
                let name = text(arg.child_by_field_name("name")?, src);
                keywords.insert(name, arg.child_by_field_name("value")?);
            }
            "comment" => {}
            _ => positional.push(arg),
        }
    }

    let argnames = positional.first().copied().or_else(|| keywords.get("argnames").copied())?;
    let argnames = parse_argnames(argnames, src)?;
    let Some(argvalues) = positional.get(1).copied().or_else(|| keywords.get("argvalues").copied()) else {
        return Some(Params::Dynamic);
    };
    if !matches!(argvalues.kind(), "list" | "tuple") {
        return Some(Params::Dynamic);
    }

    let mut exact = true;
    let explicit: Option<Vec<Option<String>>> = match keywords.get("ids") {
        None => None,
        Some(node) if matches!(node.kind(), "list" | "tuple") => Some(
            elements(*node)
                .into_iter()
                .map(|n| match n.kind() {
                    "none" => None,
                    _ => {
                        let (id, ok) = value_id(n, src);
                        exact &= ok;
                        id
                    }
                })
                .collect(),
        ),
        Some(_) => {
            // An id function: we cannot call it.
            exact = false;
            None
        }
    };

    let values = elements(argvalues);
    if values.is_empty() {
        // pytest emits one skipped item with NOTSET values.
        let id = argnames.iter().map(|a| format!("{a}0")).collect::<Vec<_>>().join("-");
        return Some(Params::Ids { ids: vec![id], exact });
    }

    let mut ids = Vec::with_capacity(values.len());
    for (idx, value) in values.into_iter().enumerate() {
        let (set, own_id) = unpack_param(value, src);
        if let Some(id) = own_id {
            ids.push(escape_str(&id));
            continue;
        }
        if let Some(Some(id)) = explicit.as_ref().and_then(|e| e.get(idx)) {
            ids.push(id.clone());
            continue;
        }

        let parts: Vec<Option<Node>> = if argnames.len() == 1 {
            vec![set.first().copied()]
        } else if set.len() == argnames.len() {
            set.into_iter().map(Some).collect()
        } else {
            // Unpacked at runtime from something we cannot see.
            exact = false;
            vec![None; argnames.len()]
        };

        let id = argnames
            .iter()
            .zip(parts)
            .map(|(name, node)| {
                let (id, ok) = node.map(|n| value_id(n, src)).unwrap_or((None, false));
                exact &= ok;
                id.unwrap_or_else(|| format!("{name}{idx}"))
            })
            .collect::<Vec<_>>()
            .join("-");
        ids.push(id);
    }
    Some(Params::Ids { ids: make_unique(ids), exact })
}

/// Combines stacked parametrize calls; the first call is the outermost loop.
pub fn expand(name: &str, calls: &[Params]) -> (Vec<String>, bool) {
    if calls.is_empty() {
        return (vec![name.to_string()], true);
    }
    let mut combos: Vec<String> = vec![String::new()];
    let mut exact = true;
    for call in calls {
        match call {
            Params::Dynamic => return (vec![format!("{name}[…]")], false),
            Params::Ids { ids, exact: ok } => {
                exact &= ok;
                let mut next = Vec::with_capacity(combos.len() * ids.len());
                for prefix in &combos {
                    for id in ids {
                        next.push(if prefix.is_empty() { id.clone() } else { format!("{prefix}-{id}") });
                    }
                }
                combos = next;
            }
        }
    }
    (combos.into_iter().map(|c| format!("{name}[{c}]")).collect(), exact)
}

/// Mirrors `make_unique_parameterset_ids`.
fn make_unique(mut ids: Vec<String>) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for id in &ids {
        *counts.entry(id.clone()).or_default() += 1;
    }
    if counts.values().all(|&c| c == 1) {
        return ids;
    }
    let mut taken: HashSet<String> = ids.iter().cloned().collect();
    let mut suffixes: HashMap<String, usize> = HashMap::new();
    for id in ids.iter_mut() {
        if counts[id.as_str()] < 2 {
            continue;
        }
        let base = id.clone();
        let sep = if base.ends_with(|c: char| c.is_ascii_digit()) { "_" } else { "" };
        let n = suffixes.entry(base.clone()).or_default();
        let mut candidate = format!("{base}{sep}{n}");
        while taken.contains(&candidate) {
            *n += 1;
            candidate = format!("{base}{sep}{n}");
        }
        *n += 1;
        taken.insert(candidate.clone());
        *id = candidate;
    }
    ids
}

fn parse_argnames(node: Node, src: &[u8]) -> Option<Vec<String>> {
    let names: Vec<String> = match node.kind() {
        "string" => {
            string_value(node, src)?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
        }
        "list" | "tuple" => elements(node).into_iter().map(|n| string_value(n, src)).collect::<Option<_>>()?,
        _ => return None,
    };
    (!names.is_empty()).then_some(names)
}

/// Splits `pytest.param(a, b, id="x")` into its values and explicit id.
fn unpack_param<'a>(node: Node<'a>, src: &[u8]) -> (Vec<Node<'a>>, Option<String>) {
    if node.kind() == "call"
        && let Some(func) = node.child_by_field_name("function")
        && matches!(text(func, src).as_str(), "pytest.param" | "param")
        && let Some(args) = node.child_by_field_name("arguments")
    {
        let mut values = Vec::new();
        let mut id = None;
        for arg in named_children(args) {
            match arg.kind() {
                "keyword_argument" => {
                    let key = arg.child_by_field_name("name").map(|n| text(n, src));
                    let value = arg.child_by_field_name("value");
                    if key.as_deref() == Some("id") {
                        id = value.and_then(|v| string_value(v, src));
                    }
                }
                "comment" => {}
                _ => values.push(arg),
            }
        }
        return (values, id);
    }
    match node.kind() {
        "tuple" | "list" => (elements(node), None),
        "parenthesized_expression" => match named_children(node).first() {
            Some(inner) => unpack_param(*inner, src),
            None => (vec![node], None),
        },
        _ => (vec![node], None),
    }
}

/// The id pytest derives from a value. `(None, true)` means "fall back to argname+index".
fn value_id(node: Node, src: &[u8]) -> (Option<String>, bool) {
    match node.kind() {
        "string" | "concatenated_string" => match literal(node, src) {
            Some(Literal::Str(s)) if s.chars().count() <= 100 => (Some(escape_str(&s)), true),
            Some(Literal::Bytes(b)) if b.len() <= 100 => (Some(escape_bytes(&b)), true),
            Some(_) => (None, true),
            None => (None, false),
        },
        "integer" => int_repr(&text(node, src)),
        "float" => match float_repr(&text(node, src)) {
            Some(s) => (Some(s), true),
            None => (None, false),
        },
        "true" => (Some("True".into()), true),
        "false" => (Some("False".into()), true),
        "none" => (Some("None".into()), true),
        "unary_operator" => {
            let op = node.child_by_field_name("operator").map(|n| text(n, src));
            let arg = node.child_by_field_name("argument");
            match (op.as_deref(), arg) {
                (Some("-"), Some(arg)) if matches!(arg.kind(), "integer" | "float") => match value_id(arg, src) {
                    (Some(s), ok) => (Some(format!("-{s}")), ok),
                    other => other,
                },
                _ => (None, false),
            }
        }
        "parenthesized_expression" => match named_children(node).as_slice() {
            [inner] => value_id(*inner, src),
            _ => (None, true),
        },
        "lambda" => (Some("<lambda>".into()), true),
        // Containers never have a usable id.
        "list"
        | "tuple"
        | "dictionary"
        | "set"
        | "list_comprehension"
        | "dictionary_comprehension"
        | "set_comprehension"
        | "generator_expression" => (None, true),
        // Might be a class or function (id = __name__), or anything else.
        "identifier" => (Some(text(node, src)), false),
        _ => (None, false),
    }
}

enum Literal {
    Str(String),
    Bytes(Vec<u8>),
}

fn literal(node: Node, src: &[u8]) -> Option<Literal> {
    if node.kind() == "concatenated_string" {
        let mut out: Option<Literal> = None;
        for part in named_children(node) {
            let lit = literal(part, src)?;
            out = Some(match (out, lit) {
                (None, l) => l,
                (Some(Literal::Str(mut a)), Literal::Str(b)) => {
                    a.push_str(&b);
                    Literal::Str(a)
                }
                (Some(Literal::Bytes(mut a)), Literal::Bytes(b)) => {
                    a.extend(b);
                    Literal::Bytes(a)
                }
                _ => return None,
            });
        }
        return out;
    }

    let raw = text(node, src);
    let quote_at = raw.find(['\'', '"'])?;
    let prefix = raw[..quote_at].to_ascii_lowercase();
    if prefix.contains('f') || prefix.contains('t') {
        return None;
    }
    let body = &raw[quote_at..];
    let q = if body.starts_with("\"\"\"") || body.starts_with("'''") { 3 } else { 1 };
    if body.len() < 2 * q {
        return None;
    }
    let inner = &body[q..body.len() - q];
    let is_raw = prefix.contains('r');
    if prefix.contains('b') {
        let s = if is_raw { inner.to_string() } else { unescape(inner, true)? };
        Some(Literal::Bytes(s.chars().map(|c| c as u32 as u8).collect()))
    } else {
        Some(Literal::Str(if is_raw { inner.to_string() } else { unescape(inner, false)? }))
    }
}

pub fn string_value(node: Node, src: &[u8]) -> Option<String> {
    match literal(node, src)? {
        Literal::Str(s) => Some(s),
        Literal::Bytes(_) => None,
    }
}

/// Decodes Python escape sequences. For bytes, chars stand in for byte values.
fn unescape(s: &str, bytes: bool) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = it.next() else {
            out.push('\\');
            break;
        };
        let mut hex = |n: usize| -> Option<char> {
            let digits: String = (0..n).filter_map(|_| it.next()).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        };
        match e {
            '\n' => {}
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0c'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\x0b'),
            'x' => out.push(hex(2)?),
            'u' if !bytes => out.push(hex(4)?),
            'U' if !bytes => out.push(hex(8)?),
            'N' if !bytes => return None,
            '0'..='7' => {
                let mut v = e.to_digit(8)?;
                for _ in 0..2 {
                    match it.peek().and_then(|c| c.to_digit(8)) {
                        Some(d) => {
                            v = v * 8 + d;
                            it.next();
                        }
                        None => break,
                    }
                }
                out.push(char::from_u32(v)?);
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Some(out)
}

/// `str.encode("unicode_escape")` plus pytest's non-printable table.
fn escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ' '..='~' => out.push(c),
            c if (c as u32) < 0x100 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c if (c as u32) < 0x10000 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out
}

/// `bytes.decode("ascii", "backslashreplace")` plus the non-printable table.
fn escape_bytes(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    for &byte in b {
        match byte {
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b' '..=b'~' => out.push(byte as char),
            _ => out.push_str(&format!("\\x{byte:02x}")),
        }
    }
    out
}

fn int_repr(lit: &str) -> (Option<String>, bool) {
    let clean: String = lit.chars().filter(|&c| c != '_').collect();
    let lower = clean.to_ascii_lowercase();
    if lower.ends_with('j') {
        return (Some(lower), false);
    }
    let (digits, radix) = match lower.get(..2) {
        Some("0x") => (&lower[2..], 16),
        Some("0o") => (&lower[2..], 8),
        Some("0b") => (&lower[2..], 2),
        _ => {
            let trimmed = lower.trim_start_matches('0');
            return (Some(if trimmed.is_empty() { "0".into() } else { trimmed.into() }), true);
        }
    };
    match u128::from_str_radix(digits, radix) {
        Ok(v) => (Some(v.to_string()), true),
        Err(_) => (None, false),
    }
}

/// Python's `repr(float)`: shortest round-trip digits, fixed or scientific.
pub fn float_repr(lit: &str) -> Option<String> {
    let clean: String = lit.chars().filter(|&c| c != '_').collect();
    if clean.ends_with(['j', 'J']) {
        return None;
    }
    let v: f64 = clean.parse().ok()?;
    if v == 0.0 {
        return Some(if v.is_sign_negative() { "-0.0" } else { "0.0" }.into());
    }
    if !v.is_finite() {
        return Some("inf".into());
    }

    // Rust's `{:e}` gives the shortest round-trip digits, e.g. "1.25e-7".
    let sci = format!("{v:e}");
    let (mantissa, exp) = sci.split_once('e')?;
    let exp: i32 = exp.parse().ok()?;
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();

    if (-4..16).contains(&exp) {
        let point = exp + 1;
        let s = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point as usize >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point as usize - digits.len()))
        } else {
            format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
        };
        Some(s)
    } else {
        let mant = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
        let sign = if exp < 0 { '-' } else { '+' };
        Some(format!("{mant}e{sign}{:02}", exp.abs()))
    }
}

fn elements(node: Node) -> Vec<Node> {
    named_children(node).into_iter().filter(|n| n.kind() != "comment").collect()
}

fn named_children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn text(node: Node, src: &[u8]) -> String {
    node.utf8_text(src).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids_for(code: &str) -> Vec<(Vec<String>, bool)> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_python::LANGUAGE.into()).unwrap();
        let tree = parser.parse(code, None).unwrap();
        let src = code.as_bytes();
        let mut out = Vec::new();
        let root = tree.root_node();
        for def in named_children(root) {
            if def.kind() != "decorated_definition" {
                continue;
            }
            let calls: Vec<Params> = named_children(def)
                .into_iter()
                .filter(|n| n.kind() == "decorator")
                .rev()
                .filter_map(|d| parametrize(d, src))
                .collect();
            out.push(expand("t", &calls));
        }
        out
    }

    fn first(code: &str) -> Vec<String> {
        ids_for(code).remove(0).0
    }

    #[test]
    fn simple_values() {
        assert_eq!(
            first("@pytest.mark.parametrize('x', [1, 'a', None, True, 2.5, -3])\ndef t(x): pass"),
            vec!["t[1]", "t[a]", "t[None]", "t[True]", "t[2.5]", "t[-3]"]
        );
    }

    #[test]
    fn tuples_and_fallback() {
        assert_eq!(
            first("@pytest.mark.parametrize('a,b', [(1, [2]), (3, {})])\ndef t(a, b): pass"),
            vec!["t[1-b0]", "t[3-b1]"]
        );
    }

    #[test]
    fn stacked_bottom_first() {
        let code = "@pytest.mark.parametrize('x', [0, 1])\n@pytest.mark.parametrize('y', [2, 3])\ndef t(x, y): pass";
        assert_eq!(first(code), vec!["t[2-0]", "t[2-1]", "t[3-0]", "t[3-1]"]);
    }

    #[test]
    fn explicit_ids_and_param() {
        let code = "@pytest.mark.parametrize('x', [1, pytest.param(2, id='two'), 3], ids=['one', None, 'three'])\ndef t(x): pass";
        assert_eq!(first(code), vec!["t[one]", "t[two]", "t[three]"]);
    }

    #[test]
    fn duplicates_get_suffixes() {
        assert_eq!(
            first("@pytest.mark.parametrize('x', ['a', 'a', 1, 1])\ndef t(x): pass"),
            vec!["t[a0]", "t[a1]", "t[1_0]", "t[1_1]"]
        );
    }

    #[test]
    fn escaping() {
        assert_eq!(
            first("@pytest.mark.parametrize('x', ['a\\nb', 'ü', b'\\xff', r'\\d'])\ndef t(x): pass"),
            vec!["t[a\\nb]", "t[\\xfc]", "t[\\xff]", "t[\\\\d]"]
        );
    }

    #[test]
    fn dynamic_values() {
        let (ids, exact) = ids_for("@pytest.mark.parametrize('x', CASES)\ndef t(x): pass").remove(0);
        assert_eq!(ids, vec!["t[…]"]);
        assert!(!exact);
    }

    #[test]
    fn empty_values() {
        assert_eq!(first("@pytest.mark.parametrize('a, b', [])\ndef t(a, b): pass"), vec!["t[a0-b0]"]);
    }

    #[test]
    fn floats_like_python() {
        assert_eq!(float_repr("1.0").unwrap(), "1.0");
        assert_eq!(float_repr("1e3").unwrap(), "1000.0");
        assert_eq!(float_repr("1e16").unwrap(), "1e+16");
        assert_eq!(float_repr("0.0001").unwrap(), "0.0001");
        assert_eq!(float_repr("0.00001").unwrap(), "1e-05");
        assert_eq!(float_repr("1.5e-7").unwrap(), "1.5e-07");
        assert_eq!(float_repr("123456.789").unwrap(), "123456.789");
        assert_eq!(float_repr("0.1").unwrap(), "0.1");
    }

    #[test]
    fn ints_like_python() {
        assert_eq!(int_repr("0x10").0.unwrap(), "16");
        assert_eq!(int_repr("1_000").0.unwrap(), "1000");
        assert_eq!(int_repr("0").0.unwrap(), "0");
    }
}
