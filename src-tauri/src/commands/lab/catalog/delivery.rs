use super::{Baseline, Simulation, Verification, failed_report};
use bh_agent::lab_catalog::Delivery;
use bh_proxy::RequestGuard;
use bh_routes::discovery::{ReceiptCheck, check_receiver, read_delivery};
use serde_json::{Value, json};
use std::time::Duration;

fn database(order: Option<&str>, receipt: Option<&str>, cancelled: bool) -> Value {
    json!({"rows":u8::from(receipt.is_some()), "orderId":order, "receiptId":receipt, "cancelled":cancelled})
}

fn queue(count: u8, retry: Option<u64>) -> Value {
    json!({"pending":0, "enqueued":count, "acknowledged":count, "retryAfterMs":retry, "retryWrites":retry.map(|_| 0)})
}

impl Simulation {
    pub(super) async fn check_empty(&mut self, environment: &str, fixture: &str) -> Result<(), String> {
        let run = self.run.as_deref().filter(|_| self.can_cancel).ok_or("Delivery checks require scoped cancellation")?;
        let data = read_delivery(&self.target, environment, fixture, &self.endpoint, run).await?;
        if data["database"] != database(None, None, false) || data["externalQueue"] != queue(0, None) {
            return Err("Expected an empty order database and external queue for this run".into());
        }
        let spec = self.delivery.as_ref().ok_or("Missing delivery expectations")?;
        if spec.restart_receiver {
            let proof = &data["recovery"];
            let id = proof["instanceId"].as_str().filter(|id| bh_routes::share::is_uuid(id))
                .ok_or("Missing the original receiver instance")?;
            let mut armed = json!({"stage":"receiver-armed", "instanceId":id});
            if spec.restart_after_ack {
                armed["restartAfterAck"] = json!(true);
            }
            if *proof != armed {
                return Err("Receiver is not armed for the requested restart sequence".into());
            }
            self.receiver_instance = Some(id.into());
        } else if data.get("recovery").cloned() != spec.recover_after_commit.then(|| json!({"stage":"armed"})) {
            return Err("The receiver's recovery mode does not match this scenario".into());
        }
        Ok(())
    }
}

fn check_sample(data: &Value, expected: &Value, retry: Option<&Delivery>) -> Result<(), String> {
    if data["database"] != *expected {
        return Err("The stored order or cancellation does not match this run's receipt".into());
    }
    let actual = &data["externalQueue"];
    let expected_queue = if let Some(spec) = retry {
        let min = spec.retry_after_ms.ok_or("Missing retry delay")?;
        let ms = actual["retryAfterMs"].as_u64()
            .filter(|ms| (min..=spec.observe_ms).contains(ms))
            .ok_or("Missing or mistimed external redelivery")?;
        queue(2, Some(ms))
    } else {
        queue(1, None)
    };
    if *actual != expected_queue {
        return Err("Unexpected external queue counts or an extra order write".into());
    }
    Ok(())
}

fn check_recovery(data: &Value, run: &str, expected: &Value, original: Option<&str>) -> Result<Value, String> {
    let proof = &data["recovery"];
    if proof["runId"] != run {
        return Err("Recovery evidence belongs to another run".into());
    }
    let exit = if let Some(id) = original {
        if proof["stage"] != "receiver-restored" || proof["receiverExitCode"] != 87 || proof["previousInstanceId"] != id
            || !proof["instanceId"].as_str().is_some_and(|next| bh_routes::share::is_uuid(next) && !next.eq_ignore_ascii_case(id)) {
            return Err("Expected a new receiver to recover this run's interrupted submission".into());
        }
        "receiverExitCode"
    } else {
        if proof["stage"] != "recovered" || proof["workerExitCode"] != 86 {
            return Err("Missing this run's post-commit worker interruption".into());
        }
        "workerExitCode"
    };
    if expected["rows"] != 1 || proof["database"] != *expected || proof["recoveryWrites"] != 0 {
        return Err("Recovery must preserve the committed order and receipt without another write".into());
    }
    let mut pending = queue(0, None);
    pending["pending"] = json!(1);
    pending["enqueued"] = json!(1);
    if proof["externalQueue"] != pending || data["externalQueue"] != queue(1, None) {
        return Err("Expected the same pending message to be acknowledged once after recovery".into());
    }
    Ok(json!({
        (exit):proof[exit], "rowsAtExit":proof["database"]["rows"],
        "pendingAtExit":proof["externalQueue"]["pending"], "acknowledgedAtExit":proof["externalQueue"]["acknowledged"],
        "acknowledgedAfter":data["externalQueue"]["acknowledged"], "recoveryWrites":proof["recoveryWrites"]
    }))
}

