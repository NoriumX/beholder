use crate::{Kind, Seen};

#[derive(Debug, Clone, PartialEq)]
pub struct UiElement {
    pub id: String,
    pub kind: Kind,
    pub bounds: [f32; 4],
    pub clickable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dump {
    pub package: String,
    pub elements: Vec<UiElement>,
}

const MAX_LABEL: usize = 40;

struct Node {
    package: String,
    text: String,
    resource_id: String,
    description: String,
    clickable: bool,
    rect: [i32; 4],
}

impl Node {
    fn area(&self) -> i64 {
        i64::from(self.rect[2] - self.rect[0]) * i64::from(self.rect[3] - self.rect[1])
    }

    fn contains(&self, inner: &Node) -> bool {
        self.rect[0] <= inner.rect[0]
            && self.rect[1] <= inner.rect[1]
            && self.rect[2] >= inner.rect[2]
            && self.rect[3] >= inner.rect[3]
    }

    fn label(&self) -> Option<(String, Kind)> {
        let description = clip(&self.description);
        if !description.is_empty() {
            return Some((description, Kind::Desc));
        }
        let text = clip(&self.text);
        if !text.is_empty() {
            return Some((text, Kind::Text));
        }
        None
    }

    fn identity(&self) -> Option<(String, Kind)> {
        if !self.resource_id.is_empty() && !self.resource_id.starts_with("android:id/") {
            return Some((self.resource_id.clone(), Kind::TestId));
        }
        self.label()
    }
}

fn clip(value: &str) -> String {
    value.trim().chars().take(MAX_LABEL).collect()
}

fn decode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let decoded = tail
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| entity(&tail[1..end]).map(|c| (c, end + 1)));
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &tail[used..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

pub(crate) fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag;
    loop {
        rest = rest.trim_start();
        let Some(eq) = rest.find('=') else { break };
        let name = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let body = &after[1..];
        let Some(end) = body.find(quote) else { break };
        out.push((name, decode(&body[..end])));
        rest = &body[end + 1..];
    }
    out
}

pub(crate) fn parse_rect(value: &str) -> Option<[i32; 4]> {
    let numbers: Vec<i32> = value
        .split(|c: char| !(c.is_ascii_digit() || c == '-'))
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match numbers[..] {
        [x1, y1, x2, y2] => Some([x1, y1, x2, y2]),
        _ => None,
    }
}

pub(crate) fn tag_end(source: &str) -> usize {
    let mut quote: Option<char> = None;
    for (at, c) in source.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return at,
            None => {}
        }
    }
    source.len()
}

fn nodes(xml: &str) -> Vec<Node> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<node") {
        let after = &rest[at + 5..];
        if !after.starts_with(|c: char| c.is_whitespace()) {
            rest = after;
            continue;
        }
        let end = tag_end(after);
        let mut node = Node {
            package: String::new(),
            text: String::new(),
            resource_id: String::new(),
            description: String::new(),
            clickable: false,
            rect: [0; 4],
        };
        let mut rect = None;
        for (name, value) in attributes(&after[..end]) {
            match name.as_str() {
                "package" => node.package = value,
                "text" => node.text = value,
                "resource-id" => node.resource_id = value,
                "content-desc" => node.description = value,
                "clickable" => node.clickable = value == "true",
                "bounds" => rect = parse_rect(&value),
                _ => {}
            }
        }
        if let Some(rect) = rect {
            node.rect = rect;
            out.push(node);
        }
        rest = &after[end.min(after.len())..];
    }
    out
}

const SYSTEM_UI: &str = "com.android.systemui";

