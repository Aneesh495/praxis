// Praxis Execution Engine
// Evaluator: POSIX Extended Regular Expressions for builtins.match / split

/// A compiled POSIX extended regular expression, matched by backtracking.
/// Supports alternation, groups, `. ^ $`, bracket expressions (ranges,
/// negation, `[:class:]`), `* + ?` and `{m}`, `{m,}`, `{m,n}` intervals.
pub struct Regex {
    root: Node,
    groups: usize,
}

/// Capture positions (char offsets) for each group, `None` if it did not take part.
pub type Captures = Vec<Option<(usize, usize)>>;

enum Node {
    Char(char),
    Any,
    Class { items: Vec<ClassItem>, negated: bool },
    Start,
    End,
    Group(Box<Node>, usize),
    Alt(Vec<Node>),
    Concat(Vec<Node>),
    Repeat { node: Box<Node>, min: usize, max: Option<usize> },
}

enum ClassItem {
    Range(char, char),
    Named(fn(char) -> bool),
}

impl Node {
    fn single_char_match(&self, c: char) -> Option<bool> {
        match self {
            Node::Char(x) => Some(*x == c),
            Node::Any => Some(true),
            Node::Class { items, negated } => {
                let hit = items.iter().any(|it| match it {
                    ClassItem::Range(lo, hi) => *lo <= c && c <= *hi,
                    ClassItem::Named(f) => f(c),
                });
                Some(hit != *negated)
            }
            _ => None,
        }
    }
}

