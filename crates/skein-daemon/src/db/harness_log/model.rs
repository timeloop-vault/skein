//! The model of a harness's last turn (#342): one walk of its `turn_cost`
//! rows, newest first by `id`, over `idx_harness_actions_harness_kind`,
//! stopping at the first row that qualifies.

use rusqlite::{OptionalExtension, params};

use super::Database;

// `CASE` keeps `json_*` off a malformed payload, which would fail the query.
const CLAUDE_MODEL_SQL: &str = "SELECT json_extract(payload, '$.model') FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'turn_cost' \
       AND CASE WHEN json_valid(payload) THEN \
             json_type(payload, '$.model') = 'text' \
             AND json_extract(payload, '$.model') NOT IN ('', '<synthetic>') \
             AND (harness_kind = 'claude' \
                  OR (harness_kind IS NULL AND json_type(payload, '$.usage') = 'object')) \
           END \
     ORDER BY id DESC LIMIT 1";

// The newest step of the session, whether or not it names a model: an older
// step's model is not the last turn's.
const OPENCODE_MODEL_SQL: &str = "SELECT \
         CASE WHEN json_type(payload, '$.model') = 'text' \
              THEN json_extract(payload, '$.model') END, \
         CASE WHEN json_type(payload, '$.provider') = 'text' \
              THEN json_extract(payload, '$.provider') END \
     FROM harness_actions \
     WHERE harness_id = ?1 AND kind = 'turn_cost' \
       AND CASE WHEN json_valid(payload) THEN \
             json_extract(payload, '$.session_id') = ?2 \
           END \
     ORDER BY id DESC LIMIT 1";

impl Database {
    /// The newest real model id of a Claude harness. `<synthetic>` rows
    /// (Claude Code's own stand-in answers) are passed over.
    pub fn latest_claude_model(&self, harness_id: &str) -> Result<Option<String>, String> {
        self.conn
            .lock()
            .query_row(CLAUDE_MODEL_SQL, params![harness_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    /// `<provider>/<model>` (or the bare model) of the newest step of
    /// `session_id`; `None` when that step names no model. Child sessions
    /// share the harness id, so the session is what keeps them out.
    pub fn latest_opencode_model(
        &self,
        harness_id: &str,
        session_id: &str,
    ) -> Result<Option<String>, String> {
        self.conn
            .lock()
            .query_row(OPENCODE_MODEL_SQL, params![harness_id, session_id], |r| {
                let model: Option<String> = r.get(0)?;
                let provider: Option<String> = r.get(1)?;
                Ok(model.filter(|m| !m.is_empty()).map(|model| {
                    match provider.filter(|p| !p.is_empty()) {
                        Some(provider) => format!("{provider}/{model}"),
                        None => model,
                    }
                }))
            })
            .optional()
            .map(Option::flatten)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::fresh_db;

    #[test]
    fn model_queries_walk_the_harness_kind_index_without_sorting() {
        let (_dir, db) = fresh_db();
        let conn = db.conn.lock();
        for (sql, args) in [(CLAUDE_MODEL_SQL, 1), (OPENCODE_MODEL_SQL, 2)] {
            let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan: Vec<String> = stmt
                .query_map(rusqlite::params_from_iter(vec!["x"; args]), |r| r.get(3))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            println!("{plan:?}");
            assert_eq!(plan.len(), 1, "{plan:?}");
            assert!(
                plan[0].contains("idx_harness_actions_harness_kind (harness_id=? AND kind=?)"),
                "{plan:?}"
            );
        }
    }
}