fn check_after_ack(proof: &Value, expected: &Value, interruptions: u32) -> Result<Value, String> {
    let gap = &proof["afterAck"];
    let id = gap["instanceId"].as_str().filter(|id| bh_routes::share::is_uuid(id))
        .ok_or("Missing the receiver that acknowledged the queue")?;
    if gap["receiverExitCode"] != 88 || interruptions == 0
        || ["previousInstanceId", "instanceId"].iter().any(|key| proof[*key].as_str().is_none_or(|v| v.eq_ignore_ascii_case(id))) {
        return Err("Expected a second receiver exit during the Android status lookup".into());
    }
    if gap["database"] != *expected || gap["externalQueue"] != queue(1, None) {
        return Err("Expected the original receipt and one acknowledgement with no pending delivery at the second exit".into());
    }
    Ok(json!({
        "receiverExitCode":gap["receiverExitCode"], "rows":gap["database"]["rows"],
        "pending":gap["externalQueue"]["pending"], "acknowledged":gap["externalQueue"]["acknowledged"],
        "interruptedLookups":interruptions
    }))
}

impl Baseline {
    pub(in crate::commands::lab) fn checks_delivery(&self) -> bool {
        self.simulation.as_ref().is_some_and(|s| s.delivery.is_some())
    }

    async fn observe_delivery(&self, guard: &RequestGuard, verification: &Verification) -> Result<Value, String> {
        let sim = self.simulation.as_ref().ok_or("Missing local simulation")?;
        let spec = sim.delivery.as_ref().ok_or("Missing delivery expectations")?;
        let run = sim.run.as_deref().ok_or("Missing delivery run")?;
        let (expected, check) = match verification {
            Verification::Receipt(id) | Verification::Recovered(id) => (database(Some(&spec.order_id), Some(id), false), ReceiptCheck::Match(id)),
            Verification::Cancelled => (database(None, None, true), ReceiptCheck::Cancelled),
            Verification::Fixture | Verification::Draft(_) => return Err("Missing a scoped submission outcome".into()),
        };
        let sample = || read_delivery(&sim.target, &self.environment, &self.fixture, &sim.endpoint, run);
        let initial = sample().await?;
        check_sample(&initial, &expected, None)?;
        if spec.restart_receiver {
            let original = sim.receiver_instance.as_deref().ok_or("Missing original receiver")?;
            if !matches!(verification, Verification::Recovered(_)) {
                return Err("A restarted receiver must return a status receipt".into());
            }
            let mut recovery = check_recovery(&initial, run, &expected, Some(original))?;
            if spec.restart_after_ack {
                recovery["afterAck"] = check_after_ack(&initial["recovery"], &expected, guard.interrupted_lookups(run))?;
            } else if initial["recovery"].get("afterAck").is_some() {
                return Err("Unexpected second receiver interruption".into());
            }
            tokio::time::sleep(Duration::from_millis(spec.observe_ms)).await;
            let after = sample().await?;
            if after != initial {
                return Err("Order, queue or receiver changed after recovery".into());
            }
            check_receiver(&sim.target, &self.environment, &self.fixture, &sim.endpoint, Some(run), check).await?;
            return Ok(json!({
                "verified":true, "before":0, "committed":initial["database"]["rows"], "afterRecovery":after["database"]["rows"],
                "externalQueue":after["externalQueue"], "observedMs":spec.observe_ms, "recovery":recovery
            }));
        }
        let min = spec.retry_after_ms.ok_or("Missing retry delay")?;
        let recovery = if spec.recover_after_commit {
            Some(check_recovery(&initial, run, &expected, None)?)
        } else {
            if initial.get("recovery").is_some() {
                return Err("Unexpected worker interruption in a regular delivery".into());
            }
            None
        };
        if !guard.watch_retry(run) {
            return Err("Missing a completed submission for retry observation".into());
        }
        tokio::time::sleep(Duration::from_millis(spec.observe_ms)).await;
        let blocked = guard.finish_retry().map(|delay| delay.as_millis() as u64);
        let after = sample().await?;
        check_sample(&after, &expected, Some(spec))?;
        if initial.get("recovery") != after.get("recovery") {
            return Err("Worker recovery evidence changed during redelivery".into());
        }
        check_receiver(&sim.target, &self.environment, &self.fixture, &sim.endpoint, Some(run), check).await?;
        let elapsed = blocked.filter(|ms| (min..=spec.observe_ms).contains(ms))
            .ok_or("Expected a blocked Android retry within the observation window")?;
        let mut proof = json!({
            "verified":true, "before":0, "committed":initial["database"]["rows"], "afterRetry":after["database"]["rows"],
            "externalQueue":after["externalQueue"], "blockedAfterMs":elapsed, "observedMs":spec.observe_ms
        });
        if let Some(recovery) = recovery {
            proof["recovery"] = recovery;
        }
        Ok(proof)
    }