pub fn parse_dump(xml: &str) -> Option<Dump> {
    let all = nodes(xml);
    let largest = all.iter().filter(|node| node.package != SYSTEM_UI).map(Node::area).max()?;
    let root = all.iter().find(|node| node.package != SYSTEM_UI && node.area() == largest)?;
    let width = (root.rect[2] - root.rect[0]) as f32;
    let height = (root.rect[3] - root.rect[1]) as f32;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (origin_x, origin_y) = (root.rect[0] as f32, root.rect[1] as f32);
    let mut elements = Vec::new();
    for (index, node) in all.iter().enumerate() {
        if node.area() <= 0 || (!node.package.is_empty() && node.package != root.package) {
            continue;
        }
        let identity = node.identity().or_else(|| {
            if !node.clickable {
                return None;
            }
            all.iter()
                .enumerate()
                .filter(|(other, inner)| *other != index && node.contains(inner))
                .find_map(|(_, inner)| inner.label())
        });
        let Some((id, kind)) = identity else { continue };
        elements.push(UiElement {
            id,
            kind,
            bounds: [
                (node.rect[0] as f32 - origin_x) / width,
                (node.rect[1] as f32 - origin_y) / height,
                (node.rect[2] - node.rect[0]) as f32 / width,
                (node.rect[3] - node.rect[1]) as f32 / height,
            ],
            clickable: node.clickable,
        });
    }
    Some(Dump {
        package: root.package.clone(),
        elements,
    })
}

fn area(element: &UiElement) -> f32 {
    element.bounds[2] * element.bounds[3]
}

fn holds(element: &UiElement, x: f32, y: f32) -> bool {
    let [bx, by, bw, bh] = element.bounds;
    x >= bx && x <= bx + bw && y >= by && y <= by + bh
}

fn as_seen(element: &UiElement) -> Seen {
    Seen {
        id: element.id.clone(),
        kind: element.kind,
        bounds: element.bounds,
    }
}

const BACKDROP_AREA: f32 = 0.5;

pub fn resolve(dump: &Dump, x: f32, y: f32) -> Option<Seen> {
    let smallest = |clickable_only: bool| {
        dump.elements
            .iter()
            .filter(|element| area(element) <= BACKDROP_AREA)
            .filter(|element| holds(element, x, y) && (!clickable_only || element.clickable))
            .min_by(|a, b| area(a).total_cmp(&area(b)))
    };
    smallest(true).or_else(|| smallest(false)).map(as_seen)
}

