use std::{thread, time::Duration};
use sunstill_link::*;
use sunstill_sim::net::Peer;
use sunstill_sim::world::*;

const COURSE: &str = "\
....................................................
....................................................
....................................................
....................................................
....................................................
....................................................
####################################################
####################################################
";

fn sim() -> Sim {
    let mut s = Sim::from_course(COURSE, 3);
    s.join(0);
    s.join(1);
    s
}

#[test]
fn two_sessions_over_real_sockets_agree() {
    let (la, lb) = UdpLink::pair().unwrap();
    let mut a = Session::new(Peer::new(sim(), true, vec![0]), la);
    let mut b = Session::new(Peer::new(sim(), false, vec![1]), lb);
    for f in 0..600u32 {
        let ia = Input { right: f % 90 < 60, jump: f % 50 == 0, ..Default::default() };
        let ib = Input { left: f % 70 < 30, jump: f % 40 == 0, ..Default::default() };
        a.frame(&[ia]);
        b.frame(&[ib]);
        if f % 4 == 0 {
            thread::sleep(Duration::from_micros(300));
        }
    }
    // let the last packets land, then settle
    for _ in 0..40 {
        a.frame(&[Input::default()]);
        b.frame(&[Input::default()]);
        thread::sleep(Duration::from_millis(1));
    }
    let f = a.peer.rb.frontier().min(b.peer.rb.frontier()).saturating_sub(20);
    assert!(f > 400, "played only {f} frames");
    assert_eq!(a.peer.rb.checksum_at(f), b.peer.rb.checksum_at(f));
    assert_eq!(a.peer.desyncs + b.peer.desyncs, 0);
}
