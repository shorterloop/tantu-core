//! Offline maintenance prototype. The host must prevent new opens during replacement.
use super::*;

fn marker(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".maintenance");
    name.into()
}

pub(super) fn check(path: &Path) -> Result<()> {
    if marker(path).try_exists().map_err(storage)? {
        return Err(storage("offline rewrite active or interrupted"));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PurgePlan {
    pub graph: GraphId,
    pub generation: u128,
    pub heads: BTreeMap<String, u64>,
    pub nodes: BTreeSet<NodeId>,
    pub edges: BTreeSet<EdgeId>,
    pub cited_by_nodes: BTreeSet<NodeId>,
    pub cited_by_edges: BTreeSet<EdgeId>,
}

fn sources(
    read: &ReadTransaction,
    codec: &Codec,
    forget: &BTreeSet<NodeId>,
) -> Result<BTreeSet<String>> {
    let mut keys = BTreeSet::new();
    let nodes = read.open_table(NODES)?;
    for id in forget {
        for row in nodes.range((id.0, 0)..=(id.0, u64::MAX))? {
            let (key, data) = row?;
            let bytes = codec.decode(Kind::Node, id.0, key.value().1, data.value())?;
            if !bytes.is_empty() {
                let node: Node = serde_json::from_slice(&bytes)?;
                if node.labels.contains("Document") {
                    keys.extend(node.facts.evidence.into_iter().map(|e| e.source));
                }
            }
        }
    }
    Ok(keys)
}

fn redact(kind: Kind, bytes: &[u8], keys: &BTreeSet<String>) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() || keys.is_empty() {
        return Ok(None);
    }
    macro_rules! clean {
        ($record:ty) => {{
            let mut item: $record = serde_json::from_slice(bytes)?;
            let evidence = &mut item.facts.evidence;
            let before = evidence.len();
            evidence.retain(|e| !keys.contains(&e.source));
            if before == evidence.len() {
                Ok(None)
            } else {
                // A surviving record may have been embedded with the old citation.
                for key in ["_tantu.embedding", "_tantu.model", "_tantu.metric"] {
                    item.facts.properties.remove(key);
                }
                Ok(Some(serde_json::to_vec(&item)?))
            }
        }};
    }
    match kind {
        Kind::Node => clean!(Node),
        Kind::Edge => clean!(Edge),
        _ => unreachable!(),
    }
}

fn scope(read: &ReadTransaction, codec: &Codec, forget: &BTreeSet<NodeId>) -> Result<PurgePlan> {
    let mut removed = BTreeSet::new();
    for table in [IN, OUT] {
        let index = read.open_table(table)?;
        for id in forget {
            for row in index.range((id.0, 0, 0)..=(id.0, u64::MAX, u128::MAX))? {
                removed.insert(EdgeId(row?.0.value().2));
            }
        }
    }

    let generation = read
        .open_table(META)?
        .get("generation")?
        .map_or(0, |v| v.value());
    let mut heads = BTreeMap::new();
    for row in read.open_table(HEADS)?.iter()? {
        let (k, v) = row?;
        heads.insert(k.value().to_owned(), v.value());
    }
    let keys = sources(read, codec, forget)?;
    let mut cited_by_nodes = BTreeSet::new();
    let mut cited_by_edges = BTreeSet::new();
    if !keys.is_empty() {
        for (table, kind) in [(NODES, Kind::Node), (EDGES, Kind::Edge)] {
            for row in read.open_table(table)?.iter()? {
                let (key, data) = row?;
                let (id, r) = key.value();
                let bytes = codec.decode(kind, id, r, data.value())?;
                if redact(kind, &bytes, &keys)?.is_some() {
                    match kind {
                        Kind::Node if !forget.contains(&NodeId(id)) => {
                            cited_by_nodes.insert(NodeId(id));
                        }
                        Kind::Edge if !removed.contains(&EdgeId(id)) => {
                            cited_by_edges.insert(EdgeId(id));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(PurgePlan {
        graph: codec.id,
        cited_by_nodes,
        cited_by_edges,
        generation,
        heads,
        nodes: forget.clone(),
        edges: removed,
    })
}

impl Store {
    pub fn preview_purge(&self, forget: &BTreeSet<NodeId>) -> Result<PurgePlan> {
        scope(&self.db.begin_read()?, &self.codec, forget)
    }

    /// Keep a trusted copy of the reviewed plan and both keys until success.
    /// Calling this again resumes a fenced replacement on either side of rename.
    pub fn apply_purge(
        path: impl AsRef<Path>,
        old_key: &[u8; 32],
        new_key: &[u8; 32],
        plan: &PurgePlan,
    ) -> Result<BTreeSet<EdgeId>> {
        Self::rewrite(
            path.as_ref(),
            old_key,
            new_key,
            &plan.nodes,
            Some(plan),
            None,
        )
    }

    /// Offline protected export. Never overwrite another file.
    pub fn protected_backup(
        path: impl AsRef<Path>,
        dest: impl AsRef<Path>,
        key: &[u8; 32],
        backup_key: &[u8; 32],
    ) -> Result<()> {
        Self::rewrite(
            path.as_ref(),
            key,
            backup_key,
            &BTreeSet::new(),
            None,
            Some(dest.as_ref()),
        )
        .map(|_| ())
    }

    /// Rebuild a protected graph under a new key. Removes selected IDs in every
    /// revision and every edge ID that ever touched them, including rewired edges.
    /// The caller must fence the path, stop other clients and manage both keys
    /// until it confirms which generation is installed. No automatic source erasure.
    pub fn rewrite_protected(
        path: impl AsRef<Path>,
        old_key: &[u8; 32],
        new_key: &[u8; 32],
        forget: &BTreeSet<NodeId>,
    ) -> Result<BTreeSet<EdgeId>> {
        Self::rewrite(path.as_ref(), old_key, new_key, forget, None, None)
    }

    fn rewrite(
        path: &Path,
        old_key: &[u8; 32],
        new_key: &[u8; 32],
        forget: &BTreeSet<NodeId>,
        expected: Option<&PurgePlan>,
        backup: Option<&Path>,
    ) -> Result<BTreeSet<EdgeId>> {
        if old_key == new_key && (expected.is_some() || backup.is_some()) {
            return Err(Error::InvalidSelection);
        }
        let fence = marker(path);
        let resume = fence.try_exists().map_err(storage)?;
        if expected.is_none() {
            check(path)?;
        }
        if resume {
            let info = std::fs::symlink_metadata(&fence).map_err(storage)?;
            if !info.is_file() || info.len() != 0 {
                return Err(Error::InvalidSelection);
            }
        }
        if let Some(dest) = backup {
            check(dest)?;
        }
        if std::fs::symlink_metadata(path)
            .map_err(storage)?
            .file_type()
            .is_symlink()
        {
            return Err(storage("use the original file path"));
        }
        let parent = backup
            .unwrap_or(path)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let source = Database::open(path)?;
        let read = source.begin_read()?;
        if resume
            && let Some(plan) = expected
            && let Ok(installed) = Codec::unlock(&read, Some(new_key))
        {
            let current = scope(&read, &installed, forget)?;
            if current.graph != plan.graph
                || current.heads != plan.heads
                || Some(current.generation) != plan.generation.checked_add(1)
                || !current.edges.is_empty()
            {
                return Err(Error::StaleCheckpoint);
            }
            let meta = read.open_table(META)?;
            for id in forget {
                if meta.get(format!("blocked/{}", id.0).as_str())?.is_none() {
                    return Err(Error::StaleCheckpoint);
                }
            }
            std::fs::remove_file(fence).map_err(storage)?;
            return Ok(plan.edges.clone());
        }
        let old = Codec::unlock(&read, Some(old_key))?;
        let new = Codec::new(old.id, Some(new_key));
        let plan = scope(&read, &old, forget)?;
        if expected.is_some_and(|p| p != &plan) {
            return Err(Error::StaleCheckpoint);
        }
        let keys = sources(&read, &old, forget)?;
        let removed = plan.edges;
        let tmp = tempfile::Builder::new()
            .prefix(".tantu-rewrite-")
            .tempfile_in(parent)
            .map_err(storage)?
            .into_temp_path();
        {
            let dest = Database::create(&tmp)?;
            let write = dest.begin_write()?;
            new.write_header(&write)?;
            macro_rules! copy_table {
                ($table:expr,$keep:expr) => {{
                    let mut output = write.open_table($table)?;
                    for row in read.open_table($table)?.iter()? {
                        let (key, value) = row?;
                        if ($keep)(key.value()) {
                            output.insert(key.value(), value.value())?;
                        }
                    }
                }};
            }
            copy_table!(META, |key: &str| {
                let source = key
                    .strip_prefix("source/")
                    .and_then(|s| s.split_once('/'))
                    .and_then(|(id, _)| id.parse().ok())
                    .map(NodeId);
                !key.starts_with("checkpoint/") && !source.is_some_and(|id| forget.contains(&id))
            });
            for id in forget {
                write
                    .open_table(META)?
                    .insert(format!("blocked/{}", id.0).as_str(), 1)?;
            }
            let generation = read
                .open_table(META)?
                .get("generation")?
                .map_or(0, |v| v.value());
            write.open_table(META)?.insert(
                "generation",
                generation
                    .checked_add(1)
                    .ok_or_else(|| storage("generation overflow"))?,
            )?;
            copy_table!(HEADS, |_| true);
            match read.open_table(index::UNIQUE) {
                Ok(table) => {
                    let mut out = write.open_table(index::UNIQUE)?;
                    for row in table.iter()? {
                        let (key, value) = row?;
                        let plain = old.decode(Kind::Index, key.value(), 0, value.value())?;
                        let encoded = new.encode(Kind::Index, key.value(), 0, plain)?;
                        out.insert(key.value(), encoded.as_slice())?;
                    }
                }
                Err(redb::TableError::TableDoesNotExist(_)) => {}
                Err(e) => return Err(e.into()),
            }
            copy_table!(HISTORY, |_| true);
            copy_table!(CHANGED, |(_, edge, id)| if edge {
                !removed.contains(&EdgeId(id))
            } else {
                !forget.contains(&NodeId(id))
            });
            for table in [IN, OUT] {
                copy_table!(table, |(node, _, edge)| !forget.contains(&NodeId(node))
                    && !removed.contains(&EdgeId(edge)));
            }
            for (table, kind) in [(NODES, Kind::Node), (EDGES, Kind::Edge)] {
                let mut output = write.open_table(table)?;
                for row in read.open_table(table)?.iter()? {
                    let (key, value) = row?;
                    let (id, r) = key.value();
                    let skip = match kind {
                        Kind::Node => forget.contains(&NodeId(id)),
                        Kind::Edge => removed.contains(&EdgeId(id)),
                        Kind::Header | Kind::Index => unreachable!(),
                    };
                    if !skip {
                        let bytes = old.decode(kind, id, r, value.value())?;
                        let bytes = redact(kind, &bytes, &keys)?.unwrap_or(bytes);
                        let encoded = new.encode(kind, id, r, bytes)?;
                        output.insert((id, r), encoded.as_slice())?;
                    }
                }
            }
            write.commit()?;
        }
        // No publication until the replacement has been committed, closed and reopened.
        {
            let check = Database::open(&tmp)?;
            Codec::unlock(&check.begin_read()?, Some(new_key))?;
        }
        std::fs::File::options()
            .write(true)
            .open(&tmp)
            .and_then(|f| f.sync_all())
            .map_err(storage)?;
        if let Some(dest) = backup {
            tmp.persist_noclobber(dest).map_err(storage)?;
            #[cfg(unix)]
            std::fs::File::open(parent)
                .and_then(|f| f.sync_all())
                .map_err(storage)?;
            return Ok(removed);
        }
        // Windows cannot replace a live redb file. Block cooperating opens
        // across the gap. A crash leaves a marker for host recovery.
        if !resume {
            std::fs::File::create_new(&fence)
                .map_err(storage)?
                .sync_all()
                .map_err(storage)?;
            #[cfg(unix)]
            std::fs::File::open(parent)
                .and_then(|f| f.sync_all())
                .map_err(storage)?;
        }
        drop(read);
        drop(source);
        let result = tmp.persist(path);
        if result.is_err() && expected.is_none() {
            std::fs::remove_file(&fence).map_err(storage)?;
        }
        result.map_err(storage)?;
        #[cfg(unix)]
        std::fs::File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(storage)?;
        std::fs::remove_file(fence).map_err(storage)?;
        Ok(removed)
    }
}
