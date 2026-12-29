use super::device::{parse, tests::output, LogReader};
use super::*;

const START: f64 = 1_000_000.0;

fn request(method: &str, host: &str, path: &str, at: f64) -> HttpRequest {
    HttpRequest {
        method: method.into(),
        url: format!("https://{host}{path}"),
        host: host.into(),
        path: path.into(),
        headers: vec![],
        body: None,
        started_at: START + at,
        routed: None,
    }
}

struct Answer {
    status: u16,
    ms: u64,
    body: String,
    mime: &'static str,
    headers: Vec<Header>,
    wire: Option<u64>,
}

impl Default for Answer {
    fn default() -> Self {
        Answer { status: 200, ms: 100, body: "{}".into(), mime: "application/json", headers: vec![], wire: None }
    }
}

#[derive(Default)]
struct Session {
    recorder: Recorder,
    id: u64,
}

impl Session {
    fn call(&mut self, serial: &str, path: &str, at: f64, answer: Answer) -> u64 {
        self.id += 1;
        let host = if path.starts_with("/img") || path.starts_with("/video") { "cdn.dev" } else { "api.dev" };
        self.recorder.started(self.id, &request("GET", host, path, at), Some(serial), None);
        self.answer(at, answer);
        self.id
    }

    fn answer(&mut self, at: f64, answer: Answer) {
        let mut body = BodyCapture::from_bytes(answer.body.as_bytes(), Some(answer.mime.into()), 1 << 20);
        body.wire_size = answer.wire.map(|n| n as _).or(body.wire_size);
        let response = HttpResponse {
            status: answer.status,
            headers: answer.headers,
            body: Some(body),
            ended_at: START + at + answer.ms as f64,
        };
        let timing = Timing { ttfb_ms: Some(answer.ms / 2), download_ms: Some(answer.ms / 2), total_ms: Some(answer.ms) };
        self.recorder.completed(self.id, &response, &timing);
    }

    fn ok(&mut self, path: &str, at: f64, ms: u64) -> u64 {
        self.call("emu", path, at, Answer { ms, ..Answer::default() })
    }

    fn screens(&mut self, serial: &str, marks: &[(f64, &str)]) {
        self.id += 1;
        let marks = marks.iter().map(|(at, name)| (START + at, name.to_string())).collect();
        self.recorder.started(self.id, &request("POST", "track.dev", "/batch", 0.0), Some(serial), Some(marks));
        self.answer(0.0, Answer::default());
    }

    fn report(&self, query: Query) -> Report {
        self.recorder.report(&query).unwrap()
    }

    fn kinds(&self) -> Vec<String> {
        self.report(Query::default()).findings.into_iter().map(|f| f.kind).collect()
    }
}

#[test]
fn an_empty_session_gives_an_empty_report() {
    let report = Recorder::default().report(&Query { series: true, ..Query::default() }).unwrap();
    assert_eq!((report.network.count, report.started_at), (0, 0.0));
    assert!(report.network.latency.is_none() && report.app.is_none() && report.findings.is_empty());
}

#[test]
fn percentiles_use_the_nearest_rank() {
    let mut s = Session::default();
    (1..=100).for_each(|n| {
        s.ok("/a", n as f64 * 10.0, n * 10);
    });
    let latency = s.report(Query::default()).network.latency.unwrap();
    assert_eq!((latency.p50, latency.p95, latency.p99, latency.max), (500, 950, 990, 1000));
}

#[test]
fn a_repeated_answer_is_counted_once() {
    let mut s = Session::default();
    let id = s.call("emu", "/a", 0.0, Answer { status: 500, ..Answer::default() });
    s.recorder.failed(id, START + 5.0);
    let report = s.report(Query::default());
    assert_eq!((report.session.failed, report.session.wire_bytes_in), (1, 2));
}

#[test]
fn an_instant_answer_still_counts_as_in_flight() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 0);
    s.ok("/b", 500.0, 0);
    assert_eq!(s.report(Query::default()).network.peak_in_flight, 1);
}

