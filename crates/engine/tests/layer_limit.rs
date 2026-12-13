//! The free layer limit (happypaint `requireLayerRoom`).

use onepaint_color::Rgba;
use onepaint_engine::{Command, EngineError, Event, Session};

#[test]
fn adding_past_the_limit_fails_and_says_so() {
    let mut s = Session::new(64, 64, Some(Rgba::WHITE));
    s.set_layer_limit(Some(3));
    // Background and Layer 1, then one more.
    s.execute(Command::AddLayer).expect("room for a third");
    s.drain_events();
    assert_eq!(s.execute(Command::AddLayer), Err(EngineError::LayerLimit(3)));
    assert!(s.drain_events().contains(&Event::LayerLimit));
    let active = s.active().to_string();
    assert_eq!(s.execute(Command::DuplicateLayer { id: active.clone() }), Err(EngineError::LayerLimit(3)));
    // Groups don't count, and edits that add nothing still run.
    s.execute(Command::AddGroup).expect("a group is not a layer");
    s.execute(Command::DeleteLayer { id: active }).expect("deleting is fine");
    s.execute(Command::AddLayer).expect("room again");
    // No limit, no check.
    s.set_layer_limit(None);
    s.execute(Command::AddLayer).expect("unlimited");
}
