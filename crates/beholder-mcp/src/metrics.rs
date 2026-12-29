use super::{Action, Tool};
use serde_json::{json, Value};

fn report(name: &'static str, kind: &'static str, description: &'static str, properties: Value,
    required: &[&str], permission: Option<&'static str>) -> Tool {
    Tool {
        name,
        description,
        input: json!({"type":"object", "properties":properties, "required":required, "additionalProperties":false}),
        action: Some(Action::MetricReport(kind)),
        permission,
    }
}

pub fn tools() -> Vec<Tool> {
    let text = json!({"type":"string","minLength":1});
    let time = json!({"type":"number","minimum":0});
    let paged = |mut properties: Value| {
        properties["offset"] = json!({"type":"integer","minimum":0,"maximum":9_007_199_254_740_991i64});
        properties["limit"] = json!({"type":"integer","minimum":1,"maximum":100,"default":40});
        properties
    };
    let scoped = |mut properties: Value| {
        properties["serial"] = text.clone();
        properties["screen"] = text.clone();
        for key in ["from_ms","to_ms","last_ms"] {
            properties[key] = time.clone();
        }
        paged(properties)
    };
    vec![
        report("beholder_insights", "insights",
            "Read Metrics overview, performance, network or prioritized issues. Failures include the original request ID and any successful retry. Use beholder_request for evidence. Narrow by screen, last_ms or from_ms/to_ms. Use next as offset for more rows.",
            scoped(json!({"view":{"type":"string","enum":["overview","performance","network","issues"],"default":"overview"}})), &[], None),
        report("beholder_assets", "assets",
            "Inspect Assets & Cache by device and URL, largest transfers first. Includes retained image dimensions, request IDs, HTTP cache policies, 304 revalidations and repeated bytes. Local cache hits are invisible. Narrow by screen, last_ms or from_ms/to_ms. Use next as offset.",
            scoped(json!({"filter":{"type":"string","enum":["all","images","large","repeated","missing","revalidated"]},"search":text})), &[], None),
        report("beholder_session_map", "session_map",
            "Read the Metrics session graph, visits, transitions, load time and failures by screen. Select one serial for multi-device captures. Use next as offset for more rows. Use beholder_screenmap for the persistent map and screenshots.",
            paged(json!({"serial":text})), &[], None),
        report("beholder_compare", "compare",
            "Compare a saved session (before) with the current capture or a saved after ID. Omit before for the compatible baseline or latest compatible session. Get IDs from beholder_snapshots. Includes traffic, app, image, cache and domain changes. Use domains.next as offset. Automatic warnings require independent comparable sessions.",
            paged(json!({"serial":text,"before":text,"after":text})), &[], None),
        report("beholder_save_snapshot", "save_snapshot",
            "Save a whole Metrics session in Compare without replacing older captures. Optional serial and label. Requires metrics_write.",
            json!({"serial":text,"label":text}), &[], Some("metrics_write")),
        report("beholder_set_baseline", "set_baseline",
            "Select a saved Metrics session as the only baseline or clear it with enabled=false. Requires metrics_write.",
            json!({"id":text,"enabled":{"type":"boolean"}}), &["id","enabled"], Some("metrics_write")),
        report("beholder_delete_snapshot", "delete_snapshot",
            "Permanently remove one saved Metrics session by exact ID only after explicit user confirmation. Requires metrics_delete and confirm=true.",
            json!({"id":text,"confirm":{"type":"boolean","enum":[true]}}), &["id","confirm"], Some("metrics_delete")),
    ]
}
