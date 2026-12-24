#[derive(Debug, Clone, PartialEq)]
pub struct Ranges {
    pub device: String,
    pub max_x: f32,
    pub max_y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Touch {
    pub uptime_ms: f64,
    pub x: f32,
    pub y: f32,
    pub moved: f32,
}

const TAP_LIMIT: f32 = 0.03;

pub fn is_tap(touch: &Touch) -> bool {
    touch.moved <= TAP_LIMIT
}

fn axis_max(line: &str, code: &str) -> Option<f32> {
    let line = line.trim();
    let line = match line.split_once("):") {
        Some((head, tail)) if head.starts_with(|c: char| c.is_ascii_uppercase()) => {
            tail.trim_start()
        }
        _ => line,
    };
    let rest = line.strip_prefix(code)?.trim_start();
    let rest = rest.strip_prefix(':')?;
    let after = &rest[rest.find("max ")? + 4..];
    let number: String = after
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    number.parse().ok()
}

pub fn parse_all_ranges(output: &str) -> Vec<Ranges> {
    let mut found = Vec::new();
    let mut device: Option<String> = None;
    let mut max_x: Option<f32> = None;
    let mut max_y: Option<f32> = None;
    let mut close = |device: &Option<String>, x: Option<f32>, y: Option<f32>| {
        if let (Some(device), Some(max_x), Some(max_y)) = (device, x, y) {
            found.push(Ranges {
                device: device.clone(),
                max_x,
                max_y,
            });
        }
    };
    for line in output.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("add device") {
            close(&device, max_x, max_y);
            device = rest
                .split_once(':')
                .map(|(_, path)| path.trim().to_string());
            max_x = None;
            max_y = None;
            continue;
        }
        if let Some(value) = axis_max(line, "0035") {
            max_x = Some(value);
        } else if let Some(value) = axis_max(line, "0036") {
            max_y = Some(value);
        }
    }
    close(&device, max_x, max_y);
    found
}

pub fn parse_ranges(output: &str) -> Option<Ranges> {
    parse_all_ranges(output).into_iter().next()
}

pub enum Contact {
    Located(Touch),
    Unlocated,
}

pub struct Touches {
    parsers: Vec<Parser>,
}

impl Touches {
    pub fn new(ranges: &[Ranges]) -> Self {
        Self {
            parsers: ranges.iter().map(Parser::new).collect(),
        }
    }

    pub fn feed(&mut self, line: &str) -> Option<Touch> {
        match self.contact(line)? {
            Contact::Located(touch) => Some(touch),
            Contact::Unlocated => None,
        }
    }

    pub fn contact(&mut self, line: &str) -> Option<Contact> {
        self.parsers.iter_mut().find_map(|parser| {
            let active = parser.active;
            match parser.feed(line) {
                Some(touch) => Some(Contact::Located(touch)),
                None if active && !parser.active => Some(Contact::Unlocated),
                None => None,
            }
        })
    }
}

pub struct Parser {
    device: String,
    max_x: f32,
    max_y: f32,
    active: bool,
    started_ms: f64,
    x: Option<f32>,
    y: Option<f32>,
    start: Option<(f32, f32)>,
    moved: f32,
}

impl Parser {
    pub fn new(ranges: &Ranges) -> Self {
        Self {
            device: ranges.device.clone(),
            max_x: ranges.max_x.max(1.0),
            max_y: ranges.max_y.max(1.0),
            active: false,
            started_ms: 0.0,
            x: None,
            y: None,
            start: None,
            moved: 0.0,
        }
    }

    pub fn feed(&mut self, line: &str) -> Option<Touch> {
        let line = line.trim_start().strip_prefix('[')?;
        let (stamp, rest) = line.split_once(']')?;
        let seconds: f64 = stamp.trim().parse().ok()?;
        let (device, event) = rest.trim_start().split_once(':')?;
        if device != self.device {
            return None;
        }
        let mut parts = event.split_whitespace();
        let kind = parts.next()?;
        let code = parts.next()?;
        let value = parts.next()?;
        let uptime_ms = seconds * 1000.0;
        match (kind, code) {
            ("EV_ABS", "ABS_MT_TRACKING_ID") => {
                if value.eq_ignore_ascii_case("ffffffff") {
                    self.finish()
                } else {
                    self.begin(uptime_ms);
                    None
                }
            }
            ("EV_KEY", "BTN_TOUCH") => match value {
                "DOWN" => {
                    self.begin(uptime_ms);
                    None
                }
                "UP" => self.finish(),
                _ => None,
            },
            ("EV_ABS", "ABS_MT_POSITION_X") => {
                let raw = u32::from_str_radix(value, 16).ok()?;
                self.x = Some((raw as f32 / self.max_x).clamp(0.0, 1.0));
                self.track(uptime_ms);
                None
            }
            ("EV_ABS", "ABS_MT_POSITION_Y") => {
                let raw = u32::from_str_radix(value, 16).ok()?;
                self.y = Some((raw as f32 / self.max_y).clamp(0.0, 1.0));
                self.track(uptime_ms);
                None
            }
            _ => None,
        }
    }

