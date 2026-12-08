// Praxis Execution Engine
// Nix Lexer: High-Speed Lexical Tokenizer for Nix Expressions

/// One piece of a string literal: literal text or the raw source of a
/// ${ ... } interpolation, which the parser turns into an expression.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Interp(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    /// A string literal containing at least one ${ ... } interpolation.
    InterpStr(Vec<StrPart>),
    Bool(bool),
    Null,

    // Keywords
    Let,
    In,
    Rec,
    Inherit,
    If,
    Then,
    Else,
    With,
    Assert,

    // Punctuation
    OpenBrace,    // {
    CloseBrace,   // }
    OpenBracket,  // [
    CloseBracket, // ]
    OpenParen,    // (
    CloseParen,   // )
    Semicolon,    // ;
    Colon,        // :
    Comma,        // ,
    Dot,          // .
    Assign,       // =
    Question,     // ?
    At,           // @
    Dollar,       // $
    DollarBrace,  // ${

    // Operators
    Update,       // //
    Concat,       // ++
    Equal,        // ==
    NotEqual,     // !=
    Less,         // <
    LessEqual,    // <=
    Greater,      // >
    GreaterEqual, // >=
    And,          // &&
    Or,           // ||
    Not,          // !
    Implies,      // ->
    Plus,         // +
    Minus,        // -
    Multiply,     // *
    Divide,       // /

    Eof,
}

