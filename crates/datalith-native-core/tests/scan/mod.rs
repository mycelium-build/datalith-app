//! A small tokenizer for the parity checks: Swift, Kotlin (and Java) and Rust sources as tokens,
//! with comments set apart and string literals as single tokens.
//!
//! The checks match token sequences, never raw text, so a comment or a string never passes for
//! code, and code is never hidden by a line break or a trailing closure. It is not a parser: it
//! knows the lexical rules that matter here (nested block comments, escapes, Swift and Kotlin
//! interpolation, multi-line and raw strings, Rust raw strings, chars and lifetimes) and nothing
//! of the grammar.

#![allow(dead_code, reason = "each parity test binary uses part of the scanner")]

/// The language a source is tokenized as. Java is tokenized as Kotlin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Swift,
    Kotlin,
    Rust,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Ident,
    /// A string literal. `text` holds its characters with each interpolation replaced by
    /// [`HOLE`] and each escape by a space.
    Str,
    Number,
    Punct,
}

/// What an interpolation becomes in a [`Kind::Str`] token's text.
pub const HOLE: char = '\u{1}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    /// 1-based.
    pub line: usize,
    /// The literal held an interpolation (`\(…)`, `$name`, `${…}`).
    pub interpolated: bool,
}

impl Token {
    #[must_use]
    pub fn is(&self, kind: &Kind, text: &str) -> bool {
        self.kind == *kind && self.text == text
    }

    #[must_use]
    pub fn is_ident(&self, text: &str) -> bool {
        self.is(&Kind::Ident, text)
    }