#[test]
fn streams_and_failures_stay_out_of_the_latency() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 100);
    s.call("emu", "/events", 0.0, Answer { ms: 60_000, mime: "text/event-stream", ..Answer::default() });
    s.recorder.started(50, &request("GET", "api.dev", "/down", 10.0), Some("emu"), None);
    s.recorder.failed(50, START + 30.0);
    let network = s.report(Query::default()).network;
    assert_eq!(network.latency.unwrap().max, 100);
    assert_eq!((network.answers.none, network.answers.success, network.failed), (1, 2, 1));
}

#[test]
fn a_device_is_found_by_name_or_serial() {
    let mut s = Session::default();
    s.recorder.name_device("emu", "Pixel_9");
    s.ok("/a", 0.0, 10);
    s.call("other", "/b", 0.0, Answer::default());
    let count = |device: &str| s.report(Query { device: Some(device.into()), ..Query::default() }).network.count;
    assert_eq!((count("Pixel_9"), count("emu"), count("other"), count("gone")), (1, 1, 1, 0));
    assert_eq!(s.report(Query::default()).network.count, 2);
}

#[test]
fn clearing_forgets_the_session_but_not_the_device_names() {
    let mut s = Session::default();
    s.recorder.name_device("emu", "Pixel_9");
    s.ok("/a", 0.0, 10);
    s.recorder.clear();
    assert_eq!(s.recorder.totals(), SessionTotals::default());
    s.ok("/a", 0.0, 10);
    assert_eq!(s.report(Query::default()).devices[0].name, "Pixel_9");
}

#[test]
fn a_range_narrows_the_numbers_and_keeps_the_whole_series() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 10);
    s.ok("/b", 5_000.0, 10);
    let report = s.report(Query { range: Some((4_000.0, 6_000.0)), series: true, ..Query::default() });
    assert_eq!((report.network.count, report.network.slowest[0].path.as_str()), (1, "/b"));
    assert_eq!(report.series.unwrap().heat.iter().flatten().sum::<u32>(), 2);
    assert_eq!(s.report(Query { last_ms: Some(1_000.0), ..Query::default() }).network.count, 1);
}

#[test]
fn in_flight_counts_requests_that_overlap() {
    let mut s = Session::default();
    (0..4).for_each(|n| {
        s.ok(&format!("/a{n}"), n as f64, 500);
    });
    s.ok("/later", 9_000.0, 100);
    let report = s.report(Query { series: true, ..Query::default() });
    assert_eq!(report.network.peak_in_flight, 4);
    let series = report.series.unwrap();
    assert_eq!((series.in_flight[0], series.in_flight[60]), (4, 0));
}

#[test]
fn screens_split_the_session_and_load_until_the_network_is_quiet() {
    let mut s = Session::default();
    s.screens("emu", &[(0.0, "HOME"), (10_000.0, "CART"), (20_000.0, "HOME")]);
    s.ok("/feed", 100.0, 400);
    s.ok("/banner", 600.0, 300);
    s.ok("/late", 5_000.0, 300);
    s.ok("/cart", 10_200.0, 800);
    s.ok("/feed", 20_100.0, 100);
    s.ok("/end", 24_000.0, 1_000);
    let report = s.report(Query::default());
    assert_eq!(report.visits.len(), 3);
    let home = report.screens.iter().find(|s| s.screen == "HOME").unwrap();
    let cart = report.screens.iter().find(|s| s.screen == "CART").unwrap();
    assert_eq!((home.visits, home.time_ms, home.requests_per_visit), (2, 15_000.0, 2.5));
    assert_eq!((home.loaded_ms, cart.loaded_ms), (Some(900.0), Some(1_000.0)));
    let cart = s.report(Query { screen: Some("CART".into()), ..Query::default() });
    assert_eq!((cart.network.count, cart.ranges), (1, vec![(10_000.0, 20_000.0)]));
    let missing = s.recorder.report(&Query { screen: Some("PAY".into()), ..Query::default() });
    assert_eq!(missing.unwrap_err(), "no visits to PAY in this session; screens seen: CART, HOME");
}

