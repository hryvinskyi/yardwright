use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use tokio::sync::Notify;

use yw_code_team::{Blocking, BlockingError, Lane};

use super::GraphLimits;
use super::lanes::Lanes;

const ONE_OF_EACH: GraphLimits = GraphLimits {
    reads: 1,
    writes: 1,
    patience: Duration::ZERO,
    ..GraphLimits::USUAL
};

/// A job that runs until it is told to end.
struct Slow {
    end: mpsc::Sender<()>,
    ended: mpsc::Receiver<()>,
}

/// Begins a job in the lane, which goes on when nobody waits for it any more.
async fn slow(lanes: &Lanes, lane: Lane) -> Slow {
    let begun = Arc::new(Notify::new());
    let (end, told) = mpsc::channel();
    let (tell, ended) = mpsc::channel();
    let begins = begun.clone();
    let job = Box::new(move || {
        begins.notify_one();
        told.recv().unwrap();
        tell.send(()).unwrap();
    });
    let running = lanes.run(lane, job);
    tokio::select! {
        done = running => panic!("{done:?}"),
        () = begun.notified() => {}
    }
    Slow { end, ended }
}

#[tokio::test]
async fn a_full_lane_takes_no_more_and_keeps_none_of_the_others_waiting() {
    let lanes = Lanes::new(ONE_OF_EACH);
    let sweep = slow(&lanes, Lane::Sweep).await;
    let description = slow(&lanes, Lane::Describe).await;
    let write = slow(&lanes, Lane::Write).await;
    let full = lanes.run(Lane::Write, Box::new(|| {})).await;
    assert_eq!(full, Err(BlockingError::Full));
    assert_eq!(lanes.run(Lane::Read, Box::new(|| {})).await, Ok(()));
    for job in [sweep, description, write] {
        job.end.send(()).unwrap();
    }
}

#[tokio::test]
async fn a_begun_job_comes_to_its_end_and_keeps_its_place_until_then_though_its_request_is_gone() {
    let lanes = Lanes::new(GraphLimits {
        patience: Duration::from_secs(60),
        ..ONE_OF_EACH
    });
    let write = slow(&lanes, Lane::Write).await;
    let next = lanes.run(Lane::Write, Box::new(|| {}));
    tokio::pin!(next);
    let early = tokio::time::timeout(Duration::from_millis(20), &mut next).await;
    assert!(early.is_err(), "the first job still has the place");
    write.end.send(()).unwrap();
    assert_eq!(next.await, Ok(()));
    assert_eq!(write.ended.try_recv(), Ok(()));
}

#[tokio::test]
async fn a_job_that_panics_was_interrupted_and_gives_its_place_back() {
    let lanes = Lanes::new(ONE_OF_EACH);
    let broken = lanes.run(Lane::Read, Box::new(|| panic!("broken"))).await;
    assert_eq!(broken, Err(BlockingError::Stopped));
    assert_eq!(lanes.run(Lane::Read, Box::new(|| {})).await, Ok(()));
}