    fn begin(&mut self, uptime_ms: f64) {
        if self.active {
            return;
        }
        self.active = true;
        self.started_ms = uptime_ms;
        self.moved = 0.0;
        self.start = None;
    }

    fn track(&mut self, uptime_ms: f64) {
        if !self.active {
            return;
        }
        let (Some(x), Some(y)) = (self.x, self.y) else {
            return;
        };
        match self.start {
            Some((sx, sy)) if uptime_ms != self.started_ms => {
                self.moved = self.moved.max((x - sx).abs()).max((y - sy).abs());
            }
            _ => self.start = Some((x, y)),
        }
    }

    fn finish(&mut self) -> Option<Touch> {
        if !self.active {
            return None;
        }
        self.active = false;
        let start = self.start.take().or(self.x.zip(self.y));
        let moved = self.moved;
        self.moved = 0.0;
        let (x, y) = start?;
        Some(Touch {
            uptime_ms: self.started_ms,
            x,
            y,
            moved,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = "add device 1: /dev/input/event4\n  name:     \"gpio-keys\"\n  events:\n    KEY (0001): 0074\nadd device 2: /dev/input/event1\n  name:     \"virtio_input_multi_touch_1\"\n  events:\n    KEY (0001): 0145  014a\n    ABS (0003): 0000  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n                0001  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n                002f  : value 0, min 0, max 9, fuzz 0, flat 0, resolution 0\n                0035  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n                0036  : value 0, min 0, max 32766, fuzz 0, flat 0, resolution 0\n                0039  : value 0, min 0, max 65535, fuzz 0, flat 0, resolution 0\n  input props:\n    INPUT_PROP_DIRECT\n";

    fn ranges() -> Ranges {
        parse_ranges(PROBE).unwrap()
    }

    fn line(time: &str, device: &str, kind: &str, code: &str, value: &str) -> String {
        format!("[{time:>17}] {device}: {kind:<12} {code:<20} {value}")
    }

    fn abs(time: &str, code: &str, value: &str) -> String {
        line(time, "/dev/input/event1", "EV_ABS", code, value)
    }

    fn feed_all(parser: &mut Parser, lines: &[String]) -> Vec<Touch> {
        lines.iter().filter_map(|l| parser.feed(l)).collect()
    }

    #[test]
    fn ranges_pick_the_device_with_both_axes() {
        let found = ranges();
        assert_eq!(found.device, "/dev/input/event1");
        assert_eq!(found.max_x, 32767.0);
        assert_eq!(found.max_y, 32766.0);
    }

    #[test]
    fn ranges_ignore_plain_list_lines() {
        let output = "add device 1: /dev/input/event0\n  events:\n    KEY (0001): 0031  0032  0033  0034  0035  0036\nadd device 2: /dev/input/event2\n  events:\n    ABS (0003): 0035  : value 0, min 0, max 100, fuzz 0, flat 0, resolution 0\n                0036  : value 0, min 0, max 200, fuzz 0, flat 0, resolution 0\n";
        let found = parse_ranges(output).unwrap();
        assert_eq!(found.device, "/dev/input/event2");
        assert_eq!((found.max_x, found.max_y), (100.0, 200.0));
    }

    #[test]
    fn ranges_without_touch_device_is_none() {
        assert!(
            parse_ranges("add device 1: /dev/input/event0\n  events:\n    KEY (0001): 0074\n")
                .is_none()
        );
        assert!(parse_ranges("").is_none());
    }

    #[test]
    fn tap_sequence_yields_one_touch_at_down_time() {
        let mut parser = Parser::new(&ranges());
        let touches = feed_all(
            &mut parser,
            &[
                abs("28882.375744", "ABS_MT_TRACKING_ID", "00000000"),
                abs("28882.375744", "ABS_MT_POSITION_X", "00003fe5"),
                abs("28882.375744", "ABS_MT_POSITION_Y", "0000349d"),
                line(
                    "28882.375744",
                    "/dev/input/event1",
                    "EV_SYN",
                    "SYN_REPORT",
                    "00000000",
                ),
                abs("28882.430042", "ABS_MT_TRACKING_ID", "ffffffff"),
            ],
        );
        assert_eq!(touches.len(), 1);
        let touch = &touches[0];
        assert!((touch.uptime_ms - 28882375.744).abs() < 0.01);
        assert!((touch.x - 16357.0 / 32767.0).abs() < 1e-5);
        assert!((touch.y - 13469.0 / 32766.0).abs() < 1e-5);
        assert!((touch.x - 0.4992).abs() < 1e-3);
        assert!((touch.y - 0.4110).abs() < 1e-3);
        assert_eq!(touch.moved, 0.0);
        assert!(is_tap(touch));
    }

    #[test]
    fn btn_touch_only_device() {
        let mut parser = Parser::new(&ranges());
        let key = |t: &str, v: &str| line(t, "/dev/input/event1", "EV_KEY", "BTN_TOUCH", v);
        let touches = feed_all(
            &mut parser,
            &[
                key("10.000000", "DOWN"),
                abs("10.000000", "ABS_MT_POSITION_X", "00004000"),
                abs("10.000000", "ABS_MT_POSITION_Y", "00002000"),
                key("10.050000", "UP"),
            ],
        );
        assert_eq!(touches.len(), 1);
        assert!((touches[0].uptime_ms - 10000.0).abs() < 0.01);
    }

    #[test]
    fn both_markers_yield_one_touch() {
        let mut parser = Parser::new(&ranges());
        let key = |t: &str, v: &str| line(t, "/dev/input/event1", "EV_KEY", "BTN_TOUCH", v);
        let touches = feed_all(
            &mut parser,
            &[
                abs("5.000000", "ABS_MT_TRACKING_ID", "00000003"),
                key("5.000000", "DOWN"),
                abs("5.000000", "ABS_MT_POSITION_X", "00004000"),
                abs("5.000000", "ABS_MT_POSITION_Y", "00002000"),
                abs("5.040000", "ABS_MT_TRACKING_ID", "ffffffff"),
                key("5.040000", "UP"),
            ],
        );
        assert_eq!(touches.len(), 1);
    }

    #[test]
    fn position_before_marker_in_same_frame_counts() {
        let mut parser = Parser::new(&ranges());
        let key = |t: &str, v: &str| line(t, "/dev/input/event1", "EV_KEY", "BTN_TOUCH", v);
        let touches = feed_all(
            &mut parser,
            &[
                abs("5.000000", "ABS_MT_POSITION_X", "00004000"),
                abs("5.000000", "ABS_MT_POSITION_Y", "00002000"),
                key("5.000000", "DOWN"),
                key("5.040000", "UP"),
            ],
        );
        assert_eq!(touches.len(), 1);
        assert!((touches[0].x - 0.5).abs() < 1e-3);
    }

    #[test]
    fn swipe_has_large_moved_and_is_not_a_tap() {
        let mut parser = Parser::new(&ranges());
        let touches = feed_all(
            &mut parser,
            &[
                abs("1.000000", "ABS_MT_TRACKING_ID", "00000001"),
                abs("1.000000", "ABS_MT_POSITION_X", "00004000"),
                abs("1.000000", "ABS_MT_POSITION_Y", "00004000"),
                abs("1.100000", "ABS_MT_POSITION_Y", "00002000"),
                abs("1.200000", "ABS_MT_POSITION_Y", "00003000"),
                abs("1.300000", "ABS_MT_TRACKING_ID", "ffffffff"),
            ],
        );
        assert_eq!(touches.len(), 1);
        assert!(touches[0].moved > 0.2);
        assert!((touches[0].y - 0.5).abs() < 1e-3);
        assert!(!is_tap(&touches[0]));
    }

    #[test]
    fn tap_threshold_is_three_percent() {
        let touch = |moved| Touch {
            uptime_ms: 0.0,
            x: 0.5,
            y: 0.5,
            moved,
        };
        assert!(is_tap(&touch(0.03)));
        assert!(!is_tap(&touch(0.031)));
    }

    #[test]
    fn a_release_with_no_axis_values_marks_a_gap_in_a_recording() {
        let mut touches = Touches::new(&[ranges()]);
        assert!(touches.contact(&abs("1.00", "ABS_MT_TRACKING_ID", "00000000")).is_none());
        assert!(matches!(touches.contact(&abs("1.10", "ABS_MT_TRACKING_ID", "ffffffff")), Some(Contact::Unlocated)));
        assert!(touches.contact(&abs("1.11", "ABS_MT_TRACKING_ID", "ffffffff")).is_none());
    }

    #[test]
    fn touch_without_position_is_dropped() {
        let mut parser = Parser::new(&ranges());
        let touches = feed_all(
            &mut parser,
            &[
                abs("1.000000", "ABS_MT_TRACKING_ID", "00000001"),
                abs("1.100000", "ABS_MT_TRACKING_ID", "ffffffff"),
            ],
        );
        assert!(touches.is_empty());
    }

    #[test]
    fn repeated_touch_at_the_same_spot_keeps_the_last_position() {
        let mut parser = Parser::new(&ranges());
        let touches = feed_all(
            &mut parser,
            &[
                abs("1.000000", "ABS_MT_TRACKING_ID", "00000001"),
                abs("1.000000", "ABS_MT_POSITION_X", "00004000"),
                abs("1.000000", "ABS_MT_POSITION_Y", "00004000"),
                abs("1.100000", "ABS_MT_TRACKING_ID", "ffffffff"),
                abs("2.000000", "ABS_MT_TRACKING_ID", "00000002"),
                abs("2.100000", "ABS_MT_TRACKING_ID", "ffffffff"),
                abs("3.000000", "ABS_MT_TRACKING_ID", "00000003"),
                abs("3.000000", "ABS_MT_POSITION_Y", "00002000"),
                abs("3.100000", "ABS_MT_TRACKING_ID", "ffffffff"),
            ],
        );
        assert_eq!(touches.len(), 3);
        assert_eq!((touches[1].x, touches[1].y), (touches[0].x, touches[0].y));
        assert!(is_tap(&touches[1]));
        assert!((touches[2].x - touches[0].x).abs() < 1e-6);
        assert!((touches[2].y - 0.25).abs() < 1e-3);
        assert!(is_tap(&touches[2]));
    }

    #[test]
    fn other_devices_are_ignored() {
        let mut parser = Parser::new(&ranges());
        let other =
            |code: &str, value: &str| line("1.000000", "/dev/input/event9", "EV_ABS", code, value);
        let touches = feed_all(
            &mut parser,
            &[
                other("ABS_MT_TRACKING_ID", "00000001"),
                other("ABS_MT_POSITION_X", "00004000"),
                other("ABS_MT_POSITION_Y", "00004000"),
                other("ABS_MT_TRACKING_ID", "ffffffff"),
            ],
        );
        assert!(touches.is_empty());
    }

    #[test]
    fn malformed_lines_are_ignored() {
        let mut parser = Parser::new(&ranges());
        let mut lines: Vec<String> = [
            "",
            "garbage",
            "[ abc] /dev/input/event1: EV_ABS ABS_MT_TRACKING_ID 00000001",
            "[1.0] /dev/input/event1: EV_ABS",
            "[1.0] /dev/input/event1: EV_ABS ABS_MT_POSITION_X zzzz",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        lines.extend([
            abs("3.000000", "ABS_MT_TRACKING_ID", "00000001"),
            abs("3.000000", "ABS_MT_POSITION_X", "00004000"),
            abs("3.000000", "ABS_MT_POSITION_Y", "00004000"),
            abs("3.100000", "ABS_MT_TRACKING_ID", "ffffffff"),
        ]);
        assert_eq!(feed_all(&mut parser, &lines).len(), 1);
    }

    #[test]
    fn touches_follow_whichever_touch_device_reports() {
        let probe = "add device 1: /dev/input/event11\n    ABS (0003): 0035  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n                0036  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\nadd device 2: /dev/input/event1\n    ABS (0003): 0035  : value 0, min 0, max 1000, fuzz 0, flat 0, resolution 0\n                0036  : value 0, min 0, max 2000, fuzz 0, flat 0, resolution 0\n";
        let all = parse_all_ranges(probe);
        assert_eq!(all.len(), 2);
        let mut touches = Touches::new(&all);
        let lines = [
            "[   10.000000] /dev/input/event1: EV_ABS       ABS_MT_TRACKING_ID   00000000",
            "[   10.000000] /dev/input/event1: EV_ABS       ABS_MT_POSITION_X    000001f4",
            "[   10.000000] /dev/input/event1: EV_ABS       ABS_MT_POSITION_Y    000001f4",
            "[   10.050000] /dev/input/event1: EV_ABS       ABS_MT_TRACKING_ID   ffffffff",
        ];
        let found: Vec<Touch> = lines.iter().filter_map(|l| touches.feed(l)).collect();
        assert_eq!(found.len(), 1);
        assert!((found[0].x - 0.5).abs() < 0.001);
        assert!((found[0].y - 0.25).abs() < 0.001);
    }
}
