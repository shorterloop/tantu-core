use super::*;
use search::{Embedding, Hybrid, Metric, Mode, Search};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Vector {
    model: String,
    metric: String,
    values: Vec<f32>,
}
impl Vector {
    pub(crate) fn embedding(&self) -> Result<Embedding<'_>> {
        let metric = match self.metric.as_str() {
            "cosine" => Metric::Cosine,
            "squared_l2" => Metric::SquaredL2,
            _ => return Err(Error::InvalidIndex),
        };
        Ok(Embedding {
            model: &self.model,
            metric,
            values: &self.values,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    text: String,
    vector: Vector,
    limit: Option<usize>,
    revision: Option<RevisionId>,
    effective: Option<Instant>,
    exact: Option<bool>,
}
pub fn run(path: &str, branch: &str, input: &str) -> Result<()> {
    let req: Request =
        serde_json::from_slice(&std::fs::read(input).map_err(|_| Error::InvalidSelection)?)
            .map_err(|_| Error::InvalidSelection)?;
    let view = Store::inspect_at(
        path,
        branch,
        req.revision.map_or(AsOf::Head, AsOf::Revision),
        None,
    )?;
    let query = req.vector.embedding()?;
    let limit = req.limit.unwrap_or(10);
    if !(1..=100).contains(&limit) {
        return Err(Error::InvalidSelection);
    }
    let index = Hybrid::build(
        Search::build(&view, req.effective)?,
        query.model,
        query.metric,
        query.values.len(),
    )?;
    let mode = if req.exact.unwrap_or(false) {
        Mode::Exact
    } else {
        Mode::Approximate
    };
    let results = index.retrieve(&req.text, query, limit, mode)?;
    let hits=results.into_iter().map(|hit|{
 let paths=hit.paths.iter().map(|p|json!({"nodes":p.nodes,"edges":p.edges})).collect::<Vec<_>>();
 json!({"id":hit.node.id,"labels":hit.node.labels,"score":hit.score,"distance":hit.distance,"bm25":hit.bm25,"evidence":hit.node.facts.evidence,"paths":paths})
 }).collect::<Vec<_>>();
    output(json!({"graph":view.graph_id(),"revision":view.revision(),"hits":hits}))
}