#[test]
fn screen_batches_ahead_of_the_host_keep_the_last_visit_and_their_spacing() {
    let mut s = Session::default();
    s.ok("/feed", 0.0, 20);
    let post = request("POST", "track.dev", "/batch", 4_000.0);
    let marks = vec![(START + 1_181.0, "Home".into()), (START + 4_181.0, "Details".into())];
    s.id += 1;
    s.recorder.started(s.id, &post, Some("emu"), Some(marks.clone()));
    s.answer(4_000.0, Answer { ms: 2, ..Answer::default() });
    let report = s.report(Query::default());
    assert_eq!(report.visits.len(), 2);
    assert_eq!((report.visits[0].from, report.visits[1].from), (1_000.0, 4_000.0));
    assert_eq!(report.visits[1].to, 4_002.0);
    let details = Query { screen: Some("Details".into()), ..Query::default() };
    assert_eq!(s.report(details).network.count, 1);
    s.recorder.started(3, &request("POST", "track.dev", "/batch", 6_000.0), Some("emu"), Some(marks));
    assert_eq!(s.report(Query::default()).visits.len(), 2);
}

#[test]
fn an_instant_final_screen_is_visible_without_extending_other_requests() {
    let mut s = Session::default();
    s.ok("/feed", 0.0, 20);
    s.recorder.started(2, &request("POST", "track.dev", "/batch", 2_000.0), Some("emu"),
        Some(vec![(START + 2_000.0, "Done".into())]));
    let report = s.report(Query::default());
    assert_eq!(report.visits[0].from, 2_000.0);
    assert_eq!(report.visits[0].to, 2_001.0);
    assert_eq!(report.length_ms, 2_001.0);
}

#[test]
fn the_app_section_follows_the_device_clock() {
    let mut s = Session::default();
    let ahead = 3_600_000.0;
    s.ok("/a", 0.0, 100);
    let read = |at: f64, ticks: [u64; 3], pss: u64, frames: (u64, u64)| {
        parse(START + at, "com.shop", &output((START + at + ahead) / 1000.0, ticks, pss, frames, "5ms=1")).unwrap()
    };
    s.recorder.reading("emu", read(0.0, [100, 40, 60], 200, (100, 0)));
    s.recorder.reading("emu", read(2_000.0, [200, 60, 140], 300, (150, 5)));
    let clock = (START + 1_000.0 + ahead) / 1000.0;
    let line = format!("{clock:.3} 1 1 I ActivityTaskManager: Displayed com.shop/.Main: +640ms");
    s.recorder.app_event("emu", LogReader::default().read(&line).unwrap());
    let app = s.report(Query { series: true, ..Query::default() }).app.unwrap();
    assert_eq!((app.package.as_str(), app.samples), ("com.shop", 2));
    let cpu = app.cpu.unwrap();
    assert_eq!((cpu.average, cpu.threads[0].name.as_str(), cpu.threads[0].percent), (50.0, "JS", 40.0));
    assert_eq!(app.memory.unwrap().peak, 300 * 1024);
    let frames = app.frames.unwrap();
    assert_eq!((frames.total, frames.late), (50, 5));
    assert_eq!((app.starts[0].ms, app.starts[0].at.round()), (640, 1_000.0));
}

fn reading(at: f64, clock: f64, pss: u64, frames: (u64, u64)) -> Reading {
    parse(START + at, "com.shop", &output((START + at + clock) / 1000.0, [100, 40, 60], pss, frames, "5ms=1")).unwrap()
}

fn first_visit(clocks: &[f64], mark: f64) -> f64 {
    let mut s = Session::default();
    s.ok("/a", 0.0, 100);
    s.ok("/a", 90_000.0, 100);
    for (n, clock) in clocks.iter().enumerate() {
        s.recorder.reading("emu", reading(n as f64 * 2_500.0, *clock, 200, (0, 0)));
    }
    s.screens("emu", &[(50_000.0 + mark, "HOME")]);
    s.report(Query::default()).visits[0].from
}

