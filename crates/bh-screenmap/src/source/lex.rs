#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Word(String),
    Text(String),
    Punct(char),
}

const BEFORE_QUOTE: [&str; 8] = ["from", "import", "return", "case", "typeof", "in", "of", "default"];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn closing(chars: &[char], start: usize, end: char, multiline: bool) -> Option<usize> {
    let mut i = start + 1;
    let mut class = false;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '\n' if !multiline => return None,
            '[' if end == '/' => class = true,
            ']' if end == '/' => class = false,
            c if c == end && !class => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn starts_regex(previous: Option<&Token>) -> bool {
    match previous {
        None => true,
        Some(Token::Punct(c)) => "(,=:[!&|?{;+-*%^~".contains(*c),
        Some(Token::Word(word)) => word == "return" || word == "typeof",
        Some(Token::Text(_)) => false,
    }
}

pub(super) fn lex(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else if is_word(c) {
            let start = i;
            while i < chars.len() && is_word(chars[i]) {
                i += 1;
            }
            tokens.push(Token::Word(chars[start..i].iter().collect()));
        } else if c == '\'' || c == '"' {
            let glued = i > 0 && is_word(chars[i - 1]);
            let keyword = matches!(tokens.last(), Some(Token::Word(w)) if BEFORE_QUOTE.contains(&w.as_str()));
            match closing(&chars, i, c, false).filter(|_| !glued || keyword) {
                Some(end) => {
                    tokens.push(Token::Text(chars[i + 1..end].iter().collect()));
                    i = end + 1;
                }
                None => {
                    tokens.push(Token::Punct(c));
                    i += 1;
                }
            }
        } else if c == '`' {
            let end = closing(&chars, i, '`', true).unwrap_or(chars.len());
            let text: String = chars[i + 1..end].iter().collect();
            tokens.push(if text.contains("${") { Token::Punct('`') } else { Token::Text(text) });
            i = end + 1;
        } else if c == '/' && next != Some('>') && starts_regex(tokens.last()) {
            i = closing(&chars, i, '/', false).unwrap_or(i) + 1;
            tokens.push(Token::Punct('/'));
        } else {
            tokens.push(Token::Punct(c));
            i += 1;
        }
    }
    tokens
}
