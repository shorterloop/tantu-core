//! In-memory retrieval over a single authorized, pinned snapshot.
mod vector;
use core_storage::{Error, Result, Snapshot, View};
use graph_model::*;
use tantivy::{
    Index, IndexReader, TantivyDocument, Term,
    collector::TopDocs,
    doc,
    query::{BooleanQuery, PhraseQuery, Query, TermQuery},
    schema::{Field, IndexRecordOption, STORED, Schema, TEXT, Value as TantivyValue},
};
pub use vector::*;

/// Search never accepts a different graph or revision after construction.
/// Drop the index and its view before offline maintenance.
pub struct Search<'a> {
    view: &'a View,
    nodes: Vec<Node>,
    reader: IndexReader,
    text: Field,
    slot: Field,
    at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub struct Hit<'a> {
    pub node: &'a Node,
    pub score: f32,
}

fn unavailable(_: tantivy::TantivyError) -> Error {
    Error::Storage("text index unavailable".into())
}

impl<'a> Search<'a> {
    pub fn build(view: &'a View, at: Option<Instant>) -> Result<Self> {
        let mut schema = Schema::builder();
        let text = schema.add_text_field("text", TEXT);
        let slot = schema.add_u64_field("slot", STORED);
        let index = Index::create_in_ram(schema.build());
        let mut writer = index
            .writer_with_num_threads(1, 20_000_000)
            .map_err(unavailable)?;
        let mut nodes = Vec::new();
        for n in view.nodes()? {
            if at.is_some_and(|t| !n.facts.validity.contains(t)) {
                continue;
            }
            let mut document = doc!(slot=>nodes.len() as u64);
            for label in &n.labels {
                document.add_text(text, label);
            }
            for (key, value) in &n.facts.properties {
                if !key.starts_with("_tantu.")
                    && let Value::Text(content) = value
                {
                    document.add_text(text, content);
                }
            }
            writer.add_document(document).map_err(unavailable)?;
            nodes.push(n);
        }
        writer.commit().map_err(unavailable)?;
        writer.wait_merging_threads().map_err(unavailable)?;
        let reader = index.reader().map_err(unavailable)?;
        Ok(Self {
            view,
            nodes,
            reader,
            text,
            slot,
            at,
        })
    }
    pub fn revision(&self) -> RevisionId {
        self.view.revision()
    }
    pub fn effective_time(&self) -> Option<Instant> {
        self.at
    }
    /// Require every keyword. Double quotes around the whole input require a phrase.
    pub fn keywords(&self, input: &str, limit: usize) -> Result<Vec<Hit<'_>>> {
        if limit == 0 || self.nodes.is_empty() {
            return Ok(vec![]);
        }
        let input = input.trim();
        let phrase = input.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
        let searcher = self.reader.searcher();
        let mut tokenizer = searcher
            .index()
            .tokenizer_for_field(self.text)
            .map_err(unavailable)?;
        let mut stream = tokenizer.token_stream(phrase.unwrap_or(input));
        let mut terms = Vec::new();
        while let Some(token) = stream.next() {
            if terms.len() >= 64 {
                return Err(Error::InvalidSelection);
            }
            terms.push(Term::from_field_text(self.text, &token.text));
        }
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let query: Box<dyn Query> = if phrase.is_some() && terms.len() > 1 {
            Box::new(PhraseQuery::new(terms))
        } else {
            Box::new(BooleanQuery::intersection(
                terms
                    .into_iter()
                    .map(|t| {
                        Box::new(TermQuery::new(t, IndexRecordOption::WithFreqs)) as Box<dyn Query>
                    })
                    .collect(),
            ))
        };
        // Rank all matches before truncating so segment order cannot break a tie.
        let results = searcher
            .search(
                &query,
                &TopDocs::with_limit(self.nodes.len()).order_by_score(),
            )
            .map_err(unavailable)?;
        let mut hits = Vec::with_capacity(results.len());
        for (score, address) in results {
            let document: TantivyDocument = searcher.doc(address).map_err(unavailable)?;
            let node = document
                .get_first(self.slot)
                .and_then(|v| v.as_u64())
                .and_then(|i| self.nodes.get(i as usize))
                .ok_or(Error::InvalidIndex)?;
            hits.push(Hit { node, score });
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.node.id.cmp(&b.node.id)));
        hits.truncate(limit);
        Ok(hits)
    }
}
