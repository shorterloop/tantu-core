//! Two snapshots of a late-arriving reassignment. Times are UTC microseconds.
use graph_model::*;

fn ownership(id: u128, owner: NodeId, validity: Validity) -> Edge {
    Edge {
        id: EdgeId(id),
        from: owner,
        to: NodeId(3),
        kind: "owns".into(),
        facts: Facts {
            validity,
            ..Default::default()
        },
    }
}

fn main() {
    let east = NodeId(1);
    let west = NodeId(2);
    let handoff = Instant(15);
    let question = Instant(16);
    let original = [ownership(1, east, Validity::default())];
    let corrected = [
        ownership(1, east, Validity::new(None, Some(handoff)).unwrap()),
        ownership(2, west, Validity::new(Some(handoff), None).unwrap()),
    ];
    let history = [
        (Instant(10), original.as_slice()),
        (Instant(18), corrected.as_slice()),
    ];
    for (known_at, expected, name) in [(question, east, "East"), (Instant(18), west, "West")] {
        let edges = recorded_at(&history, known_at).unwrap();
        let owners = incoming_at(*edges, NodeId(3), "owns", question);
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].from, expected);
        println!(
            "Owner at time 16 using records known at time {}: {name}",
            known_at.0
        );
    }
}
