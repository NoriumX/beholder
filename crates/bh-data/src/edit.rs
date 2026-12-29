use crate::{file_of, load, load_base, load_state, state_files, valid_name, Answer, Reply};
use std::path::Path;
use toml_edit::{value, Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table};

fn open(dir: &Path, file: &str) -> Result<DocumentMut, String> {
    match std::fs::read_to_string(dir.join(file)) {
        Ok(text) => text.parse().map_err(|e| format!("{file}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DocumentMut::new()),
        Err(e) => Err(format!("{file}: {e}")),
    }
}

fn write(dir: &Path, file: &str, doc: &DocumentMut) -> Result<(), String> {
    let path = dir.join(file);
    let temporary = path.with_extension("toml.tmp");
    std::fs::create_dir_all(path.parent().unwrap_or(dir))
        .and_then(|_| std::fs::write(&temporary, doc.to_string()))
        .and_then(|_| std::fs::rename(&temporary, &path))
        .map_err(|e| format!("{file}: {e}"))
}

fn text(json: &str) -> Item {
    let json = json.trim();
    if json.contains('\n') && !json.contains("'''") {
        if let Ok(item) = format!("'''\n{json}\n'''").parse::<toml_edit::Value>() {
            return Item::Value(item);
        }
    }
    value(json)
}

fn put(table: &mut Table, key: &str, item: Option<Item>) {
    match item {
        Some(item) => {
            table.insert(key, item);
        }
        None => {
            table.remove(key);
        }
    }
}

fn then(replies: &[Reply]) -> Option<Item> {
    let mut tables = ArrayOfTables::new();
    for reply in replies {
        let mut table = Table::new();
        if reply.base {
            table.insert("base", value(true));
        } else {
            put(&mut table, "status", (reply.status != 200).then(|| value(i64::from(reply.status))));
            put(&mut table, "delay_ms", (reply.delay_ms > 0).then(|| value(i64::from(reply.delay_ms))));
            put(&mut table, "lost", reply.lost.then(|| value(true)));
            put(&mut table, "json", (!reply.json.trim().is_empty()).then(|| text(&reply.json)));
        }
        tables.push(table);
    }
    (!tables.is_empty()).then_some(Item::ArrayOfTables(tables))
}

fn fill(table: &mut Table, answer: &Answer, base: Option<&Answer>) {
    let new = |same: bool| base.is_none() || !same;
    let under = |pick: fn(&Answer) -> &str| base.map(pick).unwrap_or_default();
    table.insert("id", value(&answer.id));
    put(table, "method", new(answer.method == under(|b| &b.method)).then(|| value(&answer.method)));
    put(table, "path", new(answer.path == under(|b| &b.path)).then(|| value(&answer.path)));
    let query = (!answer.query.is_empty() && base.is_none_or(|b| b.query != answer.query)).then(|| {
        let mut query = InlineTable::new();
        for (name, text) in &answer.query {
            query.insert(name, text.as_str().into());
        }
        value(query)
    });
    put(table, "query", query);
    put(table, "host", answer.host.as_ref().filter(|_| base.is_none_or(|b| b.host != answer.host)).map(value));
    put(table, "body_contains", answer.body_contains.as_ref().filter(|_| base.is_none_or(|b| b.body_contains != answer.body_contains)).map(value));
    put(table, "enabled", (answer.enabled != base.is_none_or(|b| b.enabled)).then(|| value(answer.enabled)));
    put(table, "status", (answer.status != 200).then(|| value(i64::from(answer.status))));
    put(table, "delay_ms", (answer.delay_ms > 0).then(|| value(i64::from(answer.delay_ms))));
    put(table, "lost", answer.lost.then(|| value(true)));
    put(table, "json", (!answer.lost).then(|| text(&answer.json)));
    put(table, "then", then(&answer.then));
}

fn entries<'a>(doc: &'a mut DocumentMut, file: &str) -> Result<&'a mut ArrayOfTables, String> {
    doc.entry("answers")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or(format!("{file}: write each answer as [[answers]] to edit it here"))
}

fn position(list: &ArrayOfTables, id: &str) -> Option<usize> {
    list.iter().position(|t| t.get("id").and_then(Item::as_str) == Some(id))
}

pub fn save_answer(dir: &Path, state: Option<&str>, answer: &Answer) -> Result<(), String> {
    let file = file_of(state)?;
    let (_, base) = load_base(dir).map_err(|e| format!("data/base.toml: {e}"))?;
    let under = state.and_then(|_| base.iter().find(|b| b.id == answer.id));
    answer.mock(under)?;
    if let Some(name) = state {
        load_state(dir, name, &base).map_err(|e| format!("{file}: {e}"))?;
    }
    let mut doc = open(dir, &file)?;
    let list = entries(&mut doc, &file)?;
    match position(list, &answer.id) {
        Some(at) => fill(list.get_mut(at).ok_or("the answer moved, try again")?, answer, under),
        None => {
            let mut table = Table::new();
            fill(&mut table, answer, under);
            list.push(table);
        }
    }
    write(dir, &file, &doc)
}

pub fn remove_answer(dir: &Path, state: Option<&str>, id: &str) -> Result<(), String> {
    let file = file_of(state)?;
    if state.is_none() {
        let data = load(dir);
        if let Some(problem) = data.problems.first() {
            return Err(format!("{}: {}", problem.file, problem.error));
        }
        let users: Vec<String> = data.states.into_iter().filter(|s| s.changes.iter().any(|c| c.id == id)).map(|s| s.title).collect();
        if !users.is_empty() {
            return Err(format!("These states change this answer: {}. Remove it there first.", users.join(", ")));
        }
    }
    let mut doc = open(dir, &file)?;
    let list = entries(&mut doc, &file)?;
    let at = position(list, id).ok_or(format!("{file} has no answer {id}"))?;
    list.remove(at);
    write(dir, &file, &doc)
}

pub fn save_hosts(dir: &Path, hosts: &[String]) -> Result<(), String> {
    let hosts: Vec<&str> = hosts.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).collect();
    if hosts.is_empty() {
        return Err("Name at least one server, such as api.example.com.".into());
    }
    if let Some(bad) = hosts.iter().find(|h| h.contains(|c: char| c == '/' || c == ':' || c.is_whitespace())) {
        return Err(format!("{bad}: write only the server name, without https:// or a path."));
    }
    let file = file_of(None)?;
    let mut doc = open(dir, &file)?;
    doc["hosts"] = value(hosts.into_iter().collect::<Array>());
    write(dir, &file, &doc)
}

fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(60);
    out.trim_end_matches('-').into()
}

pub fn create_state(dir: &Path, title: &str, group: &str, about: &str) -> Result<String, String> {
    let title = title.trim();
    let name = slug(title);
    valid_name(&name).map_err(|_| "Use a name with letters or numbers, other than Base.")?;
    let taken = |path: &std::path::PathBuf| path.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case(&name));
    if state_files(dir).iter().any(taken) {
        return Err(format!("{name} already exists. Choose another name."));
    }
    let mut doc = DocumentMut::new();
    for (key, text) in [("title", title), ("group", group.trim()), ("about", about.trim())] {
        if !text.is_empty() {
            doc[key] = value(text);
        }
    }
    write(dir, &file_of(Some(&name))?, &doc)?;
    Ok(name)
}

pub fn delete_state(dir: &Path, name: &str) -> Result<(), String> {
    let file = file_of(Some(name))?;
    std::fs::remove_file(dir.join(&file)).map_err(|e| format!("{file}: {e}"))
}
