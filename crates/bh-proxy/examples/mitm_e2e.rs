fn main() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let dir = std::env::temp_dir().join("beholder-e2e-ca");
        let _ = std::fs::remove_dir_all(&dir);
        let ca = bh_ca::load_or_create(&dir).unwrap();
        let sink = std::sync::Arc::new(bh_core::RecordingSink::default());
        let hosts = |name: &str| -> Vec<String> {
            std::env::var(name)
                .map(|v| v.split(',').filter(|h| !h.is_empty()).map(String::from).collect())
                .unwrap_or_default()
        };
        let rules = bh_proxy::SharedHostRules::default();
        {
            let mut rules = rules.write().unwrap();
            rules.bypass = hosts("BH_BYPASS");
            rules.block = hosts("BH_BLOCK");
        }
        let stats = std::sync::Arc::new(bh_proxy::HostStats::default());
        let rules_for_lab = hosts("BH_GUARD")
            .iter()
            .filter_map(|rule| rule.split_once(' '))
            .map(|(method, path)| bh_proxy::GuardRule { method: method.into(), path: path.into(), host: None })
            .collect();
        if std::env::var_os("BH_LOCAL_ONLY").is_some() {
            stats.guard.isolate(Vec::new(), rules_for_lab);
        } else {
            stats.guard.set(rules_for_lab);
        }
        if let Ok(path) = std::env::var("BH_DATA") {
            let answers = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            stats.data.load("e2e", hosts("BH_DATA_HOSTS"), answers).unwrap();
        }
        let handle = bh_proxy::start_mitm_with_stats(
            0,
            &ca,
            2_000_000,
            sink,
            bh_proxy::MetroBypass {
                port: 8081,
                enabled: false,
            },
            rules,
            stats,
            Default::default(),
        )
        .await
        .unwrap();
        println!("PORT={}", handle.port);
        println!("CA={}", dir.join("beholder-ca.pem").display());
        std::future::pending::<()>().await;
    });
}
