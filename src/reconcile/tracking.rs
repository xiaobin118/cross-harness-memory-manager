use super::{Action, Observation};
use crate::{Error, Result, store::Receipt};
use rusqlite::{Transaction, params};

impl Observation {
    /// A central version can have many observations. Guard the binding position
    /// independently so a concurrent scan cannot replace a newer local branch.
    pub(crate) fn apply(
        &self,
        tx: &Transaction<'_>,
        memory: &str,
        receipt: &Receipt,
    ) -> Result<()> {
        let source = self.source_id.as_str();
        let local = self.local.as_ref().map(serde_json::to_string).transpose()?;
        let advance = matches!(
            self.action,
            Action::Created | Action::Adopted | Action::Confirmed
        );
        if (self.action == Action::Created) != self.previous.is_none()
            || (self.action == Action::Conflict) != self.conflict_id.is_some()
            || (local.is_none() && !matches!(self.action, Action::Missing | Action::Review))
            || (local.is_some() && self.action == Action::Missing)
        {
            return Err(Error::InvalidInput);
        }
        if let Some(conflict) = &self.conflict_id {
            let opened: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM conflicts
                 WHERE conflict_id=?1 AND memory_id=?2 AND position=?3 AND status='open')",
                params![conflict, memory, receipt.position],
                |row| row.get(0),
            )?;
            if !opened {
                return Err(Error::InvalidInput);
            }
        }

        let changed = if let Some(previous) = self.previous {
            tx.execute(
                "UPDATE conflicts SET status='superseded'
                 WHERE status='open' AND memory_id=?1 AND conflict_id IS NOT ?2
                   AND conflict_id=(SELECT conflict_id FROM bindings
                      WHERE source_id=?3 AND memory_id=?1 AND root_id=?4 AND position=?5)",
                params![memory, self.conflict_id, source, self.root_id, previous],
            )?;
            // Keep the last readable reference across gaps. Its sensitivity
            // must survive a disappearance, restart or malformed replacement.
            // A v1 binding has no root until its first verified snapshot.
            tx.execute(
                "UPDATE bindings SET position=?1, last_body=coalesce(?2,last_body), last_head=?3, last_action=?4,
                    last_rejected=CASE WHEN ?2 IS NULL THEN last_rejected ELSE ?4='rejected' END,
                    root_id=?9,
                    conflict_id=?5, baseline=CASE WHEN ?6 THEN ?2 ELSE baseline END,
                    version=CASE WHEN ?6 THEN ?3 ELSE version END
                 WHERE source_id=?7 AND memory_id=?8 AND position=?10
                   AND (root_id=?9 OR (root_id IS NULL AND ?2 IS NOT NULL))",
                params![
                    receipt.position,
                    local,
                    receipt.version,
                    if self.action == Action::Review && local.is_none() { "unreadable" } else { self.action.as_str() },
                    self.conflict_id,
                    advance,
                    source,
                    memory,
                    self.root_id,
                    previous
                ],
            )?
        } else {
            tx.execute(
                "INSERT INTO bindings(binding_id, source_id, memory_id, root_id, position,
                    baseline, last_body, version, last_head, last_action)
                 VALUES (?1,?1,?2,?3,?4,?5,?5,?6,?6,?7) ON CONFLICT(source_id) DO NOTHING",
                params![
                    source,
                    memory,
                    self.root_id,
                    receipt.position,
                    local,
                    receipt.version,
                    self.action.as_str()
                ],
            )?
        };
        if changed != 1 {
            return Err(Error::StaleVersion);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Observation};
    use crate::{Error, Result, store::Receipt};
    use rusqlite::Connection;

    #[test]
    fn observation_watermark_guards_edits_at_the_same_version() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("../../migrations/001_core.sql"))?;
        db.execute_batch(include_str!("../../migrations/002_observations.sql"))?;
        db.execute_batch(include_str!("../../migrations/003_review.sql"))?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "INSERT INTO events(event_id,memory_id,scope,version,correlation_id,payload)
             VALUES ('first','m','s',1,'first','[{}]'), ('second','m','s',1,'second','[{}]');
             INSERT INTO bindings(binding_id,source_id,root_id,memory_id,position,version)
             VALUES ('src','src','root','m',1,1);",
        )?;
        let mut edit = Observation {
            source_id: crate::model::SourceId::stored("src".into()),
            root_id: "root".into(),
            previous: Some(1),
            local: None,
            action: Action::Missing,
            conflict_id: None,
        };
        let receipt = Receipt {
            version: 1,
            position: 2,
        };
        assert!(edit.apply(&tx, "other", &receipt).is_err());
        edit.root_id = "another".into();
        assert!(edit.apply(&tx, "m", &receipt).is_err());
        edit.root_id = "root".into();
        edit.apply(&tx, "m", &receipt)?;
        assert!(matches!(
            edit.apply(&tx, "m", &receipt),
            Err(Error::StaleVersion)
        ));
        Ok(())
    }
}
