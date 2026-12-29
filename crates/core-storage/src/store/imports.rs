use super::*;

/// A connector owns a stable, opaque ID per document or extracted record.
pub struct ImportBatch {
    pub stream: u64,
    pub previous: u64,
    pub cursor: u64,
    pub changes: Vec<SourceChange>,
}

pub struct SourceChange {
    pub id: NodeId,
    pub version: u64,
    /// None is an explicit removal. Omission from a batch never removes data.
    pub document: Option<Node>,
}

fn pair(a: u64, b: u64) -> u128 {
    (u128::from(a) << 64) | u128::from(b)
}

impl View {
    // Reverse range over changes to this key only. Forks inherit the pinned prefix.
    fn import_value(&self, key: &str) -> Result<Option<(u64, u128)>> {
        let meta = self.read.open_table(META)?;
        let first = format!("{key}/");
        let last = format!("{key}/{:020}", self.lineage[0]);
        for row in meta.range(first.as_str()..=last.as_str())?.rev() {
            let (k, v) = row?;
            let r = k.value()[first.len()..].parse().map_err(storage)?;
            if self.includes(r) {
                return Ok(Some((r, v.value())));
            }
        }
        Ok(None)
    }
    pub fn import_cursor(&self, stream: u64) -> Result<u64> {
        Ok(self
            .import_value(&format!("cursor/{stream}"))?
            .map_or(0, |(_, v)| v as u64))
    }
    /// Compare a citation to this snapshot without changing the historical citation.
    pub fn citation_current(&self, id: NodeId, citation: &Evidence) -> Result<bool> {
        Ok(self.node(id)?.is_some_and(|node| {
            node.facts
                .evidence
                .iter()
                .any(|e| e.source == citation.source && e.version == citation.version)
        }))
    }
}

impl Store {
    /// Host-only consent for future imports of this opaque ID across this file.
    pub fn authorize_reimport(&self, id: NodeId) -> Result<()> {
        let tx = self.db.begin_write()?;
        tx.open_table(META)?
            .remove(format!("blocked/{}", id.0).as_str())?;
        tx.commit()?;
        Ok(())
    }
    pub fn import_batch(&self, branch: &str, batch: ImportBatch) -> Result<RevisionId> {
        let head = self.snapshot(branch, AsOf::Head)?.revision();
        let mut write = self.begin(branch, head)?;
        let stream = batch.stream;
        let key = format!("cursor/{stream}");
        let last = write.base.import_value(&key)?;
        let current = last.map_or(0, |(_, v)| v as u64);
        let replay = current == batch.cursor;
        let stamp = pair(batch.previous, batch.cursor);
        let count = batch.changes.len() as u128;
        if batch.cursor <= batch.previous
            || (!replay && batch.previous != current)
            || (replay
                && (last.map(|(_, v)| v) != Some(stamp)
                    || write
                        .base
                        .import_value(&format!("size/{stream}"))?
                        .map(|(_, v)| v)
                        != Some(count)))
        {
            return Err(Error::ImportConflict);
        }
        write.import_meta.insert(key, stamp);
        write.import_meta.insert(format!("size/{stream}"), count);
        for SourceChange {
            id,
            version,
            document,
        } in batch.changes
        {
            if write
                .base
                .read
                .open_table(META)?
                .get(format!("blocked/{}", id.0).as_str())?
                .is_some()
            {
                return Err(Error::ForgottenSource);
            }
            let key = format!("source/{}", id.0);
            let before = write.base.node(id)?;
            let prior = write.base.import_value(&key)?;
            let value = pair(stream, version);
            if version == 0 || write.import_meta.insert(key, value).is_some() {
                return Err(Error::ImportConflict);
            }
            if let Some(node) = &document {
                let [e] = node.facts.evidence.as_slice() else {
                    return Err(Error::InvalidSelection);
                };
                if node.id != id
                    || e.source.trim().is_empty()
                    || e.version != version.to_string()
                    || e.observed_at.is_none()
                    || !matches!(node.facts.properties.get("extraction"),Some(Value::Text(s)) if !s.trim().is_empty())
                    || !matches!(
                        node.facts.properties.get("confirmed"),
                        Some(Value::Boolean(_))
                    )
                {
                    return Err(Error::InvalidSelection);
                }
            }
            match prior {
                None if before.is_some() || document.is_none() || replay => {
                    return Err(Error::ImportConflict);
                }
                Some((r, v)) => {
                    if v >> 64 != u128::from(stream)
                        || v > value
                        || (replay && Some(r) != last.map(|(r, _)| r))
                    {
                        return Err(Error::ImportConflict);
                    }
                    if v == value && before == document {
                        continue;
                    }
                    if replay || v == value {
                        return Err(Error::ImportConflict);
                    }
                    if let Some(old) = before.as_ref() {
                        let [e] = old.facts.evidence.as_slice() else {
                            return Err(Error::ImportConflict);
                        };
                        if e.version != (v as u64).to_string()
                            || document
                                .as_ref()
                                .is_some_and(|n| n.facts.evidence[0].source != e.source)
                        {
                            return Err(Error::ImportConflict);
                        }
                    }
                }
                _ => {}
            }
            write.stage(document.map_or(Mutation::DeleteNode(id), Mutation::PutNode))?;
        }
        if replay { Ok(head) } else { write.commit() }
    }
}
