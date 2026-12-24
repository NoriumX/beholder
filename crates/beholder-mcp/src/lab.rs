use super::{Action, Tool};
use serde_json::json;

pub fn tools() -> Vec<Tool> {
    let text = json!({"type":"string","minLength":1});
    let discovery = json!({
        "type":"object","additionalProperties":false,"required":["file","revision"],
        "properties":{"file":text,"revision":text,"action":{"type":"string","minLength":1,"description":"Optional action ID to focus on paths containing it."}}
    });
    let draft = json!({
        "type":"object", "additionalProperties":false,
        "properties":{
            "file":text, "revision":text, "name":text, "feature":text, "requires":text,
            "actions":{"type":"array","items":text,"minItems":1,"maxItems":64},
            "values":{"type":"object","additionalProperties":text},
            "repairOf":{"type":"string","description":"Review a separate repair of this existing scenario ID. Keep its ordered actions and business checks. Supply explicit replacement values."},
            "template":{"type":"string","description":"Matching scenario ID to inherit checks. Required if multiple cases use the same action sequence."}
        },
        "required":["file","revision","name","actions"]
    });
    vec![
        Tool {
            name: "beholder_lab_context",
            description: "List catalog files, revisions, ordered action paths, states and parameter names for planning. Optional file filter. Excludes app IDs, selectors, parameter values and captured data.",
            input: json!({"type":"object","properties":{"file":text},"additionalProperties":false}),
            action: Some(Action::LabContext),
            permission: Some("lab_plan"),
        },
        Tool {
            name: "beholder_lab_discover",
            description: "Find bounded gaps in saved scenario paths for a module from beholder_lab_context. Returns draft actions, checks, interactions, missing parameters and setup needs. Structural coverage only. No run data or device access. Use beholder_lab_coverage separately for verdicts.",
            input: discovery.clone(),
            action: Some(Action::LabDiscover),
            permission: Some("lab_plan"),
        },
        Tool {
            name: "beholder_lab_suggest",
            description: "Discover gaps and queue up to five validated, parameter-free scenarios for local canvas review. Requires lab_plan and lab_propose. Reports skipped candidates. Never saves, runs or changes a device. Supply approved synthetic inputs for other drafts through beholder_lab_validate and beholder_lab_propose.",
            input: discovery,
            action: Some(Action::LabSuggest),
            permission: Some("lab_propose"),
        },
        Tool {
            name: "beholder_lab_validate",
            description: "Check one draft against its current catalog revision. Supply exact action IDs, synthetic values and, for new paths, feature and requires. Does not enqueue, write or run.",
            input: draft.clone(),
            action: Some(Action::LabValidate),
            permission: Some("lab_plan"),
        },
        Tool {
            name: "beholder_lab_coverage",
            description: "Summarize current Lab coverage across suites and catalog cases. Returns session caseId handles, statuses and check counts in pages of 100. Filter by file and optional row ID. Raw evidence is excluded.",
            input: json!({"type":"object","properties":{"file":text,"row":text,"offset":{"type":"integer","minimum":0}},"additionalProperties":false}),
            action: Some(Action::LabCoverage),
            permission: Some("lab_reports"),
        },
        Tool {
            name: "beholder_lab_compare",
            description: "Compare the latest run with matching performance samples using a caseId from coverage. Distinguishes verified comparisons, exploratory profiles and missing history.",
            input: json!({"type":"object","properties":{"caseId":text},"additionalProperties":false,"required":["caseId"]}),
            action: Some(Action::LabCompare),
            permission: Some("lab_reports"),
        },
        Tool {
            name: "beholder_lab_audit",
            description: "Consolidate verified and missing business evidence by layer for a coverage caseId. Omits captured content, filenames and values.",
            input: json!({"type":"object","properties":{"caseId":text},"additionalProperties":false,"required":["caseId"]}),
            action: Some(Action::LabAudit),
            permission: Some("lab_reports"),
        },
        Tool {
            name: "beholder_lab_diagnose",
            description: "Explain a Lab case status, the first failing step and evidence gaps without raw messages. Use coverage caseId. Suggested actions do not edit or run anything.",
            input: json!({"type":"object","properties":{"caseId":text},"additionalProperties":false,"required":["caseId"]}),
            action: Some(Action::LabDiagnose),
            permission: Some("lab_reports"),
        },
        Tool {
            name: "beholder_lab_impact",
            description: "Map up to 256 repository-relative paths to affected Lab cases. Returns zero-based path positions and session case IDs. No repository files are read.",
            input: json!({"type":"object","properties":{"paths":{"type":"array","minItems":1,"maxItems":256,"items":text},"offset":{"type":"integer","minimum":0}},"additionalProperties":false,"required":["paths"]}),
            action: Some(Action::LabImpact),
            permission: Some("lab_impact"),
        },
        Tool {
            name: "beholder_lab_repository",
            description: "Model lost replies using a version 1 repository review from the local audit script and explicitly selected call sites. No source or absolute paths. Results are hypothetical.",
            input: json!({"type":"object","properties":{"review":{"type":"object","description":"Only the version, parser, client and service metadata generated by scripts/lab-pilot/audit.mjs"},"clientLine":{"type":"integer"},"serviceLine":{"type":"integer"},"strategy":{"type":"string","enum":["per-id","per-request"]},"retryLimit":{"type":"integer","enum":[1,2,3]}},"additionalProperties":false,"required":["review","clientLine","serviceLine","strategy","retryLimit"]}),
            action: Some(Action::LabRepository),
            permission: Some("lab_impact"),
        },
        Tool {
            name: "beholder_lab_propose",
            description: "Validate and queue one draft in Lab for human review. Use the same arguments as beholder_lab_validate. Pending drafts are session-only. Never saves or runs a test.",
            input: draft,
            action: Some(Action::LabPropose),
            permission: Some("lab_propose"),
        },
        Tool {
            name: "beholder_lab_propose_repair",
            description: "Use the caseId from a failed case when beholder_lab_diagnose recommends draft-only routing. Lab derives a separate scenario from current local evidence, including all inputs and checks. Requires lab_reports and lab_propose. Only queues a review. The local user must approve isolation and the clean install.",
            input: json!({"type":"object","properties":{"caseId":text},"additionalProperties":false,"required":["caseId"]}),
            action: Some(Action::LabRepair),
            permission: Some("lab_propose"),
        },
    ]
}
