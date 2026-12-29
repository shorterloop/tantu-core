use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    stream: u64,
    previous: u64,
    cursor: u64,
    changes: Vec<ChangeInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeInput {
    id: NodeId,
    version: u64,
    remove: Option<bool>,
    document: Option<Document>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    source: String,
    observed_at: Instant,
    extraction: String,
    confirmed: bool,
    #[serde(default)]
    locator: std::collections::BTreeMap<String, Value>,
    text: String,
    vector: Option<hybrid::Vector>,
}

impl ChangeInput {
    fn convert(self) -> Result<SourceChange> {
        let Self {
            id,
            version,
            remove,
            document,
        } = self;
        let document = match (remove.unwrap_or(false), document) {
            (true, None) => None,
            (false, Some(d)) => {
                let mut node = Node {
                    id,
                    labels: ["Document".into()].into(),
                    facts: Facts {
                        properties: [
                            ("text".into(), Value::Text(d.text)),
                            ("confirmed".into(), Value::Boolean(d.confirmed)),
                            ("extraction".into(), Value::Text(d.extraction)),
                        ]
                        .into(),
                        evidence: vec![Evidence {
                            source: d.source,
                            version: version.to_string(),
                            observed_at: Some(d.observed_at),
                            locator: d.locator,
                        }],
                        ..Default::default()
                    },
                };
                if let Some(vector) = d.vector {
                    vector.embedding()?.attach(&mut node)?;
                }
                Some(node)
            }
            _ => return Err(Error::InvalidSelection),
        };
        Ok(SourceChange {
            id,
            version,
            document,
        })
    }
}
pub fn run(path: &str, branch: &str, input: &str) -> Result<()> {
    let batch: Batch =
        serde_json::from_slice(&std::fs::read(input).map_err(|_| Error::InvalidSelection)?)
            .map_err(|_| Error::InvalidSelection)?;
    let changes = batch
        .changes
        .into_iter()
        .map(ChangeInput::convert)
        .collect::<Result<_>>()?;
    output(Store::open(path)?.import_batch(
        branch,
        ImportBatch {
            stream: batch.stream,
            previous: batch.previous,
            cursor: batch.cursor,
            changes,
        },
    )?)
}