    #[must_use]
    pub fn is_punct(&self, c: char) -> bool {
        self.kind == Kind::Punct && self.text.chars().eq([c])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    /// 1-based, the line the comment starts on.
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scanned {
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
}

struct Lexer<'a> {
    chars: Vec<char>,
    at: usize,
    line: usize,
    lang: Lang,
    out: &'a mut Scanned,
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at.saturating_add(ahead)).copied()
    }

    /// Moves one character on, counting lines.
    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at = self.at.saturating_add(1);
        if c == '\n' {
            self.line = self.line.saturating_add(1);
        }
        Some(c)
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(index, c)| self.peek(index) == Some(c))
    }

    fn skip(&mut self, count: usize) {
        for _ in 0..count {
            self.bump();
        }
    }

    fn push(&mut self, kind: Kind, text: String, line: usize, interpolated: bool) {
        self.out.tokens.push(Token {
            kind,
            text,
            line,
            interpolated,
        });
    }

    fn line_comment(&mut self) {
        let line = self.line;
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                break;
            }
            text.push(c);
            self.bump();
        }
        self.out.comments.push(Comment { line, text });
    }

    /// A block comment; Swift, Kotlin and Rust nest them.
    fn block_comment(&mut self) {
        let line = self.line;
        let mut text = String::new();
        let mut depth = 0_usize;
        while self.peek(0).is_some() {
            if self.starts_with("/*") {
                depth = depth.saturating_add(1);
                self.skip(2);
                text.push_str("/*");
            } else if self.starts_with("*/") {
                depth = depth.saturating_sub(1);
                self.skip(2);
                text.push_str("*/");
                if depth == 0 {
                    break;
                }
            } else if let Some(c) = self.bump() {
                text.push(c);
            }
        }
        self.out.comments.push(Comment { line, text });
    }

    /// Tokenizes an interpolated expression up to its closing `close`, with the same rules as
    /// code (strings, chars and comments inside included), and returns its tokens: the caller
    /// puts them after the literal, so code inside a template is scanned as code.
    fn interpolation(&mut self, open: char, close: char) -> Vec<Token> {
        let mark = self.out.tokens.len();
        self.run_until(Some((open, close)));
        self.out.tokens.split_off(mark)
    }

    /// A string literal starting at `"` (after `hashes` `#` for a Swift raw string, already
    /// consumed). Handles `"""` multi-line strings.
    fn string(&mut self, hashes: usize) {
        let line = self.line;
        let triple = self.starts_with("\"\"\"");
        self.skip(if triple { 3 } else { 1 });
        let closing: String = std::iter::repeat_n('"', if triple { 3 } else { 1 })
            .chain(std::iter::repeat_n('#', hashes))
            .collect();
        let raw = hashes > 0 || (triple && self.lang == Lang::Kotlin);
        let mut text = String::new();
        let mut interpolated = false;
        let mut inner = Vec::new();
        while let Some(c) = self.peek(0) {
            if self.starts_with(&closing) {
                self.skip(closing.chars().count());
                break;
            }
            if c == '\n' && !triple {
                break;
            }
            let escape: String = std::iter::once('\\')
                .chain(std::iter::repeat_n('#', hashes))
                .collect();
            if self.lang == Lang::Swift && self.starts_with(&format!("{escape}(")) {
                self.skip(escape.chars().count().saturating_add(1));
                inner.extend(self.interpolation('(', ')'));
                text.push(HOLE);
                interpolated = true;
            } else if c == '\\' && !raw {
                self.skip(2);
                text.push(' ');
            } else if self.lang == Lang::Kotlin && c == '$' && self.peek(1) == Some('{') {
                self.skip(2);
                inner.extend(self.interpolation('{', '}'));
                text.push(HOLE);
                interpolated = true;
            } else if self.lang == Lang::Kotlin
                && c == '$'
                && self
                    .peek(1)
                    .is_some_and(|next| next.is_alphabetic() || next == '_')
            {
                self.bump();
                let name_line = self.line;
                let mut name = String::new();
                while let Some(next) = self
                    .peek(0)
                    .filter(|next| next.is_alphanumeric() || *next == '_')
                {
                    name.push(next);
                    self.bump();
                }
                inner.push(Token {
                    kind: Kind::Ident,
                    text: name,
                    line: name_line,
                    interpolated: false,
                });
                text.push(HOLE);
                interpolated = true;
            } else {
                text.push(c);
                self.bump();
            }
        }
        self.push(Kind::Str, text, line, interpolated);
        self.out.tokens.extend(inner);
    }

    /// A Rust raw string `r#"…"#`, the `r` already consumed and `#`s counted.
    fn rust_raw_string(&mut self, hashes: usize) {
        let line = self.line;
        self.skip(hashes.saturating_add(1));
        let closing: String = std::iter::once('"')
            .chain(std::iter::repeat_n('#', hashes))
            .collect();
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if self.starts_with(&closing) {
                self.skip(closing.chars().count());
                break;
            }
            text.push(c);
            self.bump();
        }
        self.push(Kind::Str, text, line, false);
    }

    /// `'a'` or `'\n'` as a string token; in Rust a lone `'` before a name is a lifetime.
    fn quote(&mut self) {
        let line = self.line;
        let closes_at = if self.peek(1) == Some('\\') {
            (2..8).find(|ahead| self.peek(*ahead) == Some('\''))
        } else {
            (self.peek(2) == Some('\'')).then_some(2)
        };
        if let Some(end) = closes_at {
            let text: String = (1..end).filter_map(|ahead| self.peek(ahead)).collect();
            self.skip(end.saturating_add(1));
            self.push(Kind::Str, text, line, false);
        } else {
            self.bump();
            self.push(Kind::Punct, "'".to_owned(), line, false);
        }
    }

    fn word(&mut self) {
        let line = self.line;
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if !(c.is_alphanumeric() || c == '_') {
                break;
            }
            text.push(c);
            self.bump();
        }
        if self.lang == Lang::Rust && matches!(text.as_str(), "r" | "br" | "b" | "c" | "cr") {
            let hashes = (0..self.chars.len())
                .take_while(|ahead| self.peek(*ahead) == Some('#'))
                .count();
            if text.ends_with('r') && self.peek(hashes) == Some('"') {
                self.rust_raw_string(hashes);
                return;
            }
            if hashes == 0 && self.peek(0) == Some('"') {
                self.string(0);
                return;
            }
        }
        let kind = if text.starts_with(|c: char| c.is_ascii_digit()) {
            Kind::Number
        } else {
            Kind::Ident
        };
        self.push(kind, text, line, false);
    }

    /// A Kotlin or Swift identifier in backticks.
    fn backticked(&mut self) {
        let line = self.line;
        self.bump();
        let mut text = String::new();
        while let Some(c) = self.bump() {
            if c == '`' || c == '\n' {
                break;
            }
            text.push(c);
        }
        self.push(Kind::Ident, text, line, false);
    }

    fn run(&mut self) {
        self.run_until(None);
    }

    /// Tokenizes up to the end, or, inside an interpolation, up to the `close` that balances its
    /// `open` (consumed, not kept): a bracket inside a string, a char or a comment never counts.
    fn run_until(&mut self, template: Option<(char, char)>) {
        let mut depth = 0_usize;
        while let Some(c) = self.peek(0) {
            if let Some((open, close)) = template {
                if c == close && depth == 0 {
                    self.bump();
                    return;
                }
                if c == open {
                    depth = depth.saturating_add(1);
                } else if c == close {
                    depth = depth.saturating_sub(1);
                }
            }
            if c.is_whitespace() {
                self.bump();
            } else if self.starts_with("//") {
                self.line_comment();
            } else if self.starts_with("/*") {
                self.block_comment();
            } else if c == '"' {
                self.string(0);
            } else if c == '#' && self.lang == Lang::Swift && self.swift_raw_string() {
            } else if c == '\'' && self.lang != Lang::Swift {
                self.quote();
            } else if c == '`' && self.lang != Lang::Rust {
                self.backticked();
            } else if c.is_alphanumeric() || c == '_' {
                self.word();
            } else {
                let line = self.line;
                self.bump();
                self.push(Kind::Punct, c.to_string(), line, false);
            }
        }
    }

    /// `#"…"#`: consumes it and returns true when the `#`s open a raw string.
    fn swift_raw_string(&mut self) -> bool {
        let hashes = (0..self.chars.len())
            .take_while(|ahead| self.peek(*ahead) == Some('#'))
            .count();
        if self.peek(hashes) != Some('"') {
            return false;
        }
        self.skip(hashes);
        self.string(hashes);
        true
    }
}

