//! Static pre-filter for `-k` so workers aren't started for files that can't match.
//!
//! pytest still applies the real expression. Here an identifier is only "false" when it
//! appears nowhere in the test's names or source, otherwise it may be a marker we can't
//! see, so it stays "unknown". Files are dropped only when every item is definitely false.

#[derive(Debug, PartialEq)]
enum Expr {
    Ident(String),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Truth {
    Yes,
    No,
    Maybe,
}

pub struct Keyword {
    expr: Expr,
}

impl Keyword {
    pub fn parse(input: &str) -> Option<Keyword> {
        let tokens = tokenize(input)?;
        if tokens.is_empty() {
            return None;
        }
        let mut p = Parser { tokens, pos: 0 };
        let expr = p.or()?;
        (p.pos == p.tokens.len()).then_some(Keyword { expr })
    }

    /// `names` are the item's node names (dirs, file, classes, function); `source` is
    /// everything that could add markers to it, lowercased.
    pub fn eval(&self, names: &[&str], source: &str) -> Truth {
        eval(&self.expr, names, source)
    }
}

fn eval(e: &Expr, names: &[&str], source: &str) -> Truth {
    match e {
        Expr::Ident(id) => {
            let id = id.to_lowercase();
            if names.iter().any(|n| n.to_lowercase().contains(&id)) {
                Truth::Yes
            } else if source.contains(&id) {
                Truth::Maybe
            } else {
                Truth::No
            }
        }
        Expr::Not(inner) => match eval(inner, names, source) {
            Truth::Yes => Truth::No,
            Truth::No => Truth::Yes,
            Truth::Maybe => Truth::Maybe,
        },
        Expr::And(a, b) => match (eval(a, names, source), eval(b, names, source)) {
            (Truth::No, _) | (_, Truth::No) => Truth::No,
            (Truth::Yes, Truth::Yes) => Truth::Yes,
            _ => Truth::Maybe,
        },
        Expr::Or(a, b) => match (eval(a, names, source), eval(b, names, source)) {
            (Truth::Yes, _) | (_, Truth::Yes) => Truth::Yes,
            (Truth::No, Truth::No) => Truth::No,
            _ => Truth::Maybe,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    LParen,
    RParen,
    And,
    Or,
    Not,
    Ident(String),
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '(' {
            out.push(Token::LParen);
            i += 1;
        } else if c == ')' {
            out.push(Token::RParen);
            i += 1;
        } else if is_ident_char(c) {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            out.push(match word.as_str() {
                "and" => Token::And,
                "or" => Token::Or,
                "not" => Token::Not,
                _ => Token::Ident(word),
            });
        } else {
            // Quoted strings and keyword args are -m syntax; don't guess.
            return None;
        }
    }
    Some(out)
}

/// Same character class as pytest's expression scanner.
fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '+' | '-' | '.' | '[' | ']' | '\\' | '/')
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn or(&mut self) -> Option<Expr> {
        let mut left = self.and()?;
        while self.peek() == Some(&Token::Or) {
            self.pos += 1;
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }
        Some(left)
    }

    fn and(&mut self) -> Option<Expr> {
        let mut left = self.not()?;
        while self.peek() == Some(&Token::And) {
            self.pos += 1;
            left = Expr::And(Box::new(left), Box::new(self.not()?));
        }
        Some(left)
    }

    fn not(&mut self) -> Option<Expr> {
        match self.tokens.get(self.pos)?.clone() {
            Token::Not => {
                self.pos += 1;
                Some(Expr::Not(Box::new(self.not()?)))
            }
            Token::LParen => {
                self.pos += 1;
                let e = self.or()?;
                (self.peek() == Some(&Token::RParen)).then(|| self.pos += 1)?;
                Some(e)
            }
            Token::Ident(s) => {
                self.pos += 1;
                Some(Expr::Ident(s))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(expr: &str, names: &[&str], src: &str) -> Truth {
        Keyword::parse(expr).unwrap().eval(names, src)
    }

    #[test]
    fn names_match_case_insensitively() {
        assert_eq!(eval("login", &["tests", "test_auth.py", "test_Login_ok"], ""), Truth::Yes);
        assert_eq!(eval("logout", &["test_auth.py", "test_login"], ""), Truth::No);
    }

    #[test]
    fn possible_markers_are_unknown() {
        assert_eq!(eval("slow", &["test_x"], "@pytest.mark.slow"), Truth::Maybe);
        assert_eq!(eval("not slow", &["test_x"], "@pytest.mark.slow"), Truth::Maybe);
        assert_eq!(eval("not slow", &["test_x"], ""), Truth::Yes);
    }

    #[test]
    fn boolean_logic() {
        let names = ["test_a.py", "test_get"];
        assert_eq!(eval("get and not post", &names, ""), Truth::Yes);
        assert_eq!(eval("(post or put) and get", &names, ""), Truth::No);
        assert_eq!(eval("post or get", &names, ""), Truth::Yes);
    }

    #[test]
    fn rejects_what_it_cannot_parse() {
        assert!(Keyword::parse("a and").is_none());
        assert!(Keyword::parse("'quoted'").is_none());
        assert!(Keyword::parse("(a").is_none());
    }
}
