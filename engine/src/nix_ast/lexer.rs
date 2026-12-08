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
                    while let Some(d) = self.advance() {
                        src.push(d);
                        if d == '\\' {
                            if let Some(e) = self.advance() {
                                src.push(e);
                            }
                        } else if d == '"' {
                            break;
                        }
                    }
                }
                '\'' if self.peek() == Some('\'') => {
                    src.push_str("''");
                    self.advance();
                    while let Some(d) = self.advance() {
                        src.push(d);
                        if d == '\'' && self.peek() == Some('\'') {
                            src.push('\'');
                            self.advance();
                            break;
                        }
                    }
                }
                '#' => {
                    while let Some(d) = self.advance() {
                        if d == '\n' {
                            src.push(d);
                            break;
                        }
                    }
                }
                _ => src.push(c),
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

        // Multiline string literals (''...'')
        if ch == '\'' && self.peek_next() == Some('\'') {
            self.advance(); // consume first '
            self.advance(); // consume second '
            let mut parts = Vec::new();
            let mut s = String::new();
            while let Some(c) = self.advance() {
                if c == '\'' && self.peek() == Some('\'') {
                    self.advance(); // consume second '
                    match self.peek() {
                        // ''' is an escaped ''
                        Some('\'') => {
                            self.advance();
                            s.push_str("''");
                        }
                        // ''$ is an escaped $
                        Some('$') => {
                            self.advance();
                            s.push('$');
                        }
                        // ''\x escapes x: ''\n, ''\r and ''\t are control
                        // characters and any other character stands for itself.
                        Some('\\') => {
                            self.advance();
                            match self.advance() {
                                Some('n') => s.push('\n'),
                                Some('r') => s.push('\r'),
                                Some('t') => s.push('\t'),
                                Some(other) => s.push(other),
                                None => break,
                            }
                        }
                        _ => return Ok(Self::string_token(parts, s)),
                    }
                } else if c == '$' && self.peek() == Some('{') {
                    self.advance(); // consume '{'
                    parts.push(StrPart::Lit(std::mem::take(&mut s)));
                    parts.push(StrPart::Interp(self.read_interpolation()?));
                } else {
                    s.push(c);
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
        if ch.is_alphabetic() || ch == '_' {
            let mut ident = String::new();
            while let Some(c) = self.peek() {
                // Nix identifiers match [a-zA-Z_][a-zA-Z0-9_'-]*, so primes such
                // as foldl' or acc' are part of the name.
                if c.is_alphanumeric() || c == '_' || c == '-' || c == '\'' {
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

        // Numbers
        if ch.is_numeric() {
            let mut num_str = String::new();
            while let Some(c) = self.peek() {
                if c.is_numeric() {
                    num_str.push(c);
                    self.advance();
                } else {
                    break;
                }
            }
            // A fractional part (digits after a '.') makes it a float, as
            // does an exponent after it: 9.8, 2.5e3, 1.0e-7. Without digits
            // after the '.', it is attribute selection or an error.
            let next_is_digit = |lexer: &Self, offset: usize| {
                lexer.chars.get(lexer.pos + offset).map_or(false, |c| c.is_ascii_digit())
            };
            if self.peek() == Some('.') && next_is_digit(self, 1) {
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
                if c.is_alphanumeric() || c == '.' || c == '/' || c == '-' || c == '_' {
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
                if next.is_alphanumeric() || next == '.' || next == '_' || next == '-' {
                    let mut path = String::new();
                    while let Some(c) = self.peek() {
                        if c.is_alphanumeric() || c == '.' || c == '/' || c == '-' || c == '_' || c == '+' {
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
