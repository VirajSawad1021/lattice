use super::*;

#[test]
fn restarts_wait_longer_each_time_and_stop_after_five() {
    let waits: Vec<_> = (1..=5).map(|n| backoff(n).unwrap().as_secs()).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16]);
    assert_eq!(backoff(6), None);
    assert_eq!(backoff(0), None);
}

#[test]
fn a_shut_down_answer_or_an_unsendable_notification_marks_the_server_dead() {
    let dead = AtomicBool::new(false);
    sent(&dead, Ok(()));
    assert!(!dead.load(Ordering::Relaxed));
    sent(&dead, Err(anyhow::anyhow!("send failed")));
    assert!(dead.load(Ordering::Relaxed));
    assert!(is_gone(&anyhow::anyhow!("server shut down")));
    assert!(!is_gone(&anyhow::anyhow!("method not found")));
}