#[test]
fn a_slow_reading_does_not_move_the_device_clock() {
    assert_eq!(first_visit(&[-300.0, -315.0, 900.0, 2_000.0, 6_000.0], -315.0), 50_000.0);
}

#[test]
fn a_device_clock_that_moved_is_followed() {
    let mut clocks = vec![-2_000.0; 3];
    clocks.extend([-315.0; 8]);
    assert_eq!(first_visit(&clocks, -315.0), 50_000.0);
    assert_eq!(first_visit(&[0.0, 3_600_000.0], 3_600_000.0), 50_000.0);
}

#[test]
fn earlier_screens_keep_the_clock_they_were_seen_with() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 100);
    s.recorder.reading("emu", reading(0.0, 0.0, 200, (0, 0)));
    s.screens("emu", &[(1_000.0, "HOME")]);
    s.recorder.reading("emu", reading(20_000.0, 3_600_000.0, 200, (0, 0)));
    s.screens("emu", &[(3_621_000.0, "CART")]);
    s.ok("/b", 30_000.0, 100);
    let visits: Vec<_> = s.report(Query::default()).visits.into_iter().map(|v| (v.screen, v.from)).collect();
    assert_eq!(visits, [("HOME".to_string(), 1_000.0), ("CART".to_string(), 21_000.0)]);
}

#[test]
fn memory_never_mixes_exact_and_shared_readings() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 100);
    for (n, pss) in [0, 200, 300, 0].into_iter().enumerate() {
        s.recorder.reading("emu", reading(n as f64 * 2_500.0, 0.0, pss, (0, 0)));
    }
    let report = s.report(Query { series: true, ..Query::default() });
    let memory = report.app.unwrap().memory.unwrap();
    assert_eq!((memory.lowest, memory.peak, memory.last), (200 * 1024, 300 * 1024, 300 * 1024));
    assert!(memory.exact);
    assert_eq!(report.series.unwrap().memory.into_iter().flatten().max(), Some(300 * 1024));
}

#[test]
fn a_few_frames_give_no_late_percentage() {
    let share = |frames: (u64, u64)| {
        let mut s = Session::default();
        s.ok("/a", 0.0, 100);
        s.recorder.reading("emu", reading(0.0, 0.0, 200, (0, 0)));
        s.screens("emu", &[(0.0, "HOME")]);
        s.recorder.reading("emu", reading(2_500.0, 0.0, 200, frames));
        s.ok("/a", 5_000.0, 100);
        s.report(Query::default()).screens[0].late_frames
    };
    assert_eq!((share((5, 3)), share((60, 3))), (None, Some(5.0)));
}

#[test]
fn several_devices_together_have_no_app_section() {
    let mut s = Session::default();
    s.ok("/a", 0.0, 10);
    s.call("other", "/b", 0.0, Answer::default());
    s.recorder.app_note("emu", "No app in front.");
    let all = s.report(Query::default());
    assert!(all.app.is_none() && all.app_note.unwrap().starts_with("Choose one device"));
    let one = s.report(Query { device: Some("emu".into()), ..Query::default() });
    assert_eq!(one.app_note.as_deref(), Some("No app in front."));
}

#[test]
fn identical_requests_at_the_same_time_are_duplicates() {
    let mut s = Session::default();
    for n in 0..3 {
        s.ok("/me", n as f64 * 1_300.0, 200);
        s.ok("/me", n as f64 * 1_300.0 + 20.0, 200);
    }
    let report = s.report(Query::default());
    assert_eq!((report.findings[0].kind.as_str(), report.findings[0].avoidable_requests), ("duplicate", 3));
}

#[test]
fn a_steady_rhythm_is_polling_and_an_uneven_one_is_not() {
    let mut s = Session::default();
    (0..8).for_each(|n| {
        s.ok("/inbox", n as f64 * 5_000.0, 50);
    });
    let finding = s.report(Query::default()).findings.remove(0);
    assert_eq!(finding.title, "/inbox is polled every 5 seconds");
    assert_eq!(finding.avoidable_requests, 7);
    let mut s = Session::default();
    (0..5).chain(20..25).for_each(|n| {
        s.ok("/inbox", n as f64 * 5_000.0, 50);
    });
    assert_eq!(s.report(Query::default()).findings.remove(0).title, "/inbox is polled every 5 seconds");
    let mut s = Session::default();
    [0.0, 900.0, 7_000.0, 7_900.0, 19_000.0, 21_000.0, 40_000.0, 41_000.0].iter().for_each(|at| {
        s.ok("/inbox", *at, 50);
    });
    assert!(s.kinds().is_empty());
}

