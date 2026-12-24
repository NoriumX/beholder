use super::lex::Token;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub(super) enum Value {
    Literal(String),
    Reference(Vec<String>),
}

pub(super) struct Declaration {
    pub name: Value,
    pub component: Option<String>,
}

#[derive(Default)]
pub(super) struct Facts {
    pub imports: HashMap<String, (String, String)>,
    pub reexports: HashMap<String, (String, String)>,
    pub exports: HashMap<String, String>,
    pub stars: Vec<String>,
    pub declared: HashSet<String>,
    pub constants: HashMap<String, String>,
    pub screens: Vec<Declaration>,
    pub calls: Vec<Value>,
}

fn word(tokens: &[Token], at: usize) -> Option<&str> {
    match tokens.get(at) {
        Some(Token::Word(w)) => Some(w),
        _ => None,
    }
}

fn text(tokens: &[Token], at: usize) -> Option<&str> {
    match tokens.get(at) {
        Some(Token::Text(t)) => Some(t),
        _ => None,
    }
}

fn is(tokens: &[Token], at: usize, punct: char) -> bool {
    tokens.get(at) == Some(&Token::Punct(punct))
}

fn depth_change(token: &Token) -> i32 {
    match token {
        Token::Punct('{' | '(' | '[') => 1,
        Token::Punct('}' | ')' | ']') => -1,
        _ => 0,
    }
}

fn value(tokens: &[Token], at: usize) -> Option<(Value, usize)> {
    if let Some(literal) = text(tokens, at) {
        return Some((Value::Literal(literal.into()), at + 1));
    }
    let mut path = vec![word(tokens, at)?.to_string()];
    let mut next = at + 1;
    while is(tokens, next, '.') {
        path.push(word(tokens, next + 1)?.to_string());
        next += 2;
    }
    Some((Value::Reference(path), next))
}

fn specifiers(tokens: &[Token], open: usize) -> (Vec<(String, String)>, usize) {
    let mut list = Vec::new();
    let mut i = open + 1;
    while i < tokens.len() && !is(tokens, i, '}') {
        if word(tokens, i) == Some("type") && word(tokens, i + 1).is_some_and(|w| w != "as") {
            i += 1;
        }
        let Some(name) = word(tokens, i) else {
            i += 1;
            continue;
        };
        if word(tokens, i + 1) == Some("as") {
            if let Some(alias) = word(tokens, i + 2) {
                list.push((name.to_string(), alias.to_string()));
                i += 3;
                continue;
            }
        }
        list.push((name.to_string(), name.to_string()));
        i += 1;
    }
    (list, i + 1)
}

fn import(tokens: &[Token], at: usize, facts: &mut Facts) {
    let mut i = at + 1;
    if word(tokens, i) == Some("type") && word(tokens, i + 1) != Some("from") {
        i += 1;
    }
    let mut bound = Vec::new();
    while i < tokens.len() {
        if word(tokens, i) == Some("from") {
            if let Some(module) = text(tokens, i + 1) {
                for (imported, local) in bound {
                    facts.imports.insert(local, (module.to_string(), imported));
                }
            }
            return;
        }
        if is(tokens, i, '{') {
            let (list, next) = specifiers(tokens, i);
            bound.extend(list);
            i = next;
        } else if let Some(name) = word(tokens, i) {
            bound.push(("default".to_string(), name.to_string()));
            i += 1;
        } else if is(tokens, i, ',') {
            i += 1;
        } else {
            return;
        }
    }
}

fn export(tokens: &[Token], at: usize, facts: &mut Facts) {
    let i = at + 1;
    if is(tokens, i, '*') {
        if let (Some("from"), Some(module)) = (word(tokens, i + 1), text(tokens, i + 2)) {
            facts.stars.push(module.to_string());
        }
    } else if is(tokens, i, '{') {
        let (list, next) = specifiers(tokens, i);
        let module = (word(tokens, next) == Some("from")).then(|| text(tokens, next + 1)).flatten();
        for (local, exported) in list {
            match module {
                Some(module) => {
                    facts.reexports.insert(exported, (module.to_string(), local));
                }
                None => {
                    facts.exports.insert(exported, local);
                }
            }
        }
    } else if word(tokens, i) == Some("default") {
        let mut named = i + 1;
        while matches!(word(tokens, named), Some("async" | "function" | "class")) {
            named += 1;
        }
        if let Some(name) = word(tokens, named) {
            facts.exports.insert("default".to_string(), name.to_string());
        }
    }
}

