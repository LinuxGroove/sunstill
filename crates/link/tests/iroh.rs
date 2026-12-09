#![cfg(feature = "iroh")]
use std::{thread, time::Duration};
use sunstill_link::{iroh_link::IrohLink, *};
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
fn two_sessions_over_iroh_agree() {
    let host = IrohLink::host().unwrap();
    let addr = host.addrs.iter().find(|a| a.starts_with("127.") ).cloned().or_else(|| host.addrs.first().cloned()).expect("an address");
    let guest = IrohLink::join(&host.key, &addr).unwrap();
    let mut a = Session::new(Peer::new(sim(), true, vec![0]), host);
    let mut b = Session::new(Peer::new(sim(), false, vec![1]), guest);
    // frames wait for the connection to come up, so give it time
    for f in 0..900u32 {
        let ia = Input { right: f % 90 < 60, jump: f % 50 == 0, ..Default::default() };
        let ib = Input { left: f % 70 < 30, jump: f % 40 == 0, ..Default::default() };
        a.frame(&[ia]);
        b.frame(&[ib]);
        thread::sleep(Duration::from_millis(4));
    }
    for _ in 0..100 {
        a.frame(&[Input::default()]);
        b.frame(&[Input::default()]);
        thread::sleep(Duration::from_millis(4));
    }
    let f = a.peer.rb.frontier().min(b.peer.rb.frontier()).saturating_sub(20);
    assert!(f > 400, "played only {f} frames");
    assert_eq!(a.peer.rb.checksum_at(f), b.peer.rb.checksum_at(f));
}
