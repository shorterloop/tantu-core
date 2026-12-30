# Tantu

Tantu stores a versioned property graph in a local file. Rust applications can create nodes, follow directed relationships, query earlier revisions and review changes on branches. No database server or model is required.

Start with the **tantu** crate. It brings in the model, storage, query and versioning crates automatically. The CLI and search integrations are separate.

```rust
use tantu::{Graph, Result};

fn main() -> Result<()> {
    let db = Graph::open_or_create("contacts.graph")?;
    let (person, company) = db.write(|tx| {
        let p = tx.node("Person", [("name", "Mira")])?;
        let c = tx.node("Company", [("name", "Cedar")])?;
        tx.connect(p, "WORKS_AT", c)?;
        Ok((p, c))
    })?;
    assert_eq!(db.neighbors(person, "WORKS_AT")?, vec![company]);
    Ok(())
}
```

Each run adds two new nodes in one revision. Keep their IDs for later reads. Pin a view with `db.view()?` to keep multiple reads consistent while other writers commit.

This is a developer preview. Use synthetic data. Earlier revisions retain deleted facts, and branches share one trust boundary.

[Examples and source](https://github.com/shorterloop/tantu-core) · [API](https://docs.rs/tantu) · [Issues](https://github.com/shorterloop/tantu-core/issues) · [Apache 2.0](https://github.com/shorterloop/tantu-core/blob/main/LICENSE)
