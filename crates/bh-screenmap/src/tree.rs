use crate::ui::{attributes, parse_rect, tag_end};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNode {
    pub class: String,
    pub resource_id: String,
    pub text: String,
    pub content_desc: String,
    pub package: String,
    pub bounds: [i32; 4],
    pub clickable: bool,
    pub enabled: bool,
    pub focused: bool,
    pub focusable: bool,
    pub checked: bool,
    pub scrollable: bool,
    pub children: Vec<UiNode>,
}

fn build(tag: &str) -> UiNode {
    let mut node = UiNode::default();
    for (name, value) in attributes(tag) {
        let flag = value == "true";
        match name.as_str() {
            "class" => node.class = value,
            "resource-id" => node.resource_id = value,
            "text" => node.text = value,
            "content-desc" => node.content_desc = value,
            "package" => node.package = value,
            "bounds" => node.bounds = parse_rect(&value).unwrap_or_default(),
            "clickable" => node.clickable = flag,
            "enabled" => node.enabled = flag,
            "focused" => node.focused = flag,
            "focusable" => node.focusable = flag,
            "checked" => node.checked = flag,
            "scrollable" => node.scrollable = flag,
            _ => {}
        }
    }
    node
}

fn attach(stack: &mut [UiNode], roots: &mut Vec<UiNode>, node: UiNode) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => roots.push(node),
    }
}

pub fn parse_tree(xml: &str) -> Vec<UiNode> {
    let mut roots = Vec::new();
    let mut stack: Vec<UiNode> = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        let after = &rest[at + 1..];
        let end = tag_end(after);
        let tag = &after[..end.min(after.len())];
        rest = &after[(end + 1).min(after.len())..];
        if tag.starts_with("/node") {
            if let Some(done) = stack.pop() {
                attach(&mut stack, &mut roots, done);
            }
        } else if let Some(body) = tag.strip_prefix("node") {
            if !body.starts_with(|c: char| c.is_whitespace()) {
                continue;
            }
            let node = build(body);
            if body.trim_end().ends_with('/') {
                attach(&mut stack, &mut roots, node);
            } else {
                stack.push(node);
            }
        }
    }
    while let Some(done) = stack.pop() {
        attach(&mut stack, &mut roots, done);
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.app" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" bounds="[0,0][1080,2400]"><node index="0" text="Sign &amp; go" resource-id="com.app:id/login" class="android.widget.Button" package="com.app" content-desc="Log in" checked="true" clickable="true" enabled="true" focused="true" scrollable="false" bounds="[10,20][110,220]" /><node index="1" text="" resource-id="list" class="androidx.recyclerview.widget.RecyclerView" package="com.app" content-desc="" clickable="false" enabled="false" scrollable="true" bounds="[0,300][1080,2400]"><node index="0" text="Row" resource-id="" class="android.widget.TextView" package="com.app" content-desc="" bounds="[0,300][1080,400]" /></node></node><node index="1" text="" resource-id="" class="android.widget.FrameLayout" package="com.android.systemui" content-desc="" bounds="[0,0][1080,100]" /></hierarchy>"#;

    #[test]
    fn multi_window_dump_yields_one_root_per_window() {
        let roots = parse_tree(XML);
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].package, "com.app");
        assert_eq!(roots[1].package, "com.android.systemui");
        assert!(roots[1].children.is_empty());
    }

    #[test]
    fn nesting_follows_the_xml() {
        let roots = parse_tree(XML);
        let app = &roots[0];
        assert_eq!(app.children.len(), 2);
        assert_eq!(app.children[1].class, "androidx.recyclerview.widget.RecyclerView");
        assert_eq!(app.children[1].children.len(), 1);
        assert_eq!(app.children[1].children[0].text, "Row");
    }

    #[test]
    fn attributes_are_decoded_and_typed() {
        let roots = parse_tree(XML);
        let button = &roots[0].children[0];
        assert_eq!(button.text, "Sign & go");
        assert_eq!(button.resource_id, "com.app:id/login");
        assert_eq!(button.content_desc, "Log in");
        assert_eq!(button.bounds, [10, 20, 110, 220]);
        assert!(button.clickable && button.enabled && button.focused && button.checked);
        assert!(!button.scrollable);
        let list = &roots[0].children[1];
        assert!(list.scrollable && !list.enabled);
    }

    #[test]
    fn text_without_xml_has_no_nodes() {
        assert!(parse_tree("ERROR: null root node returned by UiTestAutomationBridge.").is_empty());
        assert!(parse_tree("").is_empty());
    }
}