fn members(tokens: &[Token], open: usize, owner: &str, separator: char, facts: &mut Facts) {
    let mut depth = 0;
    for i in open..tokens.len() {
        depth += depth_change(&tokens[i]);
        if depth == 0 {
            return;
        }
        let starts = is(tokens, i - 1, '{') || is(tokens, i - 1, ',');
        if depth != 1 || !starts || !is(tokens, i + 1, separator) {
            continue;
        }
        let key = word(tokens, i).or_else(|| text(tokens, i));
        if let (Some(key), Some(literal)) = (key, text(tokens, i + 2)) {
            facts.constants.insert(format!("{owner}.{key}"), literal.to_string());
        }
    }
}

fn assignment(tokens: &[Token], from: usize) -> Option<usize> {
    let mut depth = 0;
    for i in from..tokens.len().min(from + 60) {
        depth += depth_change(&tokens[i]);
        if depth == 0 && is(tokens, i, '=') && !is(tokens, i + 1, '>') {
            return Some(i);
        }
        if depth < 0 || (depth == 0 && is(tokens, i, ';')) {
            return None;
        }
    }
    None
}

fn binding(tokens: &[Token], at: usize, kind: &str, facts: &mut Facts) {
    let Some(name) = word(tokens, at + 1) else { return };
    facts.declared.insert(name.to_string());
    match kind {
        "enum" if is(tokens, at + 2, '{') => members(tokens, at + 2, name, '=', facts),
        "const" => {
            let Some(equals) = assignment(tokens, at + 2) else { return };
            if let Some(literal) = text(tokens, equals + 1) {
                facts.constants.insert(name.to_string(), literal.to_string());
            } else if is(tokens, equals + 1, '{') {
                members(tokens, equals + 1, name, ':', facts);
            }
        }
        _ => {}
    }
}

fn screen(tokens: &[Token], at: usize, facts: &mut Facts) {
    let Some((Value::Reference(tag), mut i)) = value(tokens, at + 1) else { return };
    if tag.len() < 2 || tag.last().map(String::as_str) != Some("Screen") {
        return;
    }
    let (mut name, mut component) = (None, None);
    let mut depth = 0;
    while i < tokens.len() && !(depth == 0 && is(tokens, i, '>')) {
        if depth == 0 && is(tokens, i + 1, '=') {
            let braced = is(tokens, i + 2, '{');
            let start = if braced { i + 3 } else { i + 2 };
            let whole = value(tokens, start).filter(|(_, end)| !braced || is(tokens, *end, '}'));
            match (word(tokens, i), whole) {
                (Some("name"), Some((found, _))) => name = Some(found),
                (Some("component"), Some((Value::Reference(path), _))) if path.len() == 1 => {
                    component = path.into_iter().next();
                }
                _ => {}
            }
        }
        depth += depth_change(&tokens[i]);
        i += 1;
    }
    if let Some(name) = name {
        facts.screens.push(Declaration { name, component });
    }
}

fn call(tokens: &[Token], at: usize, facts: &mut Facts) {
    let mut open = at + 1;
    if is(tokens, open, '<') {
        let mut angles = 0;
        while open < tokens.len().min(at + 40) {
            angles += i32::from(is(tokens, open, '<')) - i32::from(is(tokens, open, '>'));
            open += 1;
            if angles == 0 {
                break;
            }
        }
    }
    if !is(tokens, open, '(') {
        return;
    }
    let mut argument = open + 1;
    if is(tokens, argument, '{') && word(tokens, argument + 1) == Some("name") && is(tokens, argument + 2, ':') {
        argument += 3;
    }
    if let Some((target, end)) = value(tokens, argument) {
        if is(tokens, end, ',') || is(tokens, end, ')') || is(tokens, end, '}') {
            facts.calls.push(target);
        }
    }
}

pub(super) fn parse(tokens: &[Token]) -> Facts {
    let mut facts = Facts::default();
    for at in 0..tokens.len() {
        if is(tokens, at, '<') {
            screen(tokens, at, &mut facts);
            continue;
        }
        match word(tokens, at) {
            Some("import") => import(tokens, at, &mut facts),
            Some("export") => export(tokens, at, &mut facts),
            Some(kind @ ("const" | "enum" | "let" | "var" | "function" | "class")) => {
                binding(tokens, at, kind, &mut facts)
            }
            Some("navigate" | "push" | "replace") => call(tokens, at, &mut facts),
            _ => {}
        }
    }
    facts
}