#[test]
fn the_same_body_again_is_a_refetch() {
    let image = |age: Option<&str>| Answer {
        body: "x".repeat(20_000),
        mime: "image/webp",
        headers: age.map(|v| Header { name: "cache-control".into(), value: v.into() }).into_iter().collect(),
        ..Answer::default()
    };
    let title = |age: Option<&str>| {
        let mut s = Session::default();
        [0.0, 2_000.0, 9_000.0, 11_000.0].iter().for_each(|at| {
            s.call("emu", "/hero.webp", *at, image(age));
        });
        let finding = s.report(Query::default()).findings.remove(0);
        assert_eq!((finding.kind.as_str(), finding.avoidable_bytes), ("refetch", 60_000));
        finding.title
    };
    assert_eq!(title(Some("max-age=600")), "/hero.webp downloads again despite its cache headers");
    assert_eq!(title(None), "/hero.webp downloads the same body again");
}

#[test]
fn one_call_per_item_is_a_burst() {
    let mut s = Session::default();
    (0..12).for_each(|n| {
        s.ok(&format!("/products/{n}"), n as f64 * 10.0, 200);
    });
    let finding = s.report(Query::default()).findings.remove(0);
    assert_eq!((finding.kind.as_str(), finding.path.as_str()), ("burst", "/products/:id"));
    assert_eq!(finding.avoidable_requests, 11);
}

#[test]
fn plain_text_and_repeated_failures_are_reported() {
    let mut s = Session::default();
    let gzip = Header { name: "Content-Encoding".into(), value: "gzip".into() };
    s.call("emu", "/feed", 0.0, Answer { body: "a".repeat(40_000), ..Answer::default() });
    s.call("emu", "/small", 0.0, Answer { body: "a".repeat(40_000), headers: vec![gzip], ..Answer::default() });
    for n in 0..3 {
        s.call("emu", "/flags", n as f64 * 700.0, Answer { status: 404, ..Answer::default() });
    }
    let findings = s.report(Query::default()).findings;
    assert_eq!((findings[0].kind.as_str(), findings[0].path.as_str()), ("uncompressed", "/feed"));
    assert_eq!((findings[0].avoidable_bytes, findings[0].estimated), (30_000, true));
    assert_eq!(findings[1].title, "/flags always fails with 404");
    assert_eq!(findings.len(), 2);
}

#[test]
fn old_rows_leave_but_the_totals_stay() {
    let mut s = Session::default();
    (0..MAX_ROWS + 5).for_each(|n| {
        s.ok("/a", n as f64, 10);
    });
    let report = s.report(Query::default());
    assert_eq!((report.kept, report.session.count as usize), (MAX_ROWS, MAX_ROWS + 5));
}

#[test]
fn paths_fold_ids_and_keep_names() {
    assert_eq!(fold_path("/v2/products/8841?x=1"), "/v2/products/:id");
    assert_eq!(fold_path("/img/4411.webp"), "/img/:id.webp");
    assert_eq!(fold_path("/u/0f8fad5b-d9cb-469f-a165-70867728950e/cart"), "/u/:id/cart");
    assert_eq!(fold_path("/files/0123456789abcdef01"), "/files/:id");
    assert_eq!(fold_path("/v2/feed"), "/v2/feed");
    assert_eq!(fold_path("/"), "/");
}