pub fn seen(dump: &Dump) -> Vec<Seen> {
    let mut out: Vec<Seen> = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for element in &dump.elements {
        let kind = if element.clickable {
            element.kind
        } else if element.kind == Kind::TestId && !element.id.contains(':') && !element.id.contains(char::is_whitespace) {
            Kind::ReadOnlyId
        } else {
            continue;
        };
        if ids.insert((kind, &element.id)) {
            out.push(Seen { kind, ..as_seen(element) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.example.shop" content-desc="" clickable="false" bounds="[0,0][1280,2856]"><node index="0" text="" resource-id="android:id/content" class="android.widget.FrameLayout" package="com.example.shop" content-desc="" clickable="false" bounds="[0,0][1280,2856]"><node index="0" text="Catalog" resource-id="txt_catalog_title" class="android.widget.TextView" package="com.example.shop" content-desc="" clickable="false" bounds="[316,1121][963,1227]" /><node index="1" text="" resource-id="btn_category_0" class="android.view.ViewGroup" package="com.example.shop" content-desc="" clickable="true" bounds="[48,1300][1232,1445]"><node index="0" text="Books" resource-id="txt_category_label_0" class="android.widget.TextView" package="com.example.shop" content-desc="" clickable="false" bounds="[84,1336][1196,1406]" /></node><node index="2" text="" resource-id="btn_catalog_next" class="android.view.ViewGroup" package="com.example.shop" content-desc="" clickable="true" bounds="[502,1879][779,2023]" /></node></node></hierarchy>UI hierchary dumped to: /dev/tty"#;

    fn node(attrs: &str) -> String {
        format!(
            r#"<hierarchy><node package="p" bounds="[0,0][100,200]" clickable="false" text="" resource-id="" content-desc="">{attrs}</node></hierarchy>"#
        )
    }

    fn leaf(text: &str, rid: &str, desc: &str, clickable: bool, bounds: &str) -> String {
        format!(
            r#"<node text="{text}" resource-id="{rid}" content-desc="{desc}" clickable="{clickable}" bounds="{bounds}" />"#
        )
    }

    #[test]
    fn error_text_without_xml_is_none() {
        assert!(parse_dump("ERROR: null root node returned by UiTestAutomationBridge.").is_none());
        assert!(parse_dump("").is_none());
    }

    #[test]
    fn package_and_trailing_text() {
        let dump = parse_dump(DUMP).unwrap();
        assert_eq!(dump.package, "com.example.shop");
    }

    #[test]
    fn android_ids_are_skipped_and_test_ids_kept() {
        let dump = parse_dump(DUMP).unwrap();
        let ids: Vec<&str> = dump.elements.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "txt_catalog_title",
                "btn_category_0",
                "txt_category_label_0",
                "btn_catalog_next"
            ]
        );
        assert!(dump.elements.iter().all(|e| e.kind == Kind::TestId));
    }

    #[test]
    fn bounds_are_fractions_of_the_root() {
        let dump = parse_dump(DUMP).unwrap();
        let next = dump
            .elements
            .iter()
            .find(|e| e.id == "btn_catalog_next")
            .unwrap();
        assert!(next.clickable);
        let [x, y, w, h] = next.bounds;
        assert!((x - 502.0 / 1280.0).abs() < 1e-6);
        assert!((y - 1879.0 / 2856.0).abs() < 1e-6);
        assert!((w - 277.0 / 1280.0).abs() < 1e-6);
        assert!((h - 144.0 / 2856.0).abs() < 1e-6);
    }

    #[test]
    fn identity_precedence() {
        let xml = node(
            &[
                leaf("t", "rid", "d", false, "[0,0][10,10]"),
                leaf("t", "android:id/x", "d", false, "[0,10][10,20]"),
                leaf("t", "", "", false, "[0,20][10,30]"),
                leaf("", "", "", false, "[0,30][10,40]"),
            ]
            .concat(),
        );
        let dump = parse_dump(&xml).unwrap();
        let got: Vec<(&str, Kind)> = dump
            .elements
            .iter()
            .map(|e| (e.id.as_str(), e.kind))
            .collect();
        assert_eq!(
            got,
            [("rid", Kind::TestId), ("d", Kind::Desc), ("t", Kind::Text)]
        );
    }

    #[test]
    fn labels_are_trimmed_and_cut() {
        let long = "x".repeat(60);
        let xml = node(&leaf(&format!("  {long}  "), "", "", false, "[0,0][10,10]"));
        let dump = parse_dump(&xml).unwrap();
        assert_eq!(dump.elements[0].id, "x".repeat(40));
    }

    #[test]
    fn entities_are_decoded() {
        let xml = node(&leaf(
            "A &amp; B &lt;&gt; &quot;q&quot; &apos;s&apos; &#65;&#x42;",
            "",
            "",
            false,
            "[0,0][10,10]",
        ));
        let dump = parse_dump(&xml).unwrap();
        assert_eq!(dump.elements[0].id, "A & B <> \"q\" 's' AB");
    }

    #[test]
    fn closing_bracket_inside_attribute_is_not_a_tag_end() {
        let xml = node(&leaf("a > b", "", "", false, "[0,0][10,10]"));
        let dump = parse_dump(&xml).unwrap();
        assert_eq!(dump.elements[0].id, "a > b");
    }

    #[test]
    fn zero_area_nodes_are_skipped() {
        let xml = node(&leaf("gone", "", "", false, "[5,5][5,50]"));
        let dump = parse_dump(&xml).unwrap();
        assert!(dump.elements.is_empty());
    }

    #[test]
    fn clickable_without_identity_borrows_inner_label() {
        let inner = leaf("Buy", "", "", false, "[10,10][50,50]");
        let outer = format!(
            r#"<node text="" resource-id="" content-desc="" clickable="true" bounds="[0,0][100,100]">{inner}</node>"#
        );
        let dump = parse_dump(&node(&outer)).unwrap();
        let outer = dump.elements.iter().find(|e| e.clickable).unwrap();
        assert_eq!((outer.id.as_str(), outer.kind), ("Buy", Kind::Text));
    }

    #[test]
    fn clickable_without_any_label_is_dropped() {
        let outer = leaf("", "", "", true, "[0,0][100,100]");
        let dump = parse_dump(&node(&outer)).unwrap();
        assert!(dump.elements.is_empty());
    }

    #[test]
    fn resolve_finds_the_title_at_the_pinned_point() {
        let dump = parse_dump(DUMP).unwrap();
        let hit = resolve(&dump, 0.4992, 0.4110).unwrap();
        assert_eq!(hit.id, "txt_catalog_title");
        assert_eq!(hit.kind, Kind::TestId);
    }

    #[test]
    fn resolve_prefers_clickable_over_smaller_label() {
        let dump = parse_dump(DUMP).unwrap();
        let hit = resolve(&dump, 640.0 / 1280.0, 1370.0 / 2856.0).unwrap();
        assert_eq!(hit.id, "btn_category_0");
    }

    #[test]
    fn resolve_never_names_a_container_covering_most_of_the_screen() {
        let xml = node(&format!(
            "{}{}",
            leaf("", "main_container", "", true, "[0,0][100,190]"),
            leaf("", "btn_small", "", true, "[10,10][30,30]"),
        ));
        let dump = parse_dump(&xml).unwrap();
        assert_eq!(resolve(&dump, 0.2, 0.1).unwrap().id, "btn_small");
        assert!(resolve(&dump, 0.8, 0.8).is_none());
    }

    #[test]
    fn resolve_outside_everything_is_none() {
        let dump = parse_dump(DUMP).unwrap();
        assert!(resolve(&dump, 0.5, 0.05).is_none());
    }

    #[test]
    fn seen_keeps_read_only_ids_separate_from_clickable_controls() {
        let xml = node(
            &[
                leaf("", "b", "", true, "[0,0][10,10]"),
                leaf("", "a", "", true, "[0,10][10,20]"),
                leaf("", "b", "", true, "[0,20][10,30]"),
                leaf("", "c", "", false, "[0,30][10,40]"),
            ]
            .concat(),
        );
        let dump = parse_dump(&xml).unwrap();
        let shown = seen(&dump);
        let ids: Vec<_> = shown.iter().map(|s| (s.id.as_str(), s.kind)).collect();
        assert_eq!(ids, [("b", Kind::TestId), ("a", Kind::TestId), ("c", Kind::ReadOnlyId)]);
    }

    #[test]
    fn a_dump_with_several_windows_keeps_the_app_window() {
        let xml = r#"<?xml version='1.0' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.android.systemui" content-desc="" clickable="false" bounds="[0,0][1280,140]"><node index="0" text="" resource-id="battery" class="android.view.View" package="com.android.systemui" content-desc="" clickable="true" bounds="[1100,20][1260,120]" /></node><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.app" content-desc="" clickable="false" bounds="[0,0][1280,2856]"><node index="0" text="" resource-id="btn_go" class="android.view.ViewGroup" package="com.app" content-desc="" clickable="true" bounds="[0,1428][640,2142]" /></node></hierarchy>"#;
        let dump = parse_dump(xml).unwrap();
        assert_eq!(dump.package, "com.app");
        let ids: Vec<&str> = dump.elements.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["btn_go"]);
        assert_eq!(dump.elements[0].bounds, [0.0, 0.5, 0.5, 0.25]);
    }
}