struct Parser<'a> {
    chars: &'a [char],
    pos: usize,
    groups: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn parse_alt(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_concat()?);
        }
        Ok(if branches.len() == 1 { branches.pop().unwrap() } else { Node::Alt(branches) })
    }

    fn parse_concat(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            items.push(self.parse_quantifiers(atom)?);
        }
        Ok(Node::Concat(items))
    }

    fn parse_atom(&mut self) -> Result<Node, String> {
        let c = self.peek().unwrap();
        self.pos += 1;
        match c {
            '.' => Ok(Node::Any),
            '^' => Ok(Node::Start),
            '$' => Ok(Node::End),
            '(' => {
                self.groups += 1;
                let index = self.groups - 1;
                let inner = self.parse_alt()?;
                if self.peek() != Some(')') {
                    return Err("unmatched '('".to_string());
                }
                self.pos += 1;
                Ok(Node::Group(Box::new(inner), index))
            }
            '[' => self.parse_bracket(),
            '\\' => match self.peek() {
                Some(e) => {
                    self.pos += 1;
                    Ok(Node::Char(e))
                }
                None => Err("trailing backslash".to_string()),
            },
            '*' | '+' | '?' | '{' => Err(format!("'{}' has nothing to repeat", c)),
            other => Ok(Node::Char(other)),
        }
    }

    fn parse_quantifiers(&mut self, mut atom: Node) -> Result<Node, String> {
        loop {
            let (min, max) = match self.peek() {
                Some('*') => (0, None),
                Some('+') => (1, None),
                Some('?') => (0, Some(1)),
                Some('{') => {
                    self.pos += 1;
                    let (min, max) = self.parse_interval()?;
                    if matches!(atom, Node::Start | Node::End) {
                        return Err("anchor cannot be repeated".to_string());
                    }
                    atom = Node::Repeat { node: Box::new(atom), min, max };
                    continue;
                }
                _ => return Ok(atom),
            };
            self.pos += 1;
            if matches!(atom, Node::Start | Node::End) {
                return Err("anchor cannot be repeated".to_string());
            }
            atom = Node::Repeat { node: Box::new(atom), min, max };
        }
    }

    fn parse_number(&mut self) -> Option<usize> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.pos == start {
            None
        } else {
            self.chars[start..self.pos].iter().collect::<String>().parse().ok()
        }
    }

    fn parse_interval(&mut self) -> Result<(usize, Option<usize>), String> {
        let bad = || "invalid '{...}' interval".to_string();
        let min = self.parse_number().ok_or_else(bad)?;
        let max = if self.peek() == Some(',') {
            self.pos += 1;
            self.parse_number()
        } else {
            Some(min)
        };
        if self.peek() != Some('}') {
            return Err(bad());
        }
        self.pos += 1;
        if matches!(max, Some(m) if m < min) {
            return Err(bad());
        }
        Ok((min, max))
    }

    fn parse_bracket(&mut self) -> Result<Node, String> {
        let unterminated = || "unterminated '['".to_string();
        let mut negated = false;
        if self.peek() == Some('^') {
            negated = true;
            self.pos += 1;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().ok_or_else(unterminated)?;
            if c == ']' && !first {
                self.pos += 1;
                break;
            }
            first = false;
            if c == '[' && self.chars.get(self.pos + 1) == Some(&':') {
                let rest: String = self.chars[self.pos + 2..].iter().collect();
                let end = rest.find(":]").ok_or_else(unterminated)?;
                let name = &rest[..end];
                let f: fn(char) -> bool = match name {
                    "alpha" => |c| c.is_ascii_alphabetic(),
                    "digit" => |c| c.is_ascii_digit(),
                    "alnum" => |c| c.is_ascii_alphanumeric(),
                    "upper" => |c| c.is_ascii_uppercase(),
                    "lower" => |c| c.is_ascii_lowercase(),
                    "space" => |c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'),
                    "blank" => |c| c == ' ' || c == '\t',
                    "punct" => |c| c.is_ascii_punctuation(),
                    "xdigit" => |c| c.is_ascii_hexdigit(),
                    "cntrl" => |c| c.is_ascii_control(),
                    "print" => |c| c.is_ascii_graphic() || c == ' ',
                    "graph" => |c| c.is_ascii_graphic(),
                    other => return Err(format!("unknown character class '[:{}:]'", other)),
                };
                items.push(ClassItem::Named(f));
                self.pos += 2 + name.chars().count() + 2;
                continue;
            }
            self.pos += 1;
            let lo = c;
            if self.peek() == Some('-') && matches!(self.chars.get(self.pos + 1), Some(&n) if n != ']') {
                let hi = self.chars[self.pos + 1];
                self.pos += 2;
                if hi < lo {
                    return Err("invalid range in '[...]'".to_string());
                }
                items.push(ClassItem::Range(lo, hi));
            } else {
                items.push(ClassItem::Range(lo, lo));
            }
        }
        Ok(Node::Class { items, negated })
    }
}

type Cont<'k> = &'k mut dyn FnMut(usize, &mut Captures) -> bool;

/// Backtracking recurses once per matched atom, so a long input against a
/// repeated group needs a deep stack. Matches run on a thread with a large
/// stack, and past this depth the match is abandoned with an error instead
/// of overflowing.
const MAX_DEPTH: usize = 400_000;

/// Stack size for the thread that runs a match (see `run_match`).
pub const MATCH_STACK_BYTES: usize = 512 << 20;

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TOO_DEEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Regex {
    pub fn new(pattern: &str) -> Result<Regex, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut p = Parser { chars: &chars, pos: 0, groups: 0 };
        let root = p.parse_alt()?;
        if p.pos != chars.len() {
            return Err("unmatched ')'".to_string());
        }
        Ok(Regex { root, groups: p.groups })
    }

    /// Matches the whole of `text` (as `builtins.match` does) and returns the
    /// capture groups, or `None` if it does not match.
    pub fn full_match(&self, text: &[char]) -> Result<Option<Captures>, String> {
        TOO_DEEP.with(|t| t.set(false));
        let result = self.match_at(text, 0, true).map(|(caps, _)| caps);
        if TOO_DEEP.with(|t| t.get()) {
            return Err("input too long for this regular expression (backtracking limit)".to_string());
        }
        Ok(result)
    }

    fn match_at(&self, text: &[char], start: usize, to_end: bool) -> Option<(Captures, usize)> {
        let mut caps: Captures = vec![None; self.groups];
        let mut result = None;
        let mut k = |end: usize, caps: &mut Captures| {
            if to_end && end != text.len() {
                return false;
            }
            result = Some((caps.clone(), end));
            true
        };
        if m(&self.root, text, start, &mut caps, &mut k) {
            result
        } else {
            None
        }
    }
}

