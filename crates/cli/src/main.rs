mod demo;
mod hybrid;
mod ingest;
use core_storage::*;
use graph_model::*;
use std::io::Write as IoWrite;
use std::process::ExitCode;
use versioning::{Plan, merge, revert};

const HELP: &str = "tantu init FILE
tantu mcp FILE [--writer BRANCH]
tantu demo FILE
tantu explore [FILE] [--no-open]
tantu inspect FILE
tantu search FILE BRANCH QUERY [REVISION]
tantu hybrid FILE BRANCH QUERY.json
tantu ingest FILE BRANCH BATCH.json
tantu branches FILE
tantu branch FILE NAME FROM_BRANCH
tantu import FILE BRANCH SNAPSHOT.json
tantu export FILE BRANCH [REVISION]
tantu diff FILE BEFORE AFTER
tantu merge FILE SOURCE TARGET [--apply SOURCE_HEAD TARGET_HEAD]
tantu revert FILE BRANCH CHANGESET [--apply TARGET_HEAD]
BEFORE and AFTER take a branch name or @revision. Output is JSON.";
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}

fn output(value: impl serde::Serialize) -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &value)?;
    writeln!(stdout).map_err(|e| Error::Storage(e.to_string()))
}
fn revision(s: &str) -> Result<RevisionId> {
    s.parse()
        .map(RevisionId)
        .map_err(|_| Error::UnknownRevision)
}
fn resolve(db: &Store, s: &str) -> Result<RevisionId> {
    match s.strip_prefix('@') {
        Some(id) => revision(id),
        None => Ok(db.snapshot(s, AsOf::Head)?.revision()),
    }
}
fn review(db: &Store, plan: Plan, args: &[String]) -> Result<()> {
    let source = plan.source().map(|b| b.head);
    let target = plan.target().head;
    if args.is_empty() {
        return output(
            serde_json::json!({"source":source,"target":target,"base":plan.base(),"changes":plan.changes(),"conflicts":plan.conflicts().iter().map(|c|serde_json::json!({"entity":format!("{:?}",c.entity),"field":c.field})).collect::<Vec<_>>()}),
        );
    }
    let valid = match (source, args) {
        (Some(s), [flag, a, b]) => flag == "--apply" && revision(a)? == s && revision(b)? == target,
        (None, [flag, b]) => flag == "--apply" && revision(b)? == target,
        _ => false,
    };
    if !valid {
        if source.is_some() && matches!(args,[flag,_,_] if flag=="--apply") {
            eprintln!("Reviewed heads changed or invalid. Run the merge preview again.");
        }
        return Err(Error::InvalidSelection);
    }
    output(plan.apply(db)?)
}
fn run(args: &[String]) -> Result<()> {
    if let [command, options @ ..] = args
        && command == "explore"
    {
        let open = options.last().is_none_or(|s| s != "--no-open");
        let path = match &options[..options.len() - usize::from(!open)] {
            [] => None,
            [file] if !file.starts_with("--") => Some(file.as_str()),
            _ => return Err(Error::InvalidSelection),
        };
        return inspector::explore(path, open);
    }
    let [command, path, rest @ ..] = args else {
        return Err(Error::InvalidSelection);
    };
    if command == "mcp" {
        let writer = match rest {
            [] => None,
            [flag, name] if flag == "--writer" => Some(name.as_str()),
            _ => return Err(Error::InvalidSelection),
        };
        return mcp::serve(path, writer);
    }
    if command == "demo" && rest.is_empty() {
        demo::create(path)?;
        return output(Store::open(path)?.branches()?);
    }
    if command == "init" && rest.is_empty() {
        return output(Store::create(path)?.graph_id());
    }
    if command == "inspect" && rest.is_empty() {
        return inspector::serve(path);
    }
    if let ("ingest", [branch, input]) = (command.as_str(), rest) {
        return ingest::run(path, branch, input);
    }
    if let ("hybrid", [branch, input]) = (command.as_str(), rest) {
        return hybrid::run(path, branch, input);
    }
    if let ("search", [branch, input, opts @ ..]) = (command.as_str(), rest) {
        let at = match opts {
            [] => AsOf::Head,
            [id] => AsOf::Revision(revision(id)?),
            _ => return Err(Error::InvalidSelection),
        };
        let view = Store::inspect_at(path, branch, at, None)?;
        let search = search::Search::build(&view, None)?;
        let hits=search.keywords(input,20)?.into_iter().map(|h|serde_json::json!({"id":h.node.id,"score":h.score,"labels":h.node.labels,"evidence":h.node.facts.evidence})).collect::<Vec<_>>();
        return output(serde_json::json!({"revision":view.revision(),"hits":hits}));
    }
    let db = Store::open(path)?;
    match (command.as_str(), rest) {
        ("branches", []) => output(db.branches()?),
        ("branch", [name, from]) => output(db.fork(name, resolve(&db, from)?)?),
        ("import", [branch, input]) => {
            let file = std::fs::File::open(input).map_err(|e| Error::Storage(e.to_string()))?;
            let data: Data = serde_json::from_reader(std::io::BufReader::new(file))?;
            let mut tx = db.begin(branch, db.snapshot(branch, AsOf::Head)?.revision())?;
            for n in data.nodes {
                tx.stage(Mutation::PutNode(n))?;
            }
            for e in data.edges {
                tx.stage(Mutation::PutEdge(e))?;
            }
            output(tx.commit()?)
        }
        ("export", [branch]) | ("export", [branch, _]) => {
            let at = rest
                .get(1)
                .map(|s| revision(s).map(AsOf::Revision))
                .transpose()?
                .unwrap_or(AsOf::Head);
            let view = db.snapshot(branch, at)?;
            output(Data {
                nodes: view.nodes()?,
                edges: view.edges()?,
            })
        }
        ("diff", [a, b]) => output(db.diff(resolve(&db, a)?, resolve(&db, b)?)?),
        ("merge", [a, b, opts @ ..]) => review(&db, merge(&db, a, b)?, opts),
        ("revert", [branch, id, opts @ ..]) => review(
            &db,
            revert(&db, branch, ChangesetId(revision(id)?.0))?,
            opts,
        ),
        _ => Err(Error::InvalidSelection),
    }
}
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:?}");
            ExitCode::from(match e {
                Error::InvalidSelection => 2,
                Error::StaleHead { .. }
                | Error::Conflicts
                | Error::AmbiguousBase
                | Error::UniqueViolation => 3,
                _ => 1,
            })
        }
    }
}