/// `text` as tokens and comments.
#[must_use]
pub fn scan(text: &str, lang: Lang) -> Scanned {
    let mut out = Scanned::default();
    Lexer {
        chars: text.chars().collect(),
        at: 0,
        line: 1,
        lang,
        out: &mut out,
    }
    .run();
    out
}

/// The tokens with `import` and `package` lines left out: naming a type there constructs nothing.
#[must_use]
pub fn without_imports(tokens: Vec<Token>) -> Vec<Token> {
    let skipped: std::collections::BTreeSet<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(index, token)| {
            (token.is_ident("import") || token.is_ident("package"))
                && index
                    .checked_sub(1)
                    .and_then(|before| tokens.get(before))
                    .is_none_or(|before| before.line != token.line)
        })
        .map(|(_, token)| token.line)
        .collect();
    tokens
        .into_iter()
        .filter(|token| !skipped.contains(&token.line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(scanned: &Scanned) -> Vec<&str> {
        scanned
            .tokens
            .iter()
            .map(|token| token.text.as_str())
            .collect()
    }

    #[test]
    fn swift() {
        let scanned = scan(
            "Text(\"a \\(b(\"c\")) d\") // Button(\n/* x /* y */ Button( */ #\"r\"q\"#\nz",
            Lang::Swift,
        );
        // The interpolation's code follows the literal, as tokens.
        assert_eq!(
            texts(&scanned),
            [
                "Text",
                "(",
                "a \u{1} d",
                "b",
                "(",
                "c",
                ")",
                ")",
                "r\"q",
                "z"
            ]
        );
        assert_eq!(scanned.comments.len(), 2);
        assert!(scanned.tokens.first().is_some_and(|t| t.line == 1));
        assert!(scanned.tokens.last().is_some_and(|t| t.line == 3));
        assert!(scanned.tokens.get(2).is_some_and(|t| t.interpolated));
        let multi = scan("\"\"\"\n  Hi \"there\"\n  \"\"\" x", Lang::Swift);
        assert_eq!(texts(&multi), ["\n  Hi \"there\"\n  ", "x"]);
    }

    #[test]
    fn kotlin() {
        let scanned = scan(
            "Text(\"$n items ${f(\"}\")}\") 'x' '\\n' `when` \"\"\"$a\\b\"\"\"",
            Lang::Kotlin,
        );
        assert_eq!(
            texts(&scanned),
            [
                "Text",
                "(",
                "\u{1} items \u{1}",
                "n",
                "f",
                "(",
                "}",
                ")",
                ")",
                "x",
                "\\n",
                "when",
                "\u{1}\\b",
                "a"
            ]
        );
    }

    /// A bracket inside a char, a string or a comment of a template does not close it: the code
    /// after the literal is still code.
    #[test]
    fn templates_resume_after_their_expression() {
        let kotlin = scan(
            "Text(\"${text.count { it == '{' }} and ${s.trim('}')}\")\nButton(onClick = {})",
            Lang::Kotlin,
        );
        let button = kotlin.tokens.iter().find(|token| token.is_ident("Button"));
        assert!(button.is_some_and(|token| token.line == 2), "{kotlin:?}");
        assert!(kotlin.tokens.iter().any(|token| token.is_ident("count")));
        assert!(kotlin.tokens.iter().any(|token| token.is(&Kind::Str, "{")));
        let kotlin = scan("\"${a /* } */ + \"}\" // }\n}\"\nButton()", Lang::Kotlin);
        assert!(kotlin.tokens.iter().any(|token| token.is_ident("Button")));
        assert_eq!(kotlin.comments.len(), 2);
        let swift = scan(
            "Text(\"\\(a.filter { $0 == \")\" }.count) \\(f(\"(\"))\")\nButton {}",
            Lang::Swift,
        );
        let button = swift.tokens.iter().find(|token| token.is_ident("Button"));
        assert!(button.is_some_and(|token| token.line == 2), "{swift:?}");
        assert!(swift.tokens.iter().any(|token| token.is_ident("filter")));
        let raw = scan("#\"\\#(x(\")\")) \\(y)\"#\nButton {}", Lang::Swift);
        assert_eq!(
            texts(&raw),
            ["\u{1} \\(y)", "x", "(", ")", ")", "Button", "{", "}"]
        );
    }

    #[test]
    fn rust() {
        let scanned = scan(
            "fn f<'a>(x: &'a str) { r#\"TextId::A\"# ; '\"' ; b\"x\" } // TextId::B",
            Lang::Rust,
        );
        assert!(!texts(&scanned).contains(&"B"));
        assert!(texts(&scanned).contains(&"TextId::A"));
        assert!(texts(&scanned).contains(&"\""));
        assert!(texts(&scanned).contains(&"x"));
        assert!(texts(&scanned).contains(&"a"));
    }

    #[test]
    fn imports() {
        let tokens = scan(
            "import androidx.compose.foundation.clickable\nval x = clickable",
            Lang::Kotlin,
        )
        .tokens;
        let kept: Vec<String> = without_imports(tokens)
            .into_iter()
            .map(|token| token.text)
            .collect();
        assert_eq!(kept, ["val", "x", "=", "clickable"]);
    }
}
