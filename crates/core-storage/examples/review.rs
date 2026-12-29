use core_storage::{AsOf, GraphStore, Result, Snapshot, Store};

fn main() -> Result<()> {
    let db = Store::open("build.graph")?;
    let main = db.snapshot("main", AsOf::Head)?;
    let branch = db.fork("review", main.revision())?;
    let review = db.snapshot(&branch.name, AsOf::Head)?;
    assert_eq!(review.revision(), main.revision());
    Ok(())
}
