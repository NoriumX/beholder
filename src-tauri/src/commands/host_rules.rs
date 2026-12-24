use crate::state::AppState;
use bh_config::{HostAction, HostRule, ProxyConfig};
use bh_proxy::{HostRules, HostStats};
use std::sync::Arc;
use serde::Serialize;
use tauri::{Emitter, Manager, State};

#[derive(Debug, Serialize, PartialEq)]
pub struct HostRuleView {
    pub host: String,
    pub action: HostAction,
    pub enabled: bool,
    pub hits: u64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct HostRulesSnapshot {
    pub rules: Vec<HostRuleView>,
    pub failing: Vec<String>,
    pub always: Vec<String>,
}

pub fn effective_rules(proxy: &ProxyConfig) -> HostRules {
    let hosts = |action: HostAction| -> Vec<String> {
        proxy
            .rules
            .iter()
            .filter(|rule| rule.enabled && rule.action == action)
            .map(|rule| rule.host.clone())
            .collect()
    };
    HostRules {
        bypass: proxy.tls_bypass_hosts.clone(),
        skip: hosts(HostAction::Skip),
        block: hosts(HostAction::Block),
    }
}

pub fn build_snapshot(proxy: &ProxyConfig, captures: &[Arc<HostStats>]) -> HostRulesSnapshot {
    let rules = proxy
        .rules
        .iter()
        .map(|rule| HostRuleView {
            host: rule.host.clone(),
            action: rule.action,
            enabled: rule.enabled,
            hits: captures.iter().map(|stats| stats.hits(&rule.host)).sum(),
        })
        .collect();
    let effective = effective_rules(proxy);
    let mut failing: Vec<String> = captures.iter().flat_map(|stats| stats.suspected_cert_rejections(&effective)).collect();
    failing.sort();
    failing.dedup();
    HostRulesSnapshot {
        rules,
        failing,
        always: proxy.tls_bypass_hosts.clone(),
    }
}

pub fn split_hosts(
    rules: Vec<HostRule>,
    always: Vec<String>,
) -> Result<(Vec<HostRule>, Vec<String>), String> {
    let count = rules.len();
    let extra = always.into_iter().map(|host| HostRule {
        host,
        action: HostAction::Skip,
        enabled: true,
    });
    let mut all = bh_config::validate_rules(rules.into_iter().chain(extra).collect())?;
    let always = all.split_off(count).into_iter().map(|r| r.host).collect();
    Ok((all, always))
}

async fn snapshot(state: &AppState, proxy: &ProxyConfig) -> HostRulesSnapshot {
    let mut captures: Vec<_> = state.sessions.secondary.lock().await.iter().map(|(_, s)| s.stats.clone()).collect();
    if state.proxy.lock().await.is_some() {
        captures.push(state.host_stats.clone());
    }
    build_snapshot(proxy, &captures)
}

#[tauri::command]
pub async fn host_rules(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<HostRulesSnapshot, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let config = bh_config::load(&dir).map_err(|e| e.to_string())?;
    Ok(snapshot(&state, &config.proxy).await)
}

#[tauri::command]
pub async fn set_host_rules(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    rules: Vec<HostRule>,
    always: Option<Vec<String>>,
) -> Result<HostRulesSnapshot, String> {
    let (rules, always) = match always {
        Some(always) => {
            let (rules, always) = split_hosts(rules, always)?;
            (rules, Some(always))
        }
        None => (bh_config::validate_rules(rules)?, None),
    };
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&dir, |config| {
        config.proxy.rules = rules;
        if let Some(always) = always {
            config.proxy.tls_bypass_hosts = always;
        }
    })
        .map_err(|e| e.to_string())?;
    state.apply_host_rules(&next.proxy);
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(snapshot(&state, &next.proxy).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_hosts_normalizes_both_lists() {
        let (rules, always) = split_hosts(
            vec![rule("API.Example.com", HostAction::Block, false)],
            vec![" WWW.Google.com ".into()],
        )
        .unwrap();
        assert_eq!(rules, vec![rule("api.example.com", HostAction::Block, false)]);
        assert_eq!(always, vec!["www.google.com"]);
    }

    #[test]
    fn split_hosts_rejects_invalid_and_repeated_hosts() {
        assert!(split_hosts(Vec::new(), vec!["https://x".into()]).is_err());
        assert!(split_hosts(
            vec![rule("www.google.com", HostAction::Skip, true)],
            vec!["WWW.google.com".into()]
        )
        .is_err());
    }

    #[test]
    fn snapshot_lists_the_always_skipped_hosts() {
        let proxy = ProxyConfig::default();
        let snapshot = build_snapshot(&proxy, &[]);
        assert_eq!(snapshot.always, proxy.tls_bypass_hosts);
    }
    use std::time::Duration;

    fn rule(host: &str, action: HostAction, enabled: bool) -> HostRule {
        HostRule {
            host: host.into(),
            action,
            enabled,
        }
    }

    fn proxy(rules: Vec<HostRule>) -> ProxyConfig {
        ProxyConfig {
            tls_bypass_hosts: vec!["www.google.com".into()],
            rules,
        }
    }

    #[test]
    fn effective_rules_include_only_enabled_rules_by_action() {
        let effective = effective_rules(&proxy(vec![
            rule("*.b2clogin.com", HostAction::Skip, true),
            rule("off.example.com", HostAction::Skip, false),
            rule("telemetry.example.com", HostAction::Block, true),
            rule("muted.example.com", HostAction::Block, false),
        ]));
        assert_eq!(effective.bypass, vec!["www.google.com"]);
        assert_eq!(effective.skip, vec!["*.b2clogin.com"]);
        assert_eq!(effective.block, vec!["telemetry.example.com"]);
    }

    #[test]
    fn snapshot_lists_rules_in_config_order_with_hits() {
        let captures: [Arc<HostStats>; 2] = Default::default();
        captures[0].record_hit("*.b2clogin.com");
        captures[1].record_hit("*.b2clogin.com");
        captures[1].record_hit("telemetry.example.com");
        let config = proxy(vec![
            rule("telemetry.example.com", HostAction::Block, true),
            rule("*.b2clogin.com", HostAction::Skip, false),
        ]);
        let snapshot = build_snapshot(&config, &captures);
        assert_eq!(
            snapshot.rules,
            vec![
                HostRuleView {
                    host: "telemetry.example.com".into(),
                    action: HostAction::Block,
                    enabled: true,
                    hits: 1,
                },
                HostRuleView {
                    host: "*.b2clogin.com".into(),
                    action: HostAction::Skip,
                    enabled: false,
                    hits: 2,
                },
            ]
        );
        assert!(snapshot.failing.is_empty());
    }

    #[test]
    fn snapshot_has_zero_hits_and_no_failing_hosts_without_a_capture() {
        let config = proxy(vec![rule("a.example.com", HostAction::Skip, true)]);
        let snapshot = build_snapshot(&config, &[]);
        assert_eq!(snapshot.rules[0].hits, 0);
        assert!(snapshot.failing.is_empty());
    }

    #[test]
    fn snapshot_reports_failing_hosts_without_an_enabled_rule() {
        let stats = HostStats::with_failing_age(Duration::ZERO);
        for host in ["pinned.example.com", "covered.example.com", "muted.example.com"] {
            stats.record_connect(host);
            stats.record_connect(host);
        }
        let config = proxy(vec![
            rule("covered.example.com", HostAction::Skip, true),
            rule("muted.example.com", HostAction::Block, false),
        ]);
        let snapshot = build_snapshot(&config, &[Arc::new(stats), Arc::default()]);
        assert_eq!(
            snapshot.failing,
            vec!["muted.example.com", "pinned.example.com"]
        );
    }

    #[test]
    fn snapshot_serializes_to_the_command_shape() {
        let config = proxy(vec![rule("*.b2clogin.com", HostAction::Skip, true)]);
        let json = serde_json::to_value(build_snapshot(&config, &[Arc::default()]))
            .unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "rules": [{ "host": "*.b2clogin.com", "action": "skip", "enabled": true, "hits": 0 }],
                "failing": [],
                "always": config.tls_bypass_hosts
            })
        );
    }
}
