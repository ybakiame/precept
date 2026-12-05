use super::support::*;
use super::*;

#[test]
fn lost_response_and_canonical_replay_precede_cas() {
    let (_t, p) = fresh();
    let req = request(&p, "once", suggest(Scope::Global));
    let mut w = p.writer().unwrap();
    assert_eq!(
        w.execute_inner(&req, Fault::AfterCommit),
        Err(Error::OutcomeUnknown)
    );
    let before = dump(&w.db);
    drop(w);
    let mut w = p.writer().unwrap();
    let receipt = w.execute(&req).unwrap();
    assert_eq!(receipt.commit_sequence, 1);
    assert_eq!(dump(&w.db), before);
    let json: serde_json::Value =
        serde_json::from_slice(&serde_json::to_vec(&req).unwrap()).unwrap();
    let parsed =
        Request::from_json(serde_json::to_string_pretty(&json).unwrap().as_bytes()).unwrap();
    assert_eq!(w.execute(&parsed).unwrap(), receipt);
    assert_eq!(dump(&w.db), before);
    let mut changed = req.clone();
    if let Command::SuggestPreference { value, .. } = &mut changed.command {
        *value = "changed".into()
    }
    assert_eq!(w.execute(&changed), Err(Error::IdempotencyConflict));
    assert_eq!(dump(&w.db), before);
}
