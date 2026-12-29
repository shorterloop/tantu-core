use graph_model::*;

#[test]
fn rejects_empty_or_reversed_intervals() {
    assert!(Validity::new(Some(Instant(2)), Some(Instant(2))).is_none());
    assert!(Validity::new(Some(Instant(3)), Some(Instant(2))).is_none());
}

#[test]
fn handoff_belongs_only_to_successor() {
    let t = Instant(0);
    let former = Validity::new(None, Some(t)).unwrap();
    let next = Validity::new(Some(t), None).unwrap();
    assert!(former.contains(Instant(-1)));
    assert!(!former.contains(t));
    assert!(next.contains(t));
    assert!(!next.contains(Instant(-1)));
    assert!(Validity::default().contains(Instant(i64::MAX)));
}

#[test]
fn branch_order_breaks_recorded_time_ties() {
    let history = [
        (Instant(1), "first"),
        (Instant(3), "second"),
        (Instant(3), "third"),
    ];
    assert_eq!(recorded_at(&history, Instant(0)), None);
    assert_eq!(recorded_at(&history, Instant(2)), Some(&"first"));
    assert_eq!(recorded_at(&history, Instant(3)), Some(&"third"));
    assert_eq!(recorded_at::<u8>(&[], Instant(0)), None);
}

#[test]
fn respects_direction_type_and_validity_and_keeps_parallel_edges() {
    let edge = |id, from, to, kind: &str| Edge {
        id: EdgeId(id),
        from: NodeId(from),
        to: NodeId(to),
        kind: kind.into(),
        facts: Facts::default(),
    };
    let mut expired = edge(1, 1, 2, "owns");
    expired.facts.validity = Validity::new(None, Some(Instant(5))).unwrap();
    let edges = [
        edge(5, 1, 2, "owns"),
        edge(4, 2, 1, "owns"),
        edge(3, 1, 2, "knows"),
        edge(2, 1, 2, "owns"),
        expired,
    ];
    assert_eq!(
        incoming_at(&edges, NodeId(2), "owns", Instant(5)),
        vec![&edges[3], &edges[0]]
    );
}
