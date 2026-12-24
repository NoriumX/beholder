use bh_core::types::HttpExchange;
use bh_console::LogLine;

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{}…", cut.trim_end())
    }
}

pub fn compact_line(ex: &HttpExchange) -> String {
    let status = match (&ex.response, &ex.error) {
        (Some(r), _) => r.status.to_string(),
        (None, Some(e)) => format!("ERR {}", truncate_chars(e, 24)),
        (None, None) => "...".to_string(),
    };
    let ms = ex.timing.total_ms.map(|m| format!(" {m}ms")).unwrap_or_default();
    format!("#{} {} {} {}{}", ex.id, ex.request.method, ex.request.path, status, ms)
}

pub fn log_line(l: &LogLine) -> String {
    let level = format!("{:?}", l.level).chars().next().unwrap_or('?');
    format!("{level} {} {}", l.tag, truncate_chars(&l.message, 160))
}

fn quoted(s: &str) -> String {
    format!("{:?}", truncate_chars(s, 80))
}

fn ui_node_lines(node: &bh_screenmap::tree::UiNode, depth: usize, size: (f64, f64), out: &mut Vec<String>) {
    let meaningful = !node.resource_id.is_empty()
        || !node.text.is_empty()
        || !node.content_desc.is_empty()
        || node.clickable
        || node.scrollable;
    let next = if meaningful {
        let [l, t, r, b] = node.bounds;
        let class = node.class.rsplit('.').next().unwrap_or(&node.class);
        let mut line = format!("{}{class}", "  ".repeat(depth));
        if !node.resource_id.is_empty() {
            line.push_str(&format!(" id={}", node.resource_id));
        }
        if !node.text.is_empty() {
            line.push_str(&format!(" text={}", quoted(&node.text)));
        }
        if !node.content_desc.is_empty() {
            line.push_str(&format!(" desc={}", quoted(&node.content_desc)));
        }
        let cx = (l + r) as f64 / 2.0 / size.0;
        let cy = (t + b) as f64 / 2.0 / size.1;
        line.push_str(&format!(" @({cx:.3},{cy:.3})"));
        for (flag, name) in [
            (node.clickable, "clickable"),
            (node.scrollable, "scrollable"),
            (node.checked, "checked"),
            (node.focused, "focused"),
            (!node.enabled, "disabled"),
        ] {
            if flag {
                line.push(' ');
                line.push_str(name);
            }
        }
        out.push(line);
        depth + 1
    } else {
        depth
    };
    for child in &node.children {
        ui_node_lines(child, next, size, out);
    }
}

pub fn ui_lines(roots: &[bh_screenmap::tree::UiNode]) -> Vec<String> {
    let width = roots.iter().map(|n| n.bounds[2]).max().unwrap_or(0).max(1) as f64;
    let height = roots.iter().map(|n| n.bounds[3]).max().unwrap_or(0).max(1) as f64;
    let mut out = Vec::new();
    for root in roots {
        ui_node_lines(root, 0, (width, height), &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_screenmap::tree::UiNode;

    #[test]
    fn ui_lines_keep_meaningful_nodes_with_a_normalized_tap_point() {
        let button = UiNode {
            class: "android.widget.Button".into(),
            resource_id: "btn_go".into(),
            text: "Go \"now\"".into(),
            bounds: [0, 0, 540, 200],
            clickable: true,
            enabled: true,
            ..Default::default()
        };
        let label = UiNode { class: "android.widget.TextView".into(), text: "Hi".into(), bounds: [540, 1200, 1080, 2400], ..Default::default() };
        let wrapper = UiNode { class: "android.view.ViewGroup".into(), bounds: [0, 0, 1080, 2400], enabled: true, children: vec![button, label], ..Default::default() };
        let lines = ui_lines(&[wrapper]);
        assert_eq!(
            lines,
            vec![
                r#"Button id=btn_go text="Go \"now\"" @(0.250,0.042) clickable"#.to_string(),
                r#"TextView text="Hi" @(0.750,0.750) disabled"#.to_string(),
            ]
        );
    }
}