#[test]
fn max_age_counts_only_when_the_response_may_be_kept() {
    let with = |value: &str| max_age(&[Header { name: "Cache-Control".into(), value: value.into() }]);
    assert_eq!(with("public, max-age=600"), Some(600));
    assert_eq!(with("max-age=0"), None);
    assert_eq!(with("no-store, max-age=600"), None);
    assert_eq!(max_age(&[]), None);
}

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/features/metrics/report.fixture.json");
const DEMO_SERIAL: &str = "emulator-5554";
const DEMO_VISITS: [(f64, &str); 18] = [
    (0.0, "HOME"), (31.0, "CATALOG"), (48.0, "PRODUCT_LIST"), (92.0, "PRODUCT"), (121.0, "CART"), (150.0, "HOME"),
    (184.0, "SEARCH"), (226.0, "PRODUCT_LIST"), (268.0, "PRODUCT"), (290.0, "PROFILE"), (322.0, "HOME"), (349.0, "SEARCH"),
    (411.0, "PRODUCT_LIST"), (452.0, "PRODUCT"), (478.0, "CART"), (503.0, "CHECKOUT"), (548.0, "HOME"), (579.0, "PROFILE"),
];

fn demo() -> Session {
    let mut seed = 20_261_228u64;
    let mut roll = move |from: f64, to: f64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        from + (to - from) * ((seed >> 33) as f64 / (1u64 << 31) as f64)
    };
    let mut s = Session::default();
    s.recorder.name_device(DEMO_SERIAL, "Pixel_9_Pro");
    let gzip = || vec![Header { name: "content-encoding".into(), value: "gzip".into() }];
    let json = |ms: f64, size: usize, salt: f64| Answer {
        ms: ms as u64,
        body: format!("{salt}{}", "a".repeat(size)),
        headers: gzip(),
        wire: Some(size as u64 / 4),
        ..Answer::default()
    };
    let mut calls: Vec<(f64, String, Answer)> = Vec::new();
    (0..120).for_each(|n| calls.push((n as f64 * 5_000.0 + 1_200.0 + roll(0.0, 60.0), "/v2/cart".into(), json(60.0 + roll(0.0, 40.0), 2_100, 1.0))));
    for (at, screen) in DEMO_VISITS.map(|(at, screen)| (at * 1_000.0 + 40.0, screen)) {
        let slow = if (330_000.0..430_000.0).contains(&at) { 6.0 } else { 1.0 };
        (0..3).for_each(|n| calls.push((at + n as f64 * 18.0, "/v2/me".into(), json(70.0 + roll(0.0, 60.0), 3_400, 2.0))));
        (0..14).for_each(|_| {
            let image = Answer {
                ms: roll(30.0, 160.0) as u64,
                body: "i".repeat(84_000),
                mime: "image/webp",
                headers: vec![Header { name: "cache-control".into(), value: "max-age=86400".into() }],
                ..Answer::default()
            };
            calls.push((at + roll(250.0, 1_300.0), format!("/img/{}.webp", roll(0.0, 90.0) as u32), image));
        });
        match screen {
            "HOME" => {
                calls.push((at + 90.0, "/v2/feed".into(), json(roll(170.0, 420.0), 64_000, at)));
                calls.push((at + 130.0, "/v2/stories".into(), Answer { status: 404, ms: 41, ..Answer::default() }));
            }
            "CATALOG" | "PRODUCT_LIST" => {
                let plain = Answer { ms: roll(480.0, 760.0) as u64, body: "c".repeat(428_000), ..Answer::default() };
                calls.push((at + 60.0, "/v2/catalog".into(), plain));
                let from = roll(100.0, 900.0) as u32;
                (0..24).for_each(|n| {
                    calls.push((at + 700.0 + n as f64 * 16.0, format!("/v2/products/{}", from + n), json(roll(70.0, 190.0), 9_200, n as f64)));
                });
            }
            "SEARCH" => (0..9).for_each(|n| {
                let status = if slow > 1.0 && n % 2 == 0 { 503 } else { 200 };
                calls.push((at + n as f64 * 3_100.0, format!("/v2/search?q={n}"), Answer { status, ..json(roll(190.0, 420.0) * slow, 18_000, n as f64) }));
            }),
            "PRODUCT" => {
                let video = Answer { ms: roll(1_300.0, 2_900.0) as u64, body: "v".repeat(900_000), mime: "video/mp4", ..Answer::default() };
                calls.push((at + 900.0, format!("/video/{}.mp4", at as u32), video));
            }
            _ => calls.push((at + 80.0, "/v2/account".into(), json(roll(120.0, 260.0), 4_200, at))),
        }
    }
    calls.sort_by(|a, b| a.0.total_cmp(&b.0));
    s.screens(DEMO_SERIAL, &DEMO_VISITS.map(|(at, name)| (at * 1_000.0, name)));
    calls.into_iter().for_each(|(at, path, answer)| {
        s.call(DEMO_SERIAL, &path, at, answer);
    });

    let (mut main, mut js, mut render, mut total, mut late) = (100.0, 100.0, 50.0, 0u64, 0u64);
    for n in 0..240 {
        let at = n as f64 * 2_500.0;
        let opening = DEMO_VISITS.iter().any(|(from, _)| (0.0..3_000.0).contains(&(at - from * 1_000.0)));
        let lists = DEMO_VISITS.iter().filter(|(from, name)| *name == "PRODUCT_LIST" && from * 1_000.0 < at).count();
        main += roll(4.0, 14.0) + if opening { 60.0 } else { 0.0 };
        js += roll(6.0, 24.0) + if opening { 140.0 } else { 0.0 };
        render += roll(4.0, 12.0) + if opening { 30.0 } else { 0.0 };
        total += 90;
        late += if opening { roll(9.0, 24.0) } else { roll(0.0, 2.4) } as u64;
        let memory = 212_000 + lists as u64 * 14_000 + roll(0.0, 26_000.0) as u64;
        let histogram = format!("8ms={} 16ms={} 34ms={late} 250ms={}", total * 7 / 10, total * 3 / 10 - late, late / 60);
        let text = output((START + at) / 1000.0, [(main + js + render) as u64, main as u64, js as u64], memory, (total, late), &histogram)
            .replace("@memory", &format!("513 (RenderThread) S 1 2 3 4 5 6 7 8 9 10 {} 0 0 0 0 0 1 0 77 0 9 9\n@memory", render as u64));
        s.recorder.reading(DEMO_SERIAL, parse(START + at, "com.shop.app", &text).unwrap());
    }
    let mut log = LogReader::default();
    let clock = |at: f64| format!("{:.3} 1 1", (START + at) / 1000.0);
    for line in [
        format!("{} I ActivityManager: Start proc 500:com.shop.app/u0a1 for next-top-activity {{x}}", clock(100.0)),
        format!("{} I ActivityTaskManager: Displayed com.shop.app/.MainActivity for user 0: +1s840ms", clock(1_900.0)),
        format!("{} E ReactNativeJS: TypeError: Cannot read property 'price' of undefined", clock(269_300.0)),
        format!("{} E ReactNativeJS: Possible unhandled promise rejection: Request failed with status 503", clock(355_100.0)),
        format!("{} I ActivityTaskManager: Displayed com.shop.app/.MainActivity for user 0: +420ms", clock(503_000.0)),
    ] {
        log.read(&line).into_iter().for_each(|event| s.recorder.app_event(DEMO_SERIAL, event));
    }
    s
}

