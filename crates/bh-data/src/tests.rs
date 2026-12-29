use super::*;
use serde_json::json;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bh-data-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data/states")).unwrap();
        Folder(dir)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.0.join("data").join(file), text).unwrap();
    }

    fn text(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join("data").join(file)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BASE_FILE: &str = r#"# Healthy app
hosts = ["qa.example.test"]

# Two orders are enough
[[answers]]
id = "orders"
method = "GET"
path = "/v1/orders"
json = '''
[
  { "id": 7, "note": null }
]
'''

[[answers]]
id = "credit"
method = "GET"
path = "/v1/credit"
query = { client = "1042" }
json = '{ "debt": 0 }'
"#;

fn answer(id: &str, json: &str) -> Answer {
    Answer {
        id: id.into(),
        method: "GET".into(),
        path: format!("/v1/{id}"),
        query: BTreeMap::new(),
        host: None,
        body_contains: None,
        status: 200,
        json: json.into(),
        lost: false,
        delay_ms: 0,
        then: Vec::new(),
        enabled: true,
    }
}

fn as_base() -> Reply {
    Reply { status: 200, json: String::new(), lost: false, delay_ms: 0, base: true }
}

#[test]
fn a_state_only_holds_what_differs_and_resolves_over_the_base() {
    let folder = Folder::new("resolve");
    assert_eq!(load(&folder.0), Data::default());
    folder.write("base.toml", BASE_FILE);
    folder.write("states/recover.toml", "title = 'Orders recover'\ngroup = 'Orders'\n[[answers]]\nid = 'orders'\nstatus = 500\njson = '{}'\n[[answers.then]]\nbase = true\n");
    folder.write("states/extra.toml", "[[answers]]\nid = 'credit'\nenabled = false\n[[answers]]\nid = 'flags'\nmethod = 'GET'\npath = '/v1/flags'\nlost = true\n");

    let data = load(&folder.0);
    assert_eq!(data.problems, vec![]);
    assert_eq!(data.states.iter().map(|s| (s.name.as_str(), s.title.as_str(), s.changes.len())).collect::<Vec<_>>(), [("extra", "extra", 2), ("recover", "Orders recover", 1)]);

    let (hosts, base) = resolve(&folder.0, None).unwrap();
    assert_eq!(hosts, ["qa.example.test"]);
    assert_eq!(base[0].body, json!([{"id":7,"note":null}]));

    let (_, recover) = resolve(&folder.0, Some("recover")).unwrap();
    assert_eq!(recover.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["orders", "credit"]);
    assert_eq!((recover[0].status, recover[0].path.as_str(), &recover[0].then[0].body), (500, "/v1/orders", &json!([{"id":7,"note":null}])));
    assert_eq!(recover[1], base[1]);

    let (_, extra) = resolve(&folder.0, Some("extra")).unwrap();
    assert_eq!(extra.iter().map(|m| (m.id.as_str(), m.enabled, m.lost)).collect::<Vec<_>>(), [("orders", true, false), ("credit", false, false), ("flags", true, true)]);
    assert_eq!(extra[1].body, json!({"debt":0}));
}

#[test]
fn a_broken_file_names_itself_and_leaves_the_others_usable() {
    let folder = Folder::new("broken");
    folder.write("base.toml", BASE_FILE);
    let broken = [
        ("json", "[[answers]]\nid = 'orders'\njson = '{'\n", "orders: json:"),
        ("twice", "[[answers]]\nid = 'orders'\n[[answers]]\nid = 'orders'\n", "orders: this id is used twice"),
        ("unknown", "[[answers]]\nid = 'new'\njson = '1'\n", "new: needs method"),
        ("typo", "[[answers]]\nid = 'orders'\nstatsu = 500\n", "statsu"),
        ("status", "[[answers]]\nid = 'orders'\nstatus = 99\n", "orders: status"),
        ("self", "[[answers]]\nid = 'a'\nmethod = 'GET'\npath = '/a'\n[[answers.then]]\nbase = true\n", "a: then: base = true"),
    ];
    for (name, text, _) in broken {
        folder.write(&format!("states/{name}.toml"), text);
    }
    folder.write("states/fine.toml", "title = 'Fine'\n");
    let data = load(&folder.0);
    assert_eq!(data.states.len(), 1);
    assert_eq!(data.problems.len(), broken.len());
    for (name, _, expected) in broken {
        let problem = data.problems.iter().find(|p| p.file == format!("data/states/{name}.toml")).unwrap();
        assert!(problem.error.contains(expected), "{name}: {}", problem.error);
        assert!(resolve(&folder.0, Some(name)).unwrap_err().starts_with(&problem.file));
    }
    folder.write("base.toml", "hosts = 1");
    let data = load(&folder.0);
    assert_eq!((data.exists, data.states.len(), data.problems.len()), (true, 0, 1));
    assert!(resolve(&folder.0, Some("../base")).is_err());
}

#[test]
fn saving_keeps_comments_and_writes_only_the_difference() {
    let folder = Folder::new("save");
    folder.write("base.toml", BASE_FILE);
    let edited = Answer { query: [("client".to_string(), "1042".to_string())].into(), ..answer("credit", "{\n  \"debt\": 90\n}") };
    save_answer(&folder.0, None, &edited).unwrap();
    save_answer(&folder.0, None, &answer("flags", "{}")).unwrap();
    let text = folder.text("base.toml");
    assert!(text.contains("# Healthy app") && text.contains("# Two orders are enough"));
    assert!(text.contains("json = '''\n{\n  \"debt\": 90\n}\n'''"), "{text}");
    assert_eq!(load(&folder.0).base.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["orders", "credit", "flags"]);

    let name = create_state(&folder.0, "  Orders fail, then recover ", "Orders", "").unwrap();
    assert_eq!(name, "orders-fail-then-recover");
    let recover = Answer { status: 500, json: "{}".into(), then: vec![as_base()], ..load(&folder.0).base[0].clone() };
    save_answer(&folder.0, Some(&name), &recover).unwrap();
    assert_eq!(
        folder.text("states/orders-fail-then-recover.toml"),
        "title = \"Orders fail, then recover\"\ngroup = \"Orders\"\n\n[[answers]]\nid = \"orders\"\nstatus = 500\njson = \"{}\"\n\n[[answers.then]]\nbase = true\n"
    );
    assert_eq!(load(&folder.0).states[0].changes, [recover.clone()]);
    let offline = Answer { status: 200, json: String::new(), lost: true, then: vec![], ..recover };
    save_answer(&folder.0, Some(&name), &offline).unwrap();
    assert_eq!(load(&folder.0).states[0].changes, [offline]);

    assert!(remove_answer(&folder.0, None, "orders").unwrap_err().contains("Orders fail, then recover"));
    remove_answer(&folder.0, Some(&name), "orders").unwrap();
    assert!(load(&folder.0).states[0].changes.is_empty());
    remove_answer(&folder.0, None, "orders").unwrap();
    assert!(remove_answer(&folder.0, None, "orders").is_err());
    delete_state(&folder.0, &name).unwrap();
    assert!(load(&folder.0).states.is_empty());
}

#[test]
fn refuses_edits_that_would_break_a_file() {
    let folder = Folder::new("refuse");
    assert!(save_hosts(&folder.0, &[" ".into()]).is_err());
    assert!(save_hosts(&folder.0, &["https://qa.example.test".into()]).unwrap_err().contains("without https://"));
    assert!(!load(&folder.0).exists);
    save_hosts(&folder.0, &[" qa.example.test ".into()]).unwrap();
    assert_eq!(load(&folder.0).hosts, ["qa.example.test"]);

    assert!(save_answer(&folder.0, None, &answer("orders", "{")).unwrap_err().starts_with("json:"));
    assert!(save_answer(&folder.0, None, &Answer { then: vec![as_base()], ..answer("orders", "1") }).is_err());
    assert!(save_answer(&folder.0, Some("missing"), &answer("orders", "1")).is_err());
    assert!(save_answer(&folder.0, Some("../x"), &answer("orders", "1")).is_err());
    assert!(load(&folder.0).base.is_empty());

    for title in ["", "???", "Base"] {
        assert!(create_state(&folder.0, title, "", "").is_err(), "{title}");
    }
    create_state(&folder.0, "No orders", "", "").unwrap();
    assert!(create_state(&folder.0, "no ORDERS!", "", "").unwrap_err().contains("already exists"));
    assert!(delete_state(&folder.0, "../base").is_err());
    let quoted = "{\n  \"text\": \"it's '''quoted'''\"\n}";
    save_answer(&folder.0, None, &answer("quoted", quoted)).unwrap();
    assert_eq!(load(&folder.0).base[0].json, quoted);
}

#[test]
fn a_mock_survives_the_trip_to_text_and_back() {
    let mock = Mock {
        then: vec![bh_proxy::Reply { status: 200, body: json!({"id": 9007199254740993u64}), lost: false, delay_ms: 150 }, bh_proxy::Reply { status: 200, body: Value::Null, lost: true, delay_ms: 0 }],
        query: [("page".to_string(), "2".to_string())].into(),
        host: Some("api.example.test".into()),
        body_contains: Some("Ana".into()),
        enabled: false,
        ..answer("orders", r#"{"total":420.5,"note":null}"#).mock(None).unwrap()
    };
    let shown = Answer::from(&mock);
    assert!(shown.then[0].json.contains("9007199254740993"));
    assert_eq!(shown.mock(None).unwrap(), mock);
}

#[test]
fn takes_what_the_mock_form_sends() {
    let sent = json!({
        "id": "v1-orders", "method": "GET", "path": "/v1/orders", "query": {}, "host": null, "body_contains": null,
        "status": 500, "json": "{}", "lost": false, "enabled": true,
        "then": [{ "status": 200, "json": "{\"orders\": []}", "lost": false, "base": false }]
    });
    let mock = serde_json::from_value::<Answer>(sent.clone()).unwrap().mock(None).unwrap();
    assert_eq!((mock.status, &mock.then[0].body), (500, &json!({"orders": []})));
    let mut offline = sent;
    offline["json"] = json!("");
    offline["lost"] = json!(true);
    offline["then"] = json!([]);
    assert!(serde_json::from_value::<Answer>(offline).unwrap().mock(None).unwrap().lost);
}
