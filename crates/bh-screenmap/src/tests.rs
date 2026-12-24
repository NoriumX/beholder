use super::*;
use bh_core::types::{BodyCapture, HttpRequest};
use serde_json::json;

fn signal_request(host: &str, path: &str, body: Option<&str>) -> HttpRequest {
    HttpRequest {
        method: "POST".into(),
        url: format!("https://{host}{path}"),
        host: host.into(),
        path: path.into(),
        headers: vec![],
        body: body.map(|b| BodyCapture::from_bytes(b.as_bytes(), None, 1 << 20)),
        started_at: 1.0,
        routed: None,
    }
}

fn signal(events: &[(&str, f64)]) -> HttpRequest {
    let events: Vec<_> = events
        .iter()
        .map(|(title, time)| json!({"event_type": "screen_viewed", "event_properties": {"title": title}, "time": *time as u64}))
        .collect();
    let body = json!({ "api_key": "secret-key", "events": events }).to_string();
    signal_request("api2.amplitude.com", "/2/httpapi", Some(&body))
}

fn screen_at(time: f64, name: &str) -> Event {
    Event::Screen { time, name: name.into() }
}

fn seen(id: &str, kind: Kind) -> Seen {
    Seen { id: id.into(), kind, bounds: [0.1, 0.2, 0.3, 0.4] }
}

fn tap_at(time: f64, id: &str) -> Event {
    Event::Tap { time, element: seen(id, Kind::TestId) }
}

fn info(id: u64) -> SessionInfo {
    SessionInfo { id, ended_at: id + 1000, device: "emulator-5554".into() }
}

fn run(events: &[Event]) -> ScreenMap {
    observe(events, "com.test.app", &info(5000))
}

fn screen<'a>(map: &'a ScreenMap, name: &str) -> &'a Screen {
    map.screens.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no screen {name}"))
}

fn transition<'a>(map: &'a ScreenMap, from: &str, to: &str) -> Option<&'a Transition> {
    map.transitions.iter().find(|t| t.from == from && t.to == to)
}

fn taps(map: &ScreenMap, name: &str, id: &str) -> u64 {
    screen(map, name).elements.iter().find(|e| e.id == id).map_or(0, |e| e.taps)
}

