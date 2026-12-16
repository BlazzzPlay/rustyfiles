use super::{OpPhase, OpState, Ops, Ordering};

fn enqueue(ops: &mut Ops, id: u64) -> futures::channel::oneshot::Receiver<bool> {
    let (tx, rx) = futures::channel::oneshot::channel();
    let mut op = OpState::new(id, id.to_string(), Default::default(), Default::default(), Default::default());
    op.local = true;
    op.launch = Some(tx);
    ops.ops.push(op);
    ops.pending.push(id);
    ops.advance();
    rx
}

#[test]
fn only_pending_transfers_move_and_failure_releases_the_slot() {
    let mut ops = Ops::blank();
    assert_eq!(enqueue(&mut ops, 1).try_recv(), Ok(Some(true)));
    let mut second = enqueue(&mut ops, 2);
    let mut third = enqueue(&mut ops, 3);
    assert_eq!(ops.glance().running, Some(("1".into(), None)));
    ops.pause_toggled(2);
    assert!(ops.ops[1].view().paused);
    assert_eq!(ops.pending, [3]);
    ops.pause_toggled(2);
    assert_eq!(ops.pending, [3, 2]);
    ops.reorder(2, -1);
    ops.reorder(1, 1);
    ops.reorder(2, -1);
    assert_eq!(ops.pending, [2, 3]);
    ops.reorder(3, -1);
    assert_eq!(ops.pending, [3, 2]);
    assert_eq!(third.try_recv(), Ok(None));
    ops.ops[0].phase = OpPhase::Failed("error".into());
    ops.release(1);
    assert_eq!(third.try_recv(), Ok(Some(true)));
    ops.cancelled(2);
    assert_eq!(second.try_recv(), Ok(Some(false)));
    assert!(ops.pending.is_empty());
    assert_eq!(ops.active, Some(3));
}

#[test]
fn held_pending_transfer_is_idle_until_resumed() {
    let mut ops = Ops::blank();
    assert_eq!(enqueue(&mut ops, 1).try_recv(), Ok(Some(true)));
    let mut second = enqueue(&mut ops, 2);
    ops.pause_toggled(2);
    ops.ops[0].phase = OpPhase::Done;
    ops.release(1);
    ops.ended_one();
    assert_eq!(second.try_recv(), Ok(None));
    assert!(!ops.wants_tick());
    assert_eq!(ops.running(), 0);
    assert_eq!(ops.taskbar(), rf_win::taskbar_progress::State::None);
    assert!(!ops.ring_state().running);
    ops.pause_toggled(2);
    assert_eq!(second.try_recv(), Ok(Some(true)));
    assert!(ops.wants_tick());
    assert_eq!(ops.running(), 1);
}

#[test]
fn pause_yields_only_when_parked_and_resume_waits_for_its_turn() {
    let mut ops = Ops::blank();
    assert_eq!(enqueue(&mut ops, 1).try_recv(), Ok(Some(true)));
    let mut second = enqueue(&mut ops, 2);
    ops.pause_toggled(1);
    assert!(ops.ops[0].view().pausing);
    assert!(!ops.ops[0].view().paused);
    assert!(ops.wants_tick());
    assert_eq!(second.try_recv(), Ok(None));
    let (tx, rx) = std::sync::mpsc::channel();
    ops.park(1, tx);
    assert!(ops.ops[0].view().paused);
    assert!(!ops.ops[0].view().pausing);
    assert_eq!(second.try_recv(), Ok(Some(true)));
    let mut third = enqueue(&mut ops, 3);
    ops.pause_toggled(1);
    assert_eq!(ops.pending, [3, 1]);
    assert!(ops.ops[0].paused.load(Ordering::Relaxed));
    ops.release(2);
    assert_eq!(third.try_recv(), Ok(Some(true)));
    assert!(rx.try_recv().is_err());
    ops.release(3);
    assert_eq!(rx.try_recv(), Ok(()));
    assert!(!ops.ops[0].paused.load(Ordering::Relaxed));
}