#[test]
fn the_view_fixture_matches_the_report() {
    let report = demo().report(Query { series: true, ..Query::default() });
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(DEMO, serde_json::to_string(&report).unwrap() + "\n").unwrap();
    }
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(DEMO).unwrap()).unwrap();
    let now: serde_json::Value = serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap();
    assert!(saved == now, "run UPDATE_FIXTURES=1 cargo test -p bh-agent the_view_fixture");
}

#[test]
fn cache_evidence_separates_revalidation_redirects_and_repeated_bytes() {
    let mut s = Session::default();
    let img = || Answer {
        mime: "image/png", body: "picture".into(), wire: Some(600_000),
        headers: vec![Header { name: "Cache-Control".into(), value: "public, max-age=60".into() }],
        ..Answer::default()
    };
    s.call("emu", "/img/a.png?v=one", 0.0, img());
    let latest = s.call("emu", "/img/a.png?v=one", 200.0, img());
    s.call("emu", "/img/a.png?v=two", 500.0, img());
    s.call("elsewhere", "/img/a.png?v=one", 550.0, img());
    s.call("emu", "/img/a.png?v=one", 800.0, Answer { status: 304, body: String::new(), ..Answer::default() });
    s.call("emu", "/redirect", 900.0, Answer { status: 302, ..Answer::default() });
    s.ok("/items", 1200.0, 50);
    let n = s.report(Query::default()).network;
    assert_eq!((n.answers.revalidated, n.answers.redirect, n.cacheable.part, n.cacheable.of), (1, 1, 4, 5));
    let asset = n.assets.iter().find(|a| a.id == latest).unwrap();
    assert_eq!((asset.downloads, asset.revalidated, asset.repeated_bytes, asset.max_age), (2, 1, 600_000, Some(60)));
    assert_eq!((asset.path.as_str(), asset.mime.as_str()), ("/img/a.png","image/png"));
    assert_eq!(n.assets.iter().filter(|a| a.policy == "missing").count(), 1);
    assert_eq!(n.assets.iter().map(|a| a.repeated_bytes).sum::<u64>(), 600_000);
    assert!(!serde_json::to_string(&n).unwrap().contains("?v="));
}