fn names(map: &ScreenMap) -> Vec<&str> {
    map.screens.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn default_signal_rule_targets_amplitude_screen_views() {
    let rule = SignalRule::default();
    assert_eq!(rule.signal_host, "api2.amplitude.com");
    assert_eq!(rule.signal_path, "/2/httpapi");
    assert_eq!(rule.events, "events");
    assert_eq!(rule.type_field, "event_type");
    assert_eq!(rule.type_value, "screen_viewed");
    assert_eq!(rule.name_field, "event_properties.title");
    assert_eq!(rule.time_field, "time");
}

#[test]
fn options_default_to_recording_taps() {
    assert!(Options::default().taps);
    let parsed: Options = serde_json::from_str(r#"{"hosts":["a.test"]}"#).unwrap();
    assert!(parsed.taps);
    assert_eq!(parsed.hosts, ["a.test"]);
    let off: Options = serde_json::from_str(r#"{"taps":false}"#).unwrap();
    assert!(!off.taps);
}

#[test]
fn custom_rule_reads_dotted_fields_and_trims_names() {
    let rule = SignalRule {
        signal_host: "track.test".into(),
        signal_path: "/v1/track".into(),
        events: "payload.batch".into(),
        type_field: "meta.kind".into(),
        type_value: "view".into(),
        name_field: "screen".into(),
        time_field: "meta.at".into(),
        session_field: "meta.session".into(),
    };
    let body = json!({"payload": {"batch": [
        {"meta": {"kind": "click", "at": 10}, "screen": "IGNORED"},
        {"meta": {"kind": "view", "at": 10}, "screen": "  HOME  "},
        {"meta": {"kind": "view", "at": 11}, "screen": "   "}
    ]}})
    .to_string();
    let request = signal_request("track.test", "/v1/track", Some(&body));
    assert_eq!(signals(&request, &rule), vec![(10.0, "HOME".to_string())]);
}

#[test]
fn unreadable_or_foreign_requests_have_no_signals() {
    let rule = SignalRule::default();
    let truncated = signal_request("api2.amplitude.com", "/2/httpapi", Some(r#"{"events":[{"event_type":"screen_v"#));
    let text = signal_request("api2.amplitude.com", "/2/httpapi", Some("not json"));
    let empty = signal_request("api2.amplitude.com", "/2/httpapi", None);
    let other = signal_request("api.test", "/v1/orders", Some(r#"{"events":[]}"#));
    for request in [truncated, text, empty, other] {
        assert!(signals(&request, &rule).is_empty());
    }
}

#[test]
fn latest_screen_reads_the_newest_screen_view_of_a_signal() {
    let rule = SignalRule::default();
    let batch = signal(&[("HOME", 5.0), ("CART ", 9.0), ("PAY", 7.0)]);
    assert_eq!(latest_screen(&batch, &rule).as_deref(), Some("CART"));
    assert_eq!(latest_screen(&signal_request("api.test", "/v1/orders", None), &rule), None);
}

#[test]
fn observe_counts_a_visit_per_change_of_screen_name() {
    let map = run(&[
        screen_at(1000.0, "HOME"),
        screen_at(2000.0, "HOME"),
        screen_at(3000.0, "ROUTE"),
        screen_at(4000.0, "HOME"),
        screen_at(5000.0, "ROUTE"),
    ]);
    assert_eq!(screen(&map, "HOME").visits, 2);
    assert_eq!(screen(&map, "ROUTE").visits, 2);
    assert_eq!(transition(&map, "HOME", "ROUTE").unwrap().count, 2);
    assert_eq!(transition(&map, "ROUTE", "HOME").unwrap().count, 1);
    assert!(transition(&map, "HOME", "HOME").is_none());
}

#[test]
fn observe_records_first_and_last_seen_from_signal_times() {
    let map = run(&[screen_at(1000.0, "HOME"), screen_at(2500.0, "HOME"), screen_at(3000.0, "ROUTE"), screen_at(9000.0, "HOME")]);
    let home = screen(&map, "HOME");
    assert_eq!((home.first_seen, home.last_seen), (1000, 9000));
    let route = screen(&map, "ROUTE");
    assert_eq!((route.first_seen, route.last_seen), (3000, 3000));
}

#[test]
fn observe_orders_events_by_time_whatever_the_input_order() {
    let ordered = [screen_at(1000.0, "A"), tap_at(2000.0, "go"), screen_at(3000.0, "B")];
    let shuffled = [screen_at(3000.0, "B"), tap_at(2000.0, "go"), screen_at(1000.0, "A")];
    assert_eq!(run(&shuffled), run(&ordered));
    let map = run(&shuffled);
    assert_eq!(transition(&map, "A", "B").unwrap().via, vec![Via { element: "go".into(), count: 1 }]);
}

#[test]
fn observe_attaches_the_last_tap_within_ten_seconds_as_via() {
    let map = run(&[
        screen_at(1000.0, "A"),
        tap_at(2000.0, "first"),
        tap_at(5000.0, "second"),
        screen_at(15_000.0, "B"),
    ]);
    let found = transition(&map, "A", "B").unwrap();
    assert_eq!(found.count, 1);
    assert_eq!(found.via, vec![Via { element: "second".into(), count: 1 }]);
}

#[test]
fn observe_leaves_via_empty_when_the_tap_is_older_than_ten_seconds() {
    let map = run(&[screen_at(1000.0, "A"), tap_at(2000.0, "late"), screen_at(12_001.0, "B")]);
    let found = transition(&map, "A", "B").unwrap();
    assert_eq!(found.count, 1);
    assert!(found.via.is_empty());
}

#[test]
fn observe_counts_via_per_element_across_visits() {
    let map = run(&[
        screen_at(1000.0, "A"),
        tap_at(1500.0, "go"),
        screen_at(2000.0, "B"),
        screen_at(3000.0, "A"),
        tap_at(3500.0, "go"),
        screen_at(4000.0, "B"),
        screen_at(5000.0, "A"),
        screen_at(6000.0, "B"),
    ]);
    let found = transition(&map, "A", "B").unwrap();
    assert_eq!(found.count, 3);
    assert_eq!(found.via, vec![Via { element: "go".into(), count: 2 }]);
}

#[test]
fn observe_records_no_transition_after_a_sixty_second_gap_without_taps() {
    let map = run(&[screen_at(1000.0, "A"), screen_at(61_001.0, "B")]);
    assert!(map.transitions.is_empty());
    assert_eq!(screen(&map, "B").visits, 1);
    let edge = run(&[screen_at(1000.0, "A"), screen_at(61_000.0, "B")]);
    assert_eq!(transition(&edge, "A", "B").unwrap().count, 1);
}

#[test]
fn observe_keeps_the_transition_after_a_long_gap_when_a_tap_happened() {
    let map = run(&[screen_at(1000.0, "A"), tap_at(50_000.0, "go"), screen_at(70_000.0, "B")]);
    assert_eq!(transition(&map, "A", "B").unwrap().count, 1);
}

#[test]
fn observe_places_taps_and_snapshot_elements_on_the_current_screen() {
    let map = run(&[
        tap_at(500.0, "before"),
        screen_at(1000.0, "A"),
        Event::Snapshot { time: 1500.0, elements: vec![seen("go", Kind::TestId), seen("idle", Kind::Desc)] },
        tap_at(2000.0, "go"),
        tap_at(2500.0, "go"),
        screen_at(3000.0, "B"),
        Event::Snapshot { time: 3000.0, elements: vec![seen("back", Kind::Text)] },
        tap_at(3500.0, "back"),
    ]);
    assert_eq!(names(&map), ["A", "B"]);
    assert_eq!(taps(&map, "A", "go"), 2);
    assert_eq!(taps(&map, "B", "back"), 1);
    assert!(screen(&map, "A").elements.iter().all(|e| e.id != "before" && e.id != "back"));
    let go = screen(&map, "A").elements.iter().find(|e| e.id == "go").unwrap();
    assert_eq!(go.bounds, Some([0.1, 0.2, 0.3, 0.4]));
}

#[test]
fn observe_keeps_untapped_elements_only_when_they_have_a_test_id() {
    let map = run(&[
        screen_at(1000.0, "A"),
        Event::Snapshot {
            time: 1500.0,
            elements: vec![seen("btn_go", Kind::TestId), seen("Jane Doe", Kind::Desc), seen("555 0100", Kind::Text)],
        },
        Event::Tap { time: 2000.0, element: seen("Next", Kind::Text) },
    ]);
    let ids: Vec<&str> = screen(&map, "A").elements.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["btn_go", "Next"]);
}

#[test]
fn observe_moves_snapshots_taken_after_a_tap_to_the_screen_it_opened() {
    let map = run(&[
        screen_at(1000.0, "A"),
        Event::Snapshot { time: 1100.0, elements: vec![seen("go", Kind::TestId)] },
        tap_at(2000.0, "go"),
        Event::Snapshot { time: 2900.0, elements: vec![seen("on_b", Kind::TestId)] },
        screen_at(3500.0, "B"),
    ]);
    assert!(screen(&map, "A").elements.iter().all(|e| e.id != "on_b"));
    assert!(screen(&map, "B").elements.iter().any(|e| e.id == "on_b"));
}

#[test]
fn observe_keeps_snapshots_on_the_screen_when_the_tap_opened_nothing() {
    let map = run(&[
        screen_at(1000.0, "A"),
        tap_at(2000.0, "plus"),
        Event::Snapshot { time: 2900.0, elements: vec![seen("counter", Kind::TestId)] },
        tap_at(4000.0, "plus"),
        Event::Snapshot { time: 4900.0, elements: vec![seen("total", Kind::TestId)] },
        screen_at(20_000.0, "B"),
    ]);
    let ids: Vec<&str> = screen(&map, "A").elements.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["counter", "plus", "total"]);
    assert!(screen(&map, "B").elements.is_empty());
}

#[test]
fn observe_records_unresolved_taps_without_naming_them_as_via() {
    let map = run(&[
        screen_at(1000.0, "A"),
        tap_at(1500.0, "go"),
        Event::Miss { time: 2000.0, x: 0.25, y: 0.75 },
        Event::Miss { time: 2100.0, x: 0.25, y: 0.75 },
        screen_at(3000.0, "B"),
    ]);
    assert_eq!(screen(&map, "A").unresolved, [[0.25, 0.75]]);
    assert_eq!(transition(&map, "A", "B").unwrap().via, []);
}

#[test]
fn unresolved_taps_keep_the_twenty_most_recent_across_sessions() {
    let misses = |from: u32| -> Vec<Event> {
        std::iter::once(screen_at(1000.0, "A"))
            .chain((from..from + 15).map(|n| Event::Miss { time: 2000.0 + n as f64, x: n as f32, y: 0.0 }))
            .collect()
    };
    let map = add(session(1, &misses(0)), session(2, &misses(15)));
    let points = &screen(&map, "A").unresolved;
    assert_eq!(points.len(), 20);
    assert_eq!(points.first(), Some(&[10.0, 0.0]));
    assert_eq!(points.last(), Some(&[29.0, 0.0]));
}

#[test]
fn files_without_unresolved_taps_still_load() {
    let text = r#"{"version":2,"app":"","generatedAt":1,"screens":[{"name":"A","navigator":null,"visits":1,"firstSeen":1,"lastSeen":1,"elements":[]}],"transitions":[],"sessions":[]}"#;
    let map: ScreenMap = serde_json::from_str(text).unwrap();
    assert!(map.screens[0].unresolved.is_empty());
    assert!(!serde_json::to_string(&map).unwrap().contains("unresolved"));
}

#[test]
fn ignored_names_are_not_screens() {
    let request = signal(&[("HOME", 1000.0), ("CartEmpty", 2000.0), ("ROUTE", 3000.0)]);
    let all = signals(&request, &SignalRule::default());
    let names = |ignore: &[&str]| -> Vec<String> {
        let ignore: Vec<String> = ignore.iter().map(|name| name.to_string()).collect();
        kept(all.clone(), &ignore).into_iter().map(|(_, name)| name).collect()
    };
    assert_eq!(names(&[]), ["HOME", "CartEmpty", "ROUTE"]);
    assert_eq!(names(&[" CartEmpty "]), ["HOME", "ROUTE"]);
}

#[test]
fn observe_keeps_the_latest_bounds_of_an_element() {
    let mut moved = seen("go", Kind::TestId);
    moved.bounds = [0.5, 0.5, 0.1, 0.1];
    let map = run(&[
        screen_at(1000.0, "A"),
        tap_at(1500.0, "go"),
        Event::Tap { time: 2000.0, element: moved },
    ]);
    assert_eq!(screen(&map, "A").elements[0].bounds, Some([0.5, 0.5, 0.1, 0.1]));
}

#[test]
fn observe_builds_one_session_row_from_the_session_info() {
    let map = observe(
        &[screen_at(1000.0, "A"), tap_at(1500.0, "go"), tap_at(1600.0, "go"), screen_at(2000.0, "B")],
        "com.test.app",
        &SessionInfo { id: 777, ended_at: 9999, device: "dev".into() },
    );
    assert_eq!(map.version, 2);
    assert_eq!(map.app, "com.test.app");
    assert_eq!(map.generated_at, 9999);
    assert_eq!(
        map.sessions,
        vec![Session { id: 777, started_at: 777, ended_at: 9999, device: "dev".into(), new_screens: 2, new_taps: 1 }]
    );
    assert!(map.screens.iter().all(|s| !s.elements.iter().any(|e| e.taps == 0)));
}

fn session(id: u64, events: &[Event]) -> ScreenMap {
    observe(events, "com.test.app", &info(id))
}

fn first_session() -> ScreenMap {
    session(
        100,
        &[
            screen_at(1000.0, "A"),
            Event::Snapshot { time: 1100.0, elements: vec![seen("go", Kind::TestId), seen("other", Kind::TestId)] },
            tap_at(1500.0, "go"),
            screen_at(2000.0, "B"),
        ],
    )
}

fn second_session() -> ScreenMap {
    session(
        200,
        &[
            screen_at(5000.0, "A"),
            tap_at(5500.0, "go"),
            tap_at(5600.0, "other"),
            screen_at(6000.0, "B"),
            screen_at(7000.0, "C"),
        ],
    )
}

fn empty(app: &str) -> ScreenMap {
    ScreenMap { version: VERSION, app: app.into(), generated_at: 0, screens: vec![], transitions: vec![], sessions: vec![] }
}

#[test]
fn add_sums_visits_taps_transitions_and_via() {
    let added = add(add(empty("com.test.app"), first_session()), second_session());
    assert_eq!(screen(&added, "A").visits, 2);
    assert_eq!(screen(&added, "B").visits, 2);
    assert_eq!(screen(&added, "C").visits, 1);
    assert_eq!(taps(&added, "A", "go"), 2);
    assert_eq!(taps(&added, "A", "other"), 1);
    let found = transition(&added, "A", "B").unwrap();
    assert_eq!(found.count, 2);
    assert_eq!(found.via, vec![Via { element: "go".into(), count: 1 }, Via { element: "other".into(), count: 1 }]);
    let a = screen(&added, "A");
    assert_eq!((a.first_seen, a.last_seen), (1000, 5000));
    assert_eq!(added.sessions.iter().map(|s| s.id).collect::<Vec<_>>(), [100, 200]);
    assert_eq!(added.generated_at, 1200);
}

#[test]
fn add_recomputes_new_screens_and_taps_against_the_base() {
    let base = add(empty("com.test.app"), first_session());
    assert_eq!((base.sessions[0].new_screens, base.sessions[0].new_taps), (2, 1));
    let added = add(base, second_session());
    let row = added.sessions.iter().find(|s| s.id == 200).unwrap();
    assert_eq!(row.new_screens, 1);
    assert_eq!(row.new_taps, 1);
}

#[test]
fn add_counts_screens_that_were_only_declared_as_new() {
    let mut declared = empty("com.test.app");
    declared.screens.push(Screen { name: "A".into(), navigator: Some("Nav".into()), visits: 0, first_seen: 0, last_seen: 0, elements: vec![], read_only_ids: Default::default(), unresolved: vec![] });
    let added = add(declared, first_session());
    assert_eq!(added.sessions[0].new_screens, 2);
    assert_eq!(screen(&added, "A").navigator.as_deref(), Some("Nav"));
}

#[test]
fn adding_the_same_session_twice_over_the_same_base_is_identical() {
    let base = add(empty("com.test.app"), first_session());
    let once = add(base.clone(), second_session());
    let mut replay = base.clone();
    replay.sessions.push(second_session().sessions[0].clone());
    let twice = add(base.clone(), second_session());
    assert_eq!(once, twice);
    assert_eq!(once.sessions.len(), 2);
    let replaced = add(replay, second_session());
    assert_eq!(replaced.sessions.len(), 2);
    assert_eq!(replaced.screens, once.screens);
}

#[test]
fn add_keeps_the_latest_known_bounds() {
    let mut moved = seen("go", Kind::TestId);
    moved.bounds = [0.9, 0.9, 0.05, 0.05];
    let later = session(300, &[screen_at(9000.0, "A"), Event::Tap { time: 9100.0, element: moved }]);
    let added = add(add(empty("com.test.app"), first_session()), later);
    let go = screen(&added, "A").elements.iter().find(|e| e.id == "go").unwrap();
    assert_eq!(go.bounds, Some([0.9, 0.9, 0.05, 0.05]));
    let other = screen(&added, "A").elements.iter().find(|e| e.id == "other").unwrap();
    assert_eq!(other.bounds, Some([0.1, 0.2, 0.3, 0.4]));
}

#[test]
fn merge_unions_entries_and_keeps_the_highest_counts() {
    let previous = add(empty("com.test.app"), first_session());
    let mut next = add(add(empty("com.test.app"), first_session()), second_session());
    next.generated_at = 99;
    next.transitions[0].declared = true;
    let merged = merge(previous.clone(), next.clone());
    assert_eq!(merged.generated_at, 99);
    assert_eq!(names(&merged), ["A", "B", "C"]);
    assert_eq!(screen(&merged, "A").visits, 2);
    assert_eq!(taps(&merged, "A", "other"), 1);
    assert!(transition(&merged, "A", "B").unwrap().declared);
    assert_eq!(merged.sessions.len(), 2);
    assert_eq!(merge(merged.clone(), next), merged);
    let back = merge(merged.clone(), previous);
    assert_eq!((&back.screens, &back.transitions, &back.sessions), (&merged.screens, &merged.transitions, &merged.sessions));
    assert_eq!(merge(merged.clone(), merged.clone()), merged);
}

#[test]
fn merge_keeps_the_larger_count_instead_of_summing() {
    let one = add(empty("com.test.app"), first_session());
    let merged = merge(one.clone(), one.clone());
    assert_eq!(screen(&merged, "A").visits, 1);
    assert_eq!(taps(&merged, "A", "go"), 1);
    assert_eq!(transition(&merged, "A", "B").unwrap().via, vec![Via { element: "go".into(), count: 1 }]);
}

fn walk(path: &[(&str, Option<&str>)]) -> ScreenMap {
    let mut events = vec![screen_at(1000.0, path[0].0)];
    let mut time = 1000.0;
    for (name, element) in path.iter().skip(1) {
        time += 1000.0;
        if let Some(element) = element {
            events.push(tap_at(time - 500.0, element));
        }
        events.push(screen_at(time, name));
    }
    observe(&events, "com.test.app", &info(1))
}

#[test]
fn steps_follow_taps_and_automatic_hops_from_the_entry_screen() {
    let map = walk(&[("HOME", None), ("LIST", Some("btn_list")), ("DETAIL", None)]);
    let Navigation { steps: result, arrivals } = navigation(&map);
    assert!(!arrivals.contains_key("HOME"));
    assert_eq!(arrivals["LIST"], Arrival { from: "HOME".into(), tap: Some("btn_list".into()) });
    assert_eq!(arrivals["DETAIL"], Arrival { from: "LIST".into(), tap: None });
    assert_eq!(result["HOME"], ["launch com.test.app"]);
    assert_eq!(result["LIST"], ["launch com.test.app", "tap btn_list"]);
    assert_eq!(result["DETAIL"], ["launch com.test.app", "tap btn_list", "wait DETAIL"]);
    assert_eq!(result.len(), 3);
}

#[test]
fn steps_omit_screens_that_no_seen_transition_reaches() {
    let mut map = walk(&[("HOME", None), ("LIST", Some("btn_list"))]);
    map.screens.push(Screen { name: "ORPHAN".into(), navigator: None, visits: 1, first_seen: 90_000, last_seen: 90_000, elements: vec![], read_only_ids: Default::default(), unresolved: vec![] });
    map.screens.push(Screen { name: "DECLARED".into(), navigator: None, visits: 0, first_seen: 0, last_seen: 0, elements: vec![], read_only_ids: Default::default(), unresolved: vec![] });
    map.transitions.push(Transition { from: "HOME".into(), to: "DECLARED".into(), count: 0, declared: true, via: vec![] });
    map.screens.sort_by(|a, b| a.name.cmp(&b.name));
    let result = steps(&map);
    assert_eq!(result.keys().map(String::as_str).collect::<Vec<_>>(), ["HOME", "LIST"]);
}

#[test]
fn steps_use_the_shortest_path_and_the_most_used_element() {
    let mut map = walk(&[("HOME", None), ("MID", Some("a")), ("END", Some("b"))]);
    map.transitions.push(Transition {
        from: "HOME".into(),
        to: "END".into(),
        count: 3,
        declared: false,
        via: vec![Via { element: "x".into(), count: 1 }, Via { element: "y".into(), count: 2 }],
    });
    let result = steps(&map);
    assert_eq!(result["END"], ["launch com.test.app", "tap y"]);
}

#[test]
fn steps_launch_app_literally_when_the_app_is_unnamed() {
    let mut map = walk(&[("HOME", None)]);
    map.app = String::new();
    assert_eq!(steps(&map)["HOME"], ["launch app"]);
    assert!(steps(&empty("x")).is_empty());
}

#[test]
fn steps_start_at_the_earliest_screen_when_everything_is_reached_by_a_cycle() {
    let map = walk(&[("A", None), ("B", Some("go")), ("A", Some("back"))]);
    let result = steps(&map);
    assert_eq!(result["A"], ["launch com.test.app"]);
    assert_eq!(result["B"], ["launch com.test.app", "tap go"]);
}

#[test]
fn file_format_matches_the_contract_exactly() {
    let map = observe(
        &[
            screen_at(1000.0, "HOME"),
            Event::Snapshot { time: 1100.0, elements: vec![Seen { id: "hint".into(), kind: Kind::TestId, bounds: [0.5, 0.25, 0.5, 0.25] }] },
            Event::Miss { time: 1400.0, x: 0.25, y: 0.75 },
            Event::Tap { time: 1500.0, element: Seen { id: "go".into(), kind: Kind::TestId, bounds: [0.0, 0.0, 0.5, 0.5] } },
            Event::Tap { time: 1600.0, element: Seen { id: "Next".into(), kind: Kind::Text, bounds: [0.5, 0.5, 0.5, 0.5] } },
            screen_at(2000.0, "ROUTE"),
        ],
        "com.test.app",
        &SessionInfo { id: 50, ended_at: 60, device: "emu".into() },
    );
    assert_eq!(
        serde_json::to_value(&map).unwrap(),
        json!({
            "version": 2,
            "app": "com.test.app",
            "generatedAt": 60,
            "screens": [
                {"name": "HOME", "navigator": null, "visits": 1, "firstSeen": 1000, "lastSeen": 1000, "elements": [
                    {"id": "go", "kind": "testId", "taps": 1, "bounds": [0.0, 0.0, 0.5, 0.5]},
                    {"id": "hint", "kind": "testId", "taps": 0, "bounds": [0.5, 0.25, 0.5, 0.25]},
                    {"id": "Next", "kind": "text", "taps": 1, "bounds": [0.5, 0.5, 0.5, 0.5]}
                ], "unresolved": [[0.25, 0.75]]},
                {"name": "ROUTE", "navigator": null, "visits": 1, "firstSeen": 2000, "lastSeen": 2000, "elements": []}
            ],
            "transitions": [{"from": "HOME", "to": "ROUTE", "count": 1, "declared": false, "via": [{"element": "Next", "count": 1}]}],
            "sessions": [{"id": 50, "startedAt": 50, "endedAt": 60, "device": "emu", "newScreens": 2, "newTaps": 2}]
        })
    );
}

#[test]
fn files_reject_unknown_fields() {
    let text = r#"{"version":2,"app":"","generatedAt":1,"screens":[],"transitions":[],"sessions":[],"calls":[]}"#;
    assert!(serde_json::from_str::<ScreenMap>(text).is_err());
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bh-screenmap-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn saving_the_same_session_twice_changes_nothing() {
    let dir = scratch("twice");
    let path = dir.join("app.screenmap.json");
    let first = first_session();
    save(&path, first.clone()).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut again = first;
    again.generated_at = 12345;
    let saved = save(&path, again).unwrap();
    assert_eq!(saved.path, path);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn saving_over_a_map_merges_it() {
    let dir = scratch("merge");
    let path = dir.join("app.screenmap.json");
    save(&path, first_session()).unwrap();
    let saved = save(&path, second_session()).unwrap();
    assert_eq!(names(&saved.map), ["A", "B", "C"]);
    assert_eq!(saved.map.sessions.len(), 2);
    let written: ScreenMap = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written, saved.map);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn saving_refuses_to_replace_a_file_that_is_not_a_version_2_screen_map() {
    let dir = scratch("foreign");
    let path = dir.join("app.screenmap.json");
    for content in [
        r#"{"something":"else"}"#,
        r#"{"version":1,"app":"","generatedAt":1,"screens":[],"transitions":[]}"#,
        r#"{"version":2,"app":"","generatedAt":1,"screens":[],"transitions":[],"sessions":[],"extra":1}"#,
    ] {
        std::fs::write(&path, content).unwrap();
        let error = save(&path, first_session()).unwrap_err();
        assert!(matches!(error, SaveError::Foreign(..)), "{content}");
        assert!(error.to_string().contains("version 2"), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn saved_files_always_use_the_screenmap_extension() {
    let dir = scratch("extension");
    for (chosen, expected) in [
        ("a.screenmap.json", "a.screenmap.json"),
        ("b.json", "b.screenmap.json"),
        ("c", "c.screenmap.json"),
        ("d.screenmap", "d.screenmap.json"),
    ] {
        let saved = save(&dir.join(chosen), first_session()).unwrap();
        assert_eq!(saved.path, dir.join(expected), "{chosen}");
        assert!(saved.path.exists());
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn persist_names_files_after_the_hex_of_the_app() {
    let dir = std::path::Path::new("/maps");
    assert_eq!(persist::map_file(dir, "ab"), dir.join("6162.json"));
    assert_eq!(persist::map_file(dir, ""), dir.join("_.json"));
    assert_eq!(persist::map_file(dir, "  "), dir.join("_.json"));
}

#[test]
fn persist_round_trips_lists_and_removes_maps() {
    let dir = scratch("persist").join("nested");
    assert_eq!(persist::load(&dir, "com.b").unwrap(), None);
    assert!(persist::list(&dir).is_empty());
    persist::remove(&dir, "com.b").unwrap();

    let mut b = first_session();
    b.app = "com.b".into();
    let mut a = second_session();
    a.app = "com.a".into();
    persist::store(&dir, &b).unwrap();
    persist::store(&dir, &a).unwrap();
    assert_eq!(persist::load(&dir, "com.b").unwrap(), Some(b.clone()));
    assert_eq!(persist::list(&dir), vec![a.clone(), b.clone()]);
    assert!(std::fs::read_dir(&dir).unwrap().all(|e| e.unwrap().path().extension().unwrap() == "json"));

    std::fs::write(dir.join("zz.json"), "not json").unwrap();
    std::fs::write(dir.join("yy.json"), r#"{"version":1,"app":"x","generatedAt":1,"screens":[],"transitions":[]}"#).unwrap();
    assert_eq!(persist::list(&dir), vec![a.clone(), b.clone()]);

    persist::remove(&dir, "com.b").unwrap();
    assert_eq!(persist::load(&dir, "com.b").unwrap(), None);
    persist::remove(&dir, "com.b").unwrap();
    assert_eq!(persist::list(&dir), vec![a]);
    std::fs::remove_dir_all(dir.parent().unwrap()).ok();
}

#[test]
fn persist_load_refuses_unreadable_or_other_version_files() {
    let dir = scratch("persist-foreign");
    for content in ["not json", r#"{"version":1,"app":"x","generatedAt":1,"screens":[],"transitions":[]}"#] {
        std::fs::write(persist::map_file(&dir, "com.x"), content).unwrap();
        assert!(matches!(persist::load(&dir, "com.x"), Err(SaveError::Foreign(..))), "{content}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_session_with_taps_and_no_screen_view_maps_them_to_a_provisional_screen() {
    let map = run(&[
        Event::Snapshot { time: 900.0, elements: vec![seen("go", Kind::TestId)] },
        tap_at(1000.0, "go"),
        Event::Miss { time: 1500.0, x: 0.5, y: 0.5 },
        Event::Snapshot { time: 2000.0, elements: vec![seen("next", Kind::TestId)] },
    ]);
    assert_eq!(names(&map), [PROVISIONAL]);
    let provisional = screen(&map, PROVISIONAL);
    assert_eq!((provisional.visits, provisional.first_seen, provisional.last_seen), (1, 1000, 2000));
    assert_eq!(taps(&map, PROVISIONAL, "go"), 1);
    assert!(provisional.elements.iter().any(|e| e.id == "next"));
    assert_eq!(provisional.unresolved, [[0.5, 0.5]]);
    assert!(map.transitions.is_empty());
}

#[test]
fn no_provisional_screen_without_taps_or_once_a_screen_view_arrives() {
    let idle = run(&[Event::Snapshot { time: 900.0, elements: vec![seen("go", Kind::TestId)] }]);
    assert!(idle.screens.is_empty());
    let named = run(&[tap_at(500.0, "before"), screen_at(1000.0, "A")]);
    assert_eq!(names(&named), ["A"]);
}

fn snapshot_at(time: f64, ids: &[&str]) -> Event {
    Event::Snapshot { time, elements: ids.iter().map(|id| seen(id, Kind::TestId)).collect() }
}

fn known_map() -> ScreenMap {
    run(&[
        screen_at(100.0, "CART"),
        snapshot_at(200.0, &["checkout", "back", "promo"]),
        screen_at(300.0, "HOME"),
        snapshot_at(400.0, &["open_cart", "profile"]),
    ])
}

#[test]
fn snapshot_preserves_read_only_ids_without_creating_tap_targets() {
    let dump = ui::parse_dump(r#"<node package="com.test.app" bounds="[0,0][300,600]">
        <node resource-id="status" text="Private value" bounds="[0,30][300,80]"/>
        <node resource-id="status" bounds="[0,80][300,100]"/>
        <node content-desc="Hidden description" bounds="[0,120][300,140]"/>
        <node resource-id="android:id/title" bounds="[0,0][300,20]"/>
        <node resource-id="submit" clickable="true" bounds="[0,150][300,250]"/>
    </node>"#).unwrap();
    let shown = ui::seen(&dump);
    let map = run(&[screen_at(100.0, "REVIEW"), Event::Snapshot { time: 200.0, elements: shown.clone() }]);
    let value = serde_json::to_value(&map).unwrap();
    assert_eq!(value["screens"][0]["readOnlyIds"], serde_json::json!(["status"]));
    assert!(!value.to_string().contains("Private value"));
    assert!(!value.to_string().contains("Hidden description"));
    assert_eq!(screen(&map, "REVIEW").elements.len(), 1);
    assert_eq!(recognize(&map, &shown), None);
    let stored: ScreenMap = serde_json::from_value(value).unwrap();
    let combined = merge(stored, run(&[screen_at(300.0, "REVIEW"), snapshot_at(400.0, &["status"])]));
    assert!(serde_json::to_value(&combined).unwrap()["screens"][0].get("readOnlyIds").is_none());
    assert_eq!(screen(&combined, "REVIEW").elements.len(), 2);
}

#[test]
fn shared_controls_do_not_identify_a_guided_stage() {
    let mut known = known_map();
    let mut next = screen(&known, "CART").clone();
    next.name = "REVIEW".into();
    next.elements.retain(|element| element.id != "promo");
    known.screens.push(next);
    let mut shown = vec![seen("checkout", Kind::TestId), seen("back", Kind::TestId)];
    assert_eq!(recognize(&known, &shown), None);
    known.screens.reverse();
    assert_eq!(recognize(&known, &shown), None);
    let events = [
        snapshot_at(1000.0, &["checkout", "back"]),
        tap_at(1500.0, "checkout"),
        screen_at(2000.0, "REVIEW"),
        snapshot_at(2500.0, &["checkout", "back"]),
    ];
    let map = observe_known(&events, "com.test.app", &info(5000), Some(&known));
    assert_eq!(taps(&map, "REVIEW", "checkout"), 0);
    shown.push(seen("promo", Kind::TestId));
    assert_eq!(recognize(&known, &shown).as_deref(), Some("CART"));
}

#[test]
fn taps_before_the_first_screen_view_go_to_the_screen_recognized_from_its_elements() {
    let known = known_map();
    let events = [
        snapshot_at(1000.0, &["checkout", "back", "promo", "new_banner"]),
        tap_at(1500.0, "checkout"),
        screen_at(2000.0, "HOME"),
    ];
    let map = observe_known(&events, "com.test.app", &info(5000), Some(&known));
    assert_eq!(taps(&map, "CART", "checkout"), 1);
    let via = &transition(&map, "CART", "HOME").expect("CART -> HOME").via;
    assert_eq!(via.iter().map(|v| v.element.as_str()).collect::<Vec<_>>(), ["checkout"]);
    assert!(!names(&map).contains(&PROVISIONAL));
}

#[test]
fn a_capture_started_mid_app_names_the_first_screen_from_its_later_visit() {
    let events = [
        snapshot_at(1000.0, &["start_order", "back", "cart"]),
        tap_at(1500.0, "start_order"),
        screen_at(2000.0, "QUICK"),
        snapshot_at(2500.0, &["stepper_back", "retry"]),
        tap_at(3000.0, "stepper_back"),
        screen_at(3500.0, "CLIENT"),
        snapshot_at(4000.0, &["start_order", "back", "cart"]),
    ];
    let map = run(&events);
    assert_eq!(taps(&map, "CLIENT", "start_order"), 1);
    assert_eq!(screen(&map, "CLIENT").visits, 2);
    let via = &transition(&map, "CLIENT", "QUICK").expect("CLIENT -> QUICK").via;
    assert_eq!(via.iter().map(|v| v.element.as_str()).collect::<Vec<_>>(), ["start_order"]);
    assert_eq!(steps(&map)["QUICK"], ["launch com.test.app", "tap start_order"]);
}

#[test]
fn an_unrecognized_first_screen_keeps_the_old_behavior() {
    let known = known_map();
    let events = [snapshot_at(1000.0, &["other", "thing"]), tap_at(1500.0, "other")];
    let map = observe_known(&events, "com.test.app", &info(5000), Some(&known));
    assert_eq!(taps(&map, PROVISIONAL, "other"), 1);
    assert_eq!(recognize(&known, &[seen("checkout", Kind::TestId)]), None);
}

#[test]
fn an_app_restart_breaks_the_transition_and_names_no_via() {
    let map = run(&[
        screen_at(1000.0, "CLIENT"),
        tap_at(1500.0, "planning"),
        Event::Restart { time: 1800.0 },
        screen_at(2000.0, "SPLASH"),
    ]);
    assert!(transition(&map, "CLIENT", "SPLASH").is_none());
    assert_eq!(screen(&map, "SPLASH").visits, 1);
}

#[test]
fn app_sessions_read_every_event_with_a_session_id() {
    let body = json!({"events": [
        {"event_type": "anchor_clicked", "time": 20, "session_id": 7},
        {"event_type": "screen_viewed", "time": 10, "session_id": 7, "event_properties": {"title": "A"}},
        {"event_type": "screen_viewed", "time": 30}
    ]})
    .to_string();
    let request = signal_request("api2.amplitude.com", "/2/httpapi", Some(&body));
    assert_eq!(app_sessions(&request, &SignalRule::default()), [(10.0, 7), (20.0, 7)]);
}

fn cart_then_home_known() -> ScreenMap {
    run(&[
        screen_at(100.0, "CART"),
        snapshot_at(200.0, &["checkout", "back", "promo"]),
        screen_at(300.0, "QUICK"),
        snapshot_at(400.0, &["retry", "missions", "stepper_back"]),
    ])
}

#[test]
fn a_dialog_with_no_screen_view_does_not_fill_the_screen_below() {
    let map = run(&[
        screen_at(1000.0, "CART"),
        snapshot_at(1100.0, &["checkout", "back", "promo"]),
        tap_at(1500.0, "promo"),
        snapshot_at(2500.0, &["dialog_close", "cat_1", "cat_2"]),
        tap_at(3000.0, "cat_1"),
        snapshot_at(4000.0, &["checkout", "back", "promo", "badge"]),
    ]);
    let ids: Vec<&str> = screen(&map, "CART").elements.iter().map(|e| e.id.as_str()).collect();
    assert!(!ids.contains(&"dialog_close"), "{ids:?}");
    assert!(!ids.contains(&"cat_1"), "{ids:?}");
    assert!(ids.contains(&"badge"), "{ids:?}");
}

#[test]
fn a_saved_screen_reached_without_a_screen_view_is_entered_by_its_elements() {
    let known = cart_then_home_known();
    let events = [
        screen_at(1000.0, "CART"),
        snapshot_at(1100.0, &["checkout", "back", "promo"]),
        tap_at(1500.0, "checkout"),
        snapshot_at(2500.0, &["retry", "missions", "stepper_back"]),
        screen_at(2600.0, "QUICK"),
    ];
    let map = observe_known(&events, "com.test.app", &info(5000), Some(&known));
    let quick = transition(&map, "CART", "QUICK").expect("CART -> QUICK");
    assert_eq!(quick.count, 1);
    assert_eq!(quick.via.iter().map(|v| v.element.as_str()).collect::<Vec<_>>(), ["checkout"]);
    assert_eq!(screen(&map, "QUICK").visits, 1);
    assert!(!screen(&map, "CART").elements.iter().any(|e| e.id == "retry"));
}

#[test]
fn new_content_that_shares_most_elements_stays_on_the_screen() {
    let map = run(&[
        screen_at(1000.0, "LIST"),
        snapshot_at(1100.0, &["search", "filter", "chip", "item_0"]),
        tap_at(1500.0, "chip"),
        snapshot_at(2500.0, &["search", "filter", "chip", "item_4"]),
    ]);
    assert!(screen(&map, "LIST").elements.iter().any(|e| e.id == "item_4"));
}
