use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbFile {
    pub name: String,
    pub size_bytes: u64,
    pub has_wal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub local_path: String,
    pub size_bytes: u64,
    pub pulled_at_epoch_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSummary {
    pub name: String,
    pub row_count: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumn {
    pub name: String,
    pub decl_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSchema {
    pub name: String,
    pub row_count: Option<i64>,
    pub columns: Vec<TableColumn>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderDir {
    Asc,
    Desc,
}

pub type TableRow = serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TablePage {
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub total_rows: i64,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub row_count: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MutationResult {
    pub changes: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Error)]
pub enum DbError {
    #[error("adb not found: {0}")]
    AdbNotFound(String),
    #[error("command failed ({program} {args:?}): {stderr}")]
    CommandFailed {
        program: String,
        args: Vec<String>,
        stderr: String,
    },
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_file_serializes_snake_case() {
        let v = serde_json::to_value(DbFile {
            name: "app.db".into(),
            size_bytes: 4096,
            has_wal: true,
        })
        .unwrap();
        assert_eq!(v["name"], "app.db");
        assert_eq!(v["size_bytes"], 4096);
        assert_eq!(v["has_wal"], true);
    }

    #[test]
    fn snapshot_info_serializes_snake_case() {
        let v = serde_json::to_value(SnapshotInfo {
            local_path: "/tmp/app.db".into(),
            size_bytes: 8192,
            pulled_at_epoch_ms: 1726900000000,
        })
        .unwrap();
        assert_eq!(v["local_path"], "/tmp/app.db");
        assert_eq!(v["size_bytes"], 8192);
        assert_eq!(v["pulled_at_epoch_ms"], 1726900000000u64);
    }

    #[test]
    fn table_types_serialize_snake_case() {
        let summary = serde_json::to_value(TableSummary {
            name: "users".into(),
            row_count: Some(7),
        })
        .unwrap();
        assert_eq!(summary["name"], "users");
        assert_eq!(summary["row_count"], 7);

        let column = serde_json::to_value(TableColumn {
            name: "id".into(),
            decl_type: Some("INTEGER".into()),
        })
        .unwrap();
        assert_eq!(column["name"], "id");
        assert_eq!(column["decl_type"], "INTEGER");

        let column = serde_json::to_value(TableColumn {
            name: "id".into(),
            decl_type: None,
        })
        .unwrap();
        assert_eq!(column["decl_type"], serde_json::Value::Null);

        let schema = serde_json::to_value(TableSchema {
            name: "users".into(),
            row_count: Some(3),
            columns: vec![
                TableColumn {
                    name: "id".into(),
                    decl_type: Some("INTEGER".into()),
                },
                TableColumn {
                    name: "blob_free".into(),
                    decl_type: None,
                },
            ],
        })
        .unwrap();
        let object = schema.as_object().unwrap();
        assert_eq!(object.len(), 3);
        assert!(object.contains_key("name"));
        assert!(object.contains_key("row_count"));
        assert!(object.contains_key("columns"));
        assert_eq!(schema["name"], "users");
        assert_eq!(schema["row_count"], 3);
        assert_eq!(schema["columns"][0]["name"], "id");
        assert_eq!(schema["columns"][0]["decl_type"], "INTEGER");
        assert_eq!(schema["columns"][1]["decl_type"], serde_json::Value::Null);

        let page = serde_json::to_value(TablePage {
            columns: vec![TableColumn {
                name: "v".into(),
                decl_type: Some("TEXT".into()),
            }],
            rows: vec![serde_json::json!({"v": "a"})],
            total_rows: 1,
            offset: 0,
            limit: 50,
        })
        .unwrap();
        assert_eq!(page["total_rows"], 1);
        assert_eq!(page["offset"], 0);
        assert_eq!(page["limit"], 50);
        assert_eq!(page["rows"][0]["v"], "a");
    }

    #[test]
    fn query_result_serializes_snake_case() {
        let v = serde_json::to_value(QueryResult {
            columns: vec!["id".into(), "name".into()],
            rows: vec![vec![serde_json::json!(1), serde_json::json!("ada")]],
            row_count: 1,
            truncated: true,
            elapsed_ms: 12,
        })
        .unwrap();
        assert_eq!(v["columns"][0], "id");
        assert_eq!(v["rows"][0][0], 1);
        assert_eq!(v["rows"][0][1], "ada");
        assert_eq!(v["row_count"], 1);
        assert_eq!(v["truncated"], true);
        assert_eq!(v["elapsed_ms"], 12);
    }

    #[test]
    fn mutation_result_serializes_snake_case() {
        let v = serde_json::to_value(MutationResult {
            changes: 3,
            elapsed_ms: 5,
        })
        .unwrap();
        assert_eq!(v["changes"], 3);
        assert_eq!(v["elapsed_ms"], 5);
        assert_eq!(
            v,
            serde_json::json!({"changes": 3u64, "elapsed_ms": 5u64})
        );
    }
}