/// Compiles `pattern` and matches it against the whole of `text` on a
/// thread with a large stack (the stack is reserved, not committed, so this
/// is cheap).
pub fn run_match(pattern: &str, text: &str) -> Result<Option<Vec<Option<String>>>, String> {
    let re = Regex::new(pattern).map_err(|e| format!("invalid regular expression '{}': {}", pattern, e))?;
    let chars: Vec<char> = text.chars().collect();
    let worker = std::thread::Builder::new()
        .stack_size(MATCH_STACK_BYTES)
        .spawn(move || {
            re.full_match(&chars).map(|found| {
                found.map(|caps| {
                    caps.into_iter()
                        .map(|c| c.map(|(s, e)| chars[s..e].iter().collect()))
                        .collect()
                })
            })
        })
        .map_err(|e| format!("cannot start regex worker: {}", e))?;
    worker.join().map_err(|_| "regex worker panicked".to_string())?
}

/// Matches found by `Regex::split`: start, end and captures of each, in order.
pub type SplitMatches = Vec<(usize, usize, Captures)>;

impl Regex {
    /// The longest match starting exactly at `start` (POSIX leftmost-longest),
    /// optionally requiring it to be non-empty. Among equally long matches
    /// the first one found keeps its captures.
    fn longest_at(&self, text: &[char], start: usize, non_empty: bool) -> Option<(Captures, usize)> {
        let mut caps: Captures = vec![None; self.groups];
        let mut best: Option<(Captures, usize)> = None;
        let mut k = |end: usize, caps: &mut Captures| {
            if (!non_empty || end > start) && best.as_ref().map_or(true, |(_, e)| end > *e) {
                best = Some((caps.clone(), end));
            }
            // Keep exploring for a longer match unless this one already
            // reaches the end of the text.
            end == text.len()
        };
        m(&self.root, text, start, &mut caps, &mut k);
        best
    }

    /// All matches in `text`, walked the way Nix's builtins.split walks
    /// them with std::sregex_iterator: each match is the leftmost-longest one
    /// from the current position, and after an empty match the next one must
    /// be non-empty at the same position or start further on.
    pub fn find_all(&self, text: &[char]) -> Result<SplitMatches, String> {
        TOO_DEEP.with(|t| t.set(false));
        let mut found = Vec::new();
        let mut pos = 0;
        let mut prev_empty = false;
        loop {
            let mut next = None;
            if prev_empty {
                match self.longest_at(text, pos, true) {
                    Some((caps, end)) => next = Some((pos, end, caps)),
                    None => pos += 1,
                }
            }
            if next.is_none() {
                next = (pos..=text.len()).find_map(|s| self.longest_at(text, s, false).map(|(caps, end)| (s, end, caps)));
            }
            if TOO_DEEP.with(|t| t.get()) {
                return Err("input too long for this regular expression (backtracking limit)".to_string());
            }
            match next {
                None => break,
                Some((start, end, caps)) => {
                    prev_empty = start == end;
                    pos = end;
                    found.push((start, end, caps));
                }
            }
        }
        Ok(found)
    }
}

/// One step of builtins.split: the text before a match and the match's groups.
pub type SplitPart = (String, Vec<Option<String>>);