pub struct Lexer<'a> {
    _phantom: std::marker::PhantomData<&'a ()>,
    chars: Vec<char>,
    pos: usize,
    base_dir: Option<std::path::PathBuf>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            _phantom: std::marker::PhantomData,
            chars: input.chars().collect(),
            pos: 0,
            base_dir: None,
        }
    }

    /// Lexer for a file's contents: relative path literals (./x, ../x) are
    /// resolved against `dir`, the directory holding the file, as Nix does.
    pub fn with_base_dir(input: &'a str, dir: &std::path::Path) -> Self {
        let mut lexer = Self::new(input);
        lexer.base_dir = Some(dir.to_path_buf());
        lexer
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn skip_whitespace_and_comments(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance();
            } else if ch == '#' {
                // Line comment
                while let Some(c) = self.advance() {
                    if c == '\n' {
                        break;
                    }
                }
            } else if ch == '/' && self.peek_next() == Some('*') {
                // Block comment
                self.advance(); // consume '/'
                self.advance(); // consume '*'
                while let Some(c) = self.advance() {
                    if c == '*' && self.peek() == Some('/') {
                        self.advance();
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    /// Builds a plain string token, or an interpolated one when the literal
    /// contained any ${ ... } segments.
    fn string_token(mut parts: Vec<StrPart>, tail: String) -> Token {
        if parts.is_empty() {
            return Token::Str(tail);
        }
        parts.push(StrPart::Lit(tail));
        parts.retain(|p| !matches!(p, StrPart::Lit(t) if t.is_empty()));
        Token::InterpStr(parts)
    }

    /// Reads the raw source of an interpolation after its opening ${, up to
    /// the matching closing brace. Nested braces, strings (which may contain
    /// their own braces and quotes) and comments are skipped over intact.
    fn read_interpolation(&mut self) -> Result<String, String> {
        let mut src = String::new();
        let mut depth = 1usize;
        while let Some(c) = self.advance() {
            match c {
                '{' => {
                    depth += 1;
                    src.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(src);
                    }
                    src.push(c);
                }
                '"' => {
                    src.push(c);
                    self.copy_string_body(&mut src)?;
                }
                '\'' if self.peek() == Some('\'') => {
                    self.advance();
                    src.push_str("''");
                    self.copy_indented_string_body(&mut src)?;
                }
                '#' => {
                    while let Some(d) = self.advance() {
                        if d == '\n' {
                            src.push(d);
                            break;
                        }
                    }
                }
                '/' if self.peek() == Some('*') => {
                    // Block comment: dropped, like a line comment.
                    self.advance();
                    while let Some(d) = self.advance() {
                        if d == '*' && self.peek() == Some('/') {
                            self.advance();
                            src.push(' ');
                            break;
                        }
                    }
                }
                _ => src.push(c),
            }
        }
        Err("Unterminated string interpolation".to_string())
    }

    /// Copies a nested ${ ... } (its ${ already copied) into `src`, so a
    /// string inside it can hold quotes and braces of its own.
    fn copy_nested_interpolation(&mut self, src: &mut String) -> Result<(), String> {
        let inner = self.read_interpolation()?;
        src.push_str(&inner);
        src.push('}');
        Ok(())
    }

    /// Copies the rest of a "..." string, after its opening quote, into
    /// `src`. Backslash escapes, $$ (which never starts an interpolation)
    /// and nested interpolations are kept intact.
    fn copy_string_body(&mut self, src: &mut String) -> Result<(), String> {
        while let Some(d) = self.advance() {
            src.push(d);
            match d {
                '\\' => {
                    if let Some(e) = self.advance() {
                        src.push(e);
                    }
                }
                '"' => return Ok(()),
                '$' if self.peek() == Some('$') => {
                    self.advance();
                    src.push('$');
                }
                '$' if self.peek() == Some('{') => {
                    self.advance();
                    src.push('{');
                    self.copy_nested_interpolation(src)?;
                }
                _ => {}
            }
        }
        Err("Unterminated string interpolation".to_string())
    }

    /// Copies the rest of a ''...'' string, after its opening quotes, into
    /// `src`. The escapes ''', ''$ and ''\x do not end the string, and
    /// nested interpolations are kept intact.
    fn copy_indented_string_body(&mut self, src: &mut String) -> Result<(), String> {
        while let Some(d) = self.advance() {
            src.push(d);
            match d {
                '\'' if self.peek() == Some('\'') => {
                    self.advance();
                    src.push('\'');
                    match self.peek() {
                        Some('\'') | Some('$') => {
                            src.push(self.advance().unwrap());
                        }
                        Some('\\') => {
                            src.push(self.advance().unwrap());
                            if let Some(e) = self.advance() {
                                src.push(e);
                            }
                        }
                        _ => return Ok(()),
                    }
                }
                '$' if self.peek() == Some('$') => {
                    self.advance();
                    src.push('$');
                }
                '$' if self.peek() == Some('{') => {
                    self.advance();
                    src.push('{');
                    self.copy_nested_interpolation(src)?;
                }
                _ => {}
            }
        }
        Err("Unterminated string interpolation".to_string())
    }

    pub fn next_token(&mut self) -> Result<Token, String> {
        self.skip_whitespace_and_comments();

        let ch = match self.peek() {
            Some(c) => c,
            None => return Ok(Token::Eof),
        };

        // Indented string literals (''...'')
        if ch == '\'' && self.peek_next() == Some('\'') {
            self.advance(); // consume first '
            self.advance(); // consume second '
            // As in Nix, the rest of the opening line is dropped when it
            // holds nothing but spaces.
            let mut look = self.pos;
            while self.chars.get(look) == Some(&' ') {
                look += 1;
            }
            if self.chars.get(look) == Some(&'\n') {
                self.pos = look + 1;
            }
            let mut pieces: Vec<IndPiece> = Vec::new();
            let mut chunk = String::new();
            while let Some(c) = self.advance() {
                if c == '\'' && self.peek() == Some('\'') {
                    self.advance(); // consume second '
                    let escaped = match self.peek() {
                        // ''' is an escaped ''
                        Some('\'') => {
                            self.advance();
                            "''".to_string()
                        }
                        // ''$ is an escaped $
                        Some('$') => {
                            self.advance();
                            "$".to_string()
                        }
                        // ''\x escapes x: ''\n, ''\r and ''\t are control
                        // characters and any other character stands for itself.
                        Some('\\') => {
                            self.advance();
                            match self.advance() {
                                Some('n') => "\n".to_string(),
                                Some('r') => "\r".to_string(),
                                Some('t') => "\t".to_string(),
                                Some(other) => other.to_string(),
                                None => break,
                            }
                        }
                        _ => {
                            flush_chunk(&mut pieces, &mut chunk);
                            return Ok(indented_string_token(pieces));
                        }
                    };
                    flush_chunk(&mut pieces, &mut chunk);
                    pieces.push(IndPiece::Text(escaped, false));
                } else if c == '$' && self.peek() == Some('$') {
                    // As in "..." strings, $$ is text and never starts an
                    // interpolation.
                    self.advance();
                    chunk.push_str("$$");
                } else if c == '$' && self.peek() == Some('{') {
                    self.advance(); // consume '{'
                    flush_chunk(&mut pieces, &mut chunk);
                    pieces.push(IndPiece::Interp(self.read_interpolation()?));
                } else if (c == '$' && matches!(self.peek(), Some('\'') | None))
                    || (c == '\'' && self.peek() == Some('$'))
                {
                    // Nix lexes these as separate one-character tokens.
                    flush_chunk(&mut pieces, &mut chunk);
                    pieces.push(IndPiece::Text(c.to_string(), false));
                } else {
                    chunk.push(c);
                }
            }
            return Err("Unterminated multiline string literal".to_string());
        }

        // Dollar and String interpolation ${
        if ch == '$' {
            self.advance(); // consume '$'
            if self.peek() == Some('{') {
                self.advance(); // consume '{'
                return Ok(Token::DollarBrace);
            } else {
                return Ok(Token::Dollar);
            }
        }

        // Identifiers and Keywords
        if ch.is_ascii_alphabetic() || ch == '_' {
            let mut ident = String::new();
            while let Some(c) = self.peek() {
                // Nix identifiers match [a-zA-Z_][a-zA-Z0-9_'-]*, so primes such
                // as foldl' or acc' are part of the name.
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '\'' {
                    ident.push(c);
                    self.advance();
                } else {
                    break;
                }
            }
            return Ok(match ident.as_str() {
                "let" => Token::Let,
                "in" => Token::In,
                "rec" => Token::Rec,
                "inherit" => Token::Inherit,
                "if" => Token::If,
                "then" => Token::Then,
                "else" => Token::Else,
                "with" => Token::With,
                "assert" => Token::Assert,
                "true" => Token::Bool(true),
                "false" => Token::Bool(false),
                "null" => Token::Null,
                _ => Token::Ident(ident),
            });
        }

        // Numbers. Nix's float rule is
        // (([1-9][0-9]*\.[0-9]*)|(0?\.[0-9]+))([Ee][+-]?[0-9]+)?
        // so 1., 1.5, 0.5, .5 and 2.5e3 are floats, while 0. is not.
        let starts_fraction = ch == '.' && self.peek_next().map_or(false, |c| c.is_ascii_digit());
        if ch.is_ascii_digit() || starts_fraction {
            let mut num_str = String::new();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    num_str.push(c);
                    self.advance();
                } else {
                    break;
                }
            }
            let next_is_digit = |lexer: &Self, offset: usize| {
                lexer.chars.get(lexer.pos + offset).map_or(false, |c| c.is_ascii_digit())
            };
            let leading_nonzero = num_str.chars().next().map_or(false, |c| c != '0');
            if self.peek() == Some('.') && (next_is_digit(self, 1) || leading_nonzero) {
                if num_str.is_empty() {
                    num_str.push('0');
                }
                num_str.push('.');
                self.advance();
                while let Some(c) = self.peek().filter(|c| c.is_ascii_digit()) {
                    num_str.push(c);
                    self.advance();
                }
                if matches!(self.peek(), Some('e') | Some('E')) {
                    let sign = matches!(self.chars.get(self.pos + 1), Some('+') | Some('-'));
                    if next_is_digit(self, if sign { 2 } else { 1 }) {
                        num_str.push('e');
                        self.advance();
                        if sign {
                            num_str.push(self.advance().unwrap());
                        }
                        while let Some(c) = self.peek().filter(|c| c.is_ascii_digit()) {
                            num_str.push(c);
                            self.advance();
                        }
                    }
                }
                let val = num_str.parse::<f64>().map_err(|e| e.to_string())?;
                return Ok(Token::Float(val));
            }
            let val = num_str.parse::<i64>().map_err(|e| e.to_string())?;
            return Ok(Token::Int(val));
        }

        // String literals ("...")
        if ch == '"' {
            self.advance(); // Consume opening quote
            let mut parts = Vec::new();
            let mut s = String::new();
            while let Some(c) = self.advance() {
                if c == '"' {
                    return Ok(Self::string_token(parts, s));
                } else if c == '$' && self.peek() == Some('$') {
                    // Nix lexes $ and the character after it as one piece of
                    // text, so "$${x}" is the literal text $${x}.
                    self.advance();
                    s.push_str("$$");
                } else if c == '$' && self.peek() == Some('{') {
                    self.advance(); // consume '{'
                    parts.push(StrPart::Lit(std::mem::take(&mut s)));
                    parts.push(StrPart::Interp(self.read_interpolation()?));
                } else if c == '\\' {
                    if let Some(escaped) = self.advance() {
                        match escaped {
                            'n' => s.push('\n'),
                            'r' => s.push('\r'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            // Any other escaped character stands for itself,
                            // as in Nix: "\q" is "q" and "\{" is "{".
                            other => s.push(other),
                        }
                    }
                } else {
                    s.push(c);
                }
            }
            return Err("Unterminated string literal".to_string());
        }

        // Path literals: ./path or ../path
        if ch == '.' && (self.peek_next() == Some('/') || (self.peek_next() == Some('.') && self.chars.get(self.pos + 2) == Some(&'/'))) {
            let mut path = String::new();
            while let Some(c) = self.peek() {
                if c.is_ascii_alphanumeric() || c == '.' || c == '/' || c == '-' || c == '_' {
                    path.push(c);
                    self.advance();
                } else {
                    break;
                }
            }
            if let Some(dir) = &self.base_dir {
                return Ok(Token::Str(normalize_path(&dir.join(&path))));
            }
            return Ok(Token::Str(path));
        }

        // Absolute path literals: /etc/foo. Like Nix, a `/` that starts a token
        // and is directly followed by a path character begins a path (`//` and
        // `/*` stay an operator and a comment).
        if ch == '/' {
            if let Some(next) = self.peek_next() {
                if next.is_ascii_alphanumeric() || next == '.' || next == '_' || next == '-' {
                    let mut path = String::new();
                    while let Some(c) = self.peek() {
                        if c.is_ascii_alphanumeric() || c == '.' || c == '/' || c == '-' || c == '_' || c == '+' {
                            path.push(c);
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    return Ok(Token::Str(path));
                }
            }
        }

        // Multi-char operators and single punctuation
        self.advance();
        match ch {
            '{' => Ok(Token::OpenBrace),
            '}' => Ok(Token::CloseBrace),
            '[' => Ok(Token::OpenBracket),
            ']' => Ok(Token::CloseBracket),
            '(' => Ok(Token::OpenParen),
            ')' => Ok(Token::CloseParen),
            ';' => Ok(Token::Semicolon),
            ':' => Ok(Token::Colon),
            ',' => Ok(Token::Comma),
            '.' => Ok(Token::Dot),
            '?' => Ok(Token::Question),
            '@' => Ok(Token::At),
            '+' => {
                if self.peek() == Some('+') {
                    self.advance();
                    Ok(Token::Concat)
                } else {
                    Ok(Token::Plus)
                }
            }
            '-' => {
                if self.peek() == Some('>') {
                    self.advance();
                    Ok(Token::Implies)
                } else {
                    Ok(Token::Minus)
                }
            }
            '*' => Ok(Token::Multiply),
            '/' => {
                if self.peek() == Some('/') {
                    self.advance();
                    Ok(Token::Update)
                } else {
                    Ok(Token::Divide)
                }
            }
            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::Equal)
                } else {
                    Ok(Token::Assign)
                }
            }
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::NotEqual)
                } else {
                    Ok(Token::Not)
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::LessEqual)
                } else {
                    Ok(Token::Less)
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    Ok(Token::GreaterEqual)
                } else {
                    Ok(Token::Greater)
                }
            }
            '&' => {
                if self.peek() == Some('&') {
                    self.advance();
                    Ok(Token::And)
                } else {
                    Err(format!("Unexpected character: {}", ch))
                }
            }
            '|' => {
                if self.peek() == Some('|') {
                    self.advance();
                    Ok(Token::Or)
                } else {
                    Err(format!("Unexpected character: {}", ch))
                }
            }
            _ => Err(format!("Unexpected character: {}", ch)),
        }
    }

    pub fn tokenize(&mut self) -> Result<Vec<Token>, String> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            if tok == Token::Eof {
                tokens.push(tok);
                break;
            }
            tokens.push(tok);
        }
        Ok(tokens)
    }
}