#[test]
fn a_later_success_needs_the_same_device_and_url_and_a_finished_get() {
    let mut s = Session::default();
    let failed = || Answer { status: 503, ..Answer::default() };
    let id = s.call("emu", "/preview?q=a", 0.0, failed());
    s.call("second", "/preview?q=a", 250.0, Answer::default());
    s.ok("/preview?q=b", 300.0, 30);
    let retry = s.ok("/preview?q=a", 400.0, 30);
    s.call("emu", "/overlap", 500.0, failed());
    s.ok("/overlap", 550.0, 100);
    s.call("emu", "/expired", 800.0, failed());
    s.ok("/expired", 10_000.0, 100);
    let n = s.report(Query::default()).network;
    assert_eq!(n.failed, 3);
    assert_eq!((n.failures[0].id, n.failures[0].status, n.failures[0].retry_id, n.failures[0].retry_status), (id, 503, Some(retry), Some(200)));
    assert!(n.failures.iter().skip(1).all(|failure| failure.retry_id.is_none()));
    let slice = s.report(Query { range: Some((0.0, 350.0)), ..Query::default() });
    assert!(slice.network.failures[0].retry_id.is_none());
}

#[test]
fn no_store_and_incomplete_or_overlapping_images_are_not_cache_savings() {
    let mut s = Session::default();
    for at in [0.0, 300.0] {
        for (path, name, value) in [("/private", "Cache-Control", "no-store"), ("/validate", "ETag", "example")] {
            s.call("emu", path, at, Answer { headers: vec![Header { name: name.into(), value: value.into() }], ..Answer::default() });
        }
        s.call("emu", "/large", at, Answer { body: "x".repeat(1_100_000), ..Answer::default() });
    }
    s.ok("/parallel", 0.0, 200);
    s.ok("/parallel", 50.0, 200);
    let assets = s.report(Query::default()).network.assets;
    assert!(assets.iter().any(|a| a.policy == "no-store" && a.repeated_bytes == 0));
    assert!(assets.iter().any(|a| a.policy == "validate"));
    assert!(!assets.iter().any(|a| a.repeated_bytes != 0 && a.path != "/validate"));
}

#[test]
fn build_labels_only_survive_a_single_known_lab_build() {
    let mut s = Session::default();
    s.recorder.lab_build("emu", "example", "1.0", 2);
    s.ok("/items", 0.0, 20);
    let build = s.report(Query::default()).build.unwrap();
    assert_eq!((build.package.as_str(), build.version.as_str(), build.code), ("example", "1.0", 2));
    s.recorder.lab_build("emu", "example", "2.0", 3);
    s.ok("/items", 200.0, 20);
    assert!(s.report(Query::default()).build.is_none());
    s.recorder.clear();
    assert!(s.report(Query::default()).build.is_none());
}