/// Compiles `pattern` and splits `text` at every match, returning the
/// (text before, groups) pair for each match and the text after the last
/// one. Runs on the large-stack worker thread, like `run_match`.
pub fn run_split(pattern: &str, text: &str) -> Result<(Vec<SplitPart>, String), String> {
    let re = Regex::new(pattern).map_err(|e| format!("invalid regular expression '{}': {}", pattern, e))?;
    let chars: Vec<char> = text.chars().collect();
    let worker = std::thread::Builder::new()
        .stack_size(MATCH_STACK_BYTES)
        .spawn(move || {
            let slice = |s: usize, e: usize| -> String { chars[s..e].iter().collect() };
            let matches = re.find_all(&chars)?;
            let mut last_end = 0;
            let mut parts = Vec::new();
            for (start, end, caps) in matches {
                let groups = caps.into_iter().map(|c| c.map(|(s, e)| slice(s, e))).collect();
                parts.push((slice(last_end, start), groups));
                last_end = end;
            }
            Ok((parts, slice(last_end, chars.len())))
        })
        .map_err(|e| format!("cannot start regex worker: {}", e))?;
    worker.join().map_err(|_| "regex worker panicked".to_string())?
}

fn m(node: &Node, text: &[char], pos: usize, caps: &mut Captures, k: Cont) -> bool {
    let depth = DEPTH.with(|d| d.get());
    if depth >= MAX_DEPTH || TOO_DEEP.with(|t| t.get()) {
        TOO_DEEP.with(|t| t.set(true));
        return false;
    }
    DEPTH.with(|d| d.set(depth + 1));
    let matched = m_inner(node, text, pos, caps, k);
    DEPTH.with(|d| d.set(depth));
    matched
}

fn m_inner(node: &Node, text: &[char], pos: usize, caps: &mut Captures, k: Cont) -> bool {
    match node {
        Node::Start => pos == 0 && k(pos, caps),
        Node::End => pos == text.len() && k(pos, caps),
        Node::Char(_) | Node::Any | Node::Class { .. } => match text.get(pos) {
            Some(&c) if node.single_char_match(c) == Some(true) => k(pos + 1, caps),
            _ => false,
        },
        Node::Group(inner, index) => {
            let index = *index;
            m(inner, text, pos, caps, &mut |end, caps: &mut Captures| {
                let saved = caps[index];
                caps[index] = Some((pos, end));
                if k(end, caps) {
                    return true;
                }
                caps[index] = saved;
                false
            })
        }
        Node::Alt(branches) => branches.iter().any(|b| m(b, text, pos, caps, k)),
        Node::Concat(items) => concat(items, text, pos, caps, k),
        Node::Repeat { node: inner, min, max } => {
            // Greedy loop without recursion for single-character atoms, so
            // `.*` over a long string does not grow the stack.
            if inner.single_char_match(' ').is_some() {
                let limit = max.unwrap_or(usize::MAX);
                let mut n = 0;
                while n < limit && pos + n < text.len() && inner.single_char_match(text[pos + n]) == Some(true) {
                    n += 1;
                }
                while n >= *min {
                    if k(pos + n, caps) {
                        return true;
                    }
                    if n == 0 {
                        break;
                    }
                    n -= 1;
                }
                return false;
            }
            repeat(inner, *min, *max, 0, text, pos, caps, k)
        }
    }
}

fn concat(items: &[Node], text: &[char], pos: usize, caps: &mut Captures, k: Cont) -> bool {
    match items.split_first() {
        None => k(pos, caps),
        Some((first, rest)) => m(first, text, pos, caps, &mut |p, caps: &mut Captures| concat(rest, text, p, caps, k)),
    }
}

#[allow(clippy::too_many_arguments)]
fn repeat(node: &Node, min: usize, max: Option<usize>, count: usize, text: &[char], pos: usize, caps: &mut Captures, k: Cont) -> bool {
    if max.map_or(true, |mx| count < mx) {
        let more = m(node, text, pos, caps, &mut |p, caps: &mut Captures| {
            // An iteration that consumed nothing cannot make progress.
            if p == pos && count >= min {
                return false;
            }
            repeat(node, min, max, count + 1, text, p, caps, k)
        });
        if more {
            return true;
        }
    }
    count >= min && k(pos, caps)
}