    pub(in crate::commands::lab) async fn audit_delivery(
        &self, guard: Option<&RequestGuard>, verification: &Result<Verification, String>, report: &mut Value,
    ) {
        let result = match (guard, verification) {
            (Some(guard), Ok(outcome)) => self.observe_delivery(guard, outcome).await,
            _ => Err("Cannot verify delivery without the scoped receiver outcome".into()),
        };
        match result {
            Ok(proof) => report["delivery"] = proof,
            Err(reason) => {
                report["delivery"] = json!({"verified":false, "error":reason});
                *report = failed_report(report.take(), "delivery", &reason);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redelivery_must_preserve_the_exact_order_or_cancellation_and_drain_the_queue() {
        let spec = Delivery { order_id: "sample".into(), retry_after_ms: Some(1000), observe_ms: 5000, recover_after_commit: false, restart_receiver: false, restart_after_ack: false };
        for expected in [database(Some("sample"), Some("receipt"), false), database(None, None, true)] {
            let mut data = json!({"database":expected, "externalQueue":queue(1, None)});
            assert!(check_sample(&data, &expected, None).is_ok());
            assert!(check_sample(&data, &expected, Some(&spec)).is_err());
            data["externalQueue"] = queue(2, Some(2500));
            assert!(check_sample(&data, &expected, Some(&spec)).is_ok());
            for (key, value) in [("rows", json!(2)), ("receiptId", json!("other")), ("orderId", json!("wrong"))] {
                let mut bad = data.clone();
                bad["database"][key] = value;
                assert!(check_sample(&bad, &expected, Some(&spec)).is_err());
            }
            for (key, value) in [("pending", 1), ("enqueued", 3), ("acknowledged", 1), ("retryWrites", 1), ("retryAfterMs", 900), ("retryAfterMs", 5200)] {
                let mut bad = data.clone();
                bad["externalQueue"][key] = json!(value);
                assert!(check_sample(&bad, &expected, Some(&spec)).is_err());
            }
        }
    }

    #[test]
    fn a_second_exit_requires_three_receivers_a_dropped_get_and_the_same_acknowledged_order() {
        let order = database(Some("sample"), Some("receipt"), false);
        let mut proof = json!({
            "previousInstanceId":bh_routes::share::new_uuid(), "instanceId":bh_routes::share::new_uuid(),
            "afterAck":{
                "instanceId":bh_routes::share::new_uuid(), "receiverExitCode":88,
                "database":order, "externalQueue":queue(1, None),
            }
        });
        let check = |value: &Value| check_after_ack(value, &order, 1);
        assert_eq!(check(&proof).unwrap(), json!({
            "receiverExitCode":88, "rows":1, "pending":0, "acknowledged":1, "interruptedLookups":1
        }));
        assert!(check_after_ack(&proof, &order, 0).is_err());
        for (field, value) in [
            ("/instanceId", proof["instanceId"].clone()), ("/instanceId", proof["previousInstanceId"].clone()),
            ("/receiverExitCode", json!(87)), ("/database/receiptId", json!("other")), ("/database/rows", json!(2)),
            ("/externalQueue/pending", json!(1)), ("/externalQueue/enqueued", json!(2)),
            ("/externalQueue/acknowledged", json!(0)), ("/externalQueue/acknowledged", json!(2)),
        ] {
            let mut bad = proof.clone();
            *bad["afterAck"].pointer_mut(field).unwrap() = value;
            assert!(check(&bad).is_err(), "{field}");
        }
        proof.as_object_mut().unwrap().remove("afterAck");
        assert!(check(&proof).is_err());
    }

    #[test]
    fn recovery_requires_a_scoped_commit_before_the_only_ack() {
        let order = database(Some("sample"), Some("original"), false);
        let mut data = json!({
            "externalQueue":queue(1, None),
            "recovery":{
                "stage":"recovered", "workerExitCode":86, "runId":"run", "database":order, "recoveryWrites":0,
                "externalQueue":{"pending":1,"enqueued":1,"acknowledged":0,"retryAfterMs":null,"retryWrites":null}
            }
        });
        let proof = check_recovery(&data, "run", &order, None).unwrap();
        assert_eq!(proof["pendingAtExit"], 1);
        assert_eq!(proof["acknowledgedAfter"], 1);
        assert!(check_recovery(&data, "other", &order, None).is_err());
        assert!(check_recovery(&data, "run", &database(None, None, true), None).is_err());
        for (field, value) in [
            ("/recovery/workerExitCode", json!(0)), ("/recovery/recoveryWrites", json!(1)),
            ("/recovery/database/receiptId", json!("other")), ("/recovery/database/rows", json!(0)),
            ("/recovery/externalQueue/pending", json!(0)), ("/recovery/externalQueue/acknowledged", json!(1)),
            ("/externalQueue/enqueued", json!(2)), ("/externalQueue/acknowledged", json!(0)),
        ] {
            let mut bad = data.clone();
            *bad.pointer_mut(field).unwrap() = value;
            assert!(check_recovery(&bad, "run", &order, None).is_err(), "{field}");
        }
        let original = bh_routes::share::new_uuid();
        assert!(check_recovery(&data, "run", &order, Some(&original)).is_err());
        data["recovery"].as_object_mut().unwrap().remove("workerExitCode");
        data["recovery"]["stage"] = json!("receiver-restored");
        data["recovery"]["previousInstanceId"] = json!(original);
        data["recovery"]["instanceId"] = json!(bh_routes::share::new_uuid());
        data["recovery"]["receiverExitCode"] = json!(87);
        let check = |value: &Value| check_recovery(value, "run", &order, Some(&original));
        assert_eq!(check(&data).unwrap()["receiverExitCode"], 87);
        assert!(check_recovery(&data, "run", &order, None).is_err());
        for (field, value) in [
            ("instanceId", json!(original)), ("instanceId", json!("invalid")),
            ("previousInstanceId", json!(bh_routes::share::new_uuid())), ("receiverExitCode", json!(86)),
        ] {
            let mut bad = data.clone();
            bad["recovery"][field] = value;
            assert!(check(&bad).is_err());
        }
        data.as_object_mut().unwrap().remove("recovery");
        assert!(check_recovery(&data, "run", &order, None).is_err());
    }
}