/// Lexically normalizes a path (drops `.` and resolves `..`) without touching
/// the filesystem, so `/a/b/./c/../d.nix` becomes `/a/b/d.nix`.
pub fn normalize_path(path: &std::path::Path) -> String {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

/// One lexed piece of an indented string, before indentation is stripped.
/// Text(s, true) is ordinary source text; Text(s, false) is an escape or a
/// lone dollar or quote, which Nix does not count as indentation.
enum IndPiece {
    Text(String, bool),
    Interp(String),
}

fn flush_chunk(pieces: &mut Vec<IndPiece>, chunk: &mut String) {
    if !chunk.is_empty() {
        pieces.push(IndPiece::Text(std::mem::take(chunk), true));
    }
}

/// Strips the common leading indentation from an indented string, following
/// Nix's stripIndentation: lines holding only spaces don't count towards the
/// minimum, escapes and interpolations end a line's leading whitespace, and
/// a final line made only of spaces is removed.
fn indented_string_token(pieces: Vec<IndPiece>) -> Token {
    let mut at_start = true;
    let mut min_indent = usize::MAX;
    let mut cur_indent = 0usize;
    for piece in &pieces {
        match piece {
            IndPiece::Text(text, true) => {
                for c in text.chars() {
                    if at_start {
                        if c == ' ' {
                            cur_indent += 1;
                        } else if c == '\n' {
                            cur_indent = 0;
                        } else {
                            at_start = false;
                            min_indent = min_indent.min(cur_indent);
                        }
                    } else if c == '\n' {
                        at_start = true;
                        cur_indent = 0;
                    }
                }
            }
            _ => {
                if at_start {
                    at_start = false;
                    min_indent = min_indent.min(cur_indent);
                }
            }
        }
    }

    let mut parts: Vec<StrPart> = Vec::new();
    let mut at_start = true;
    let mut dropped = 0usize;
    let count = pieces.len();
    for (index, piece) in pieces.into_iter().enumerate() {
        match piece {
            IndPiece::Interp(src) => {
                at_start = false;
                dropped = 0;
                parts.push(StrPart::Interp(src));
            }
            IndPiece::Text(text, _) => {
                let mut out = String::new();
                for c in text.chars() {
                    if at_start {
                        if c == ' ' {
                            if dropped >= min_indent {
                                out.push(c);
                            }
                            dropped += 1;
                        } else if c == '\n' {
                            dropped = 0;
                            out.push(c);
                        } else {
                            at_start = false;
                            dropped = 0;
                            out.push(c);
                        }
                    } else {
                        out.push(c);
                        if c == '\n' {
                            at_start = true;
                        }
                    }
                }
                if index + 1 == count {
                    if let Some(p) = out.rfind('\n') {
                        if out[p + 1..].chars().all(|c| c == ' ') {
                            out.truncate(p + 1);
                        }
                    }
                }
                match parts.last_mut() {
                    Some(StrPart::Lit(prev)) => prev.push_str(&out),
                    _ => parts.push(StrPart::Lit(out)),
                }
            }
        }
    }
    parts.retain(|p| !matches!(p, StrPart::Lit(t) if t.is_empty()));
    match parts.as_slice() {
        [] => Token::Str(String::new()),
        [StrPart::Lit(only)] => Token::Str(only.clone()),
        _ => Token::InterpStr(parts),
    }
}
