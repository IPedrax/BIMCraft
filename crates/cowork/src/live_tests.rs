//! A Co-Work session end to end with no window: a host's session on a thread of its own, pumped as its window would, and a
//! guest's on the test's, joined over this machine's address.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bimcraft_core::engine::Session;
use bimcraft_core::model::{Element, Model};
use serde_json::{Value, json};

use crate::live::{Happened, Hosting, Joined, VERSION};
use crate::{HostConfig, Timing};

/// What the host's thread is asked to do between its passes.
type Job = Box<dyn FnOnce(&mut Session, &mut Option<Hosting>) + Send>;

struct Host {
    jobs: Sender<Job>,
    /// What the host's passes reported.
    said: Arc<Mutex<Vec<Happened>>>,
    thread: Option<JoinHandle<Session>>,
    port: u16,
    code: crate::Code,
}

impl Host {
    /// The sample house hosted by Ana, pumped every few milliseconds until it is told to stop.
    fn start() -> Host {
        let (jobs, rx) = channel::<Job>();
        let (ready, info) = channel();
        let said = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&said);
        let thread = std::thread::spawn(move || {
            let mut session = Session::new();
            session.script(bimcraft_core::sample::SAMPLE).unwrap();
            let config = HostConfig {
                addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                version: VERSION.into(),
                name: "Ana".into(),
                project: "House".into(),
                discovery: None,
                timing: quick(),
                wake: Arc::new(|| {}),
            };
            let hosting = Hosting::start(config, &mut session).unwrap();
            ready.send((hosting.host().port(), hosting.host().code().clone())).unwrap();
            let mut hosting = Some(hosting);
            loop {
                match rx.recv_timeout(Duration::from_millis(3)) {
                    Ok(job) => job(&mut session, &mut hosting),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => break,
                }
                match hosting.as_mut() {
                    Some(h) => log.lock().unwrap().extend(h.pump(&mut session)),
                    None => break,
                }
            }
            session
        });
        let (port, code) = info.recv().unwrap();
        Host { jobs, said, thread: Some(thread), port, code }
    }

    fn at(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.port))
    }

    /// `f` done on the host's thread, between two passes, and what it gave.
    fn on<T: Send + 'static>(&self, f: impl FnOnce(&mut Session, &mut Option<Hosting>) -> T + Send + 'static) -> T {
        let (tx, rx) = channel();
        self.jobs.send(Box::new(move |s, h| tx.send(f(s, h)).unwrap())).unwrap();
        rx.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    fn model(&self) -> Arc<Model> {
        self.on(|s, _| Arc::clone(&s.model))
    }

    /// Ends the session and gives back the host's session.
    fn end(mut self, why: &'static str) -> Session {
        self.on(move |s, h| h.take().unwrap().end(s, why));
        self.thread.take().unwrap().join().unwrap()
    }
}

/// The frame the live tests write: a whole model is several times it.
const FRAME: usize = 16 << 10;

fn quick() -> Timing {
    Timing {
        ping: Duration::from_millis(60),
        silence: Duration::from_secs(2),
        handshake: Duration::from_secs(2),
        lockout: Duration::from_millis(500),
        // Small, so every whole model these tests send goes in parts, as a big project's does at the real size (issue #438).
        frame: FRAME,
    }
}

/// Bo joins: his copy in a session of his own, as the window keeps it.
fn join(host: &Host, name: &str) -> (Joined, Session) {
    let (joined, model) = Joined::join_with(host.at(), &host.code, name, quick(), Arc::new(|| {})).unwrap();
    let mut s = Session::new();
    s.adopt(model);
    s.read_only = Some("a Co-Work guest's copy");
    (joined, s)
}

fn json_of(m: &Model) -> String {
    m.to_json().unwrap()
}

fn walls(m: &Model) -> usize {
    m.elements.values().filter(|e| matches!(e, Element::Wall(_))).count()
}

/// Pumps the guest until the host has answered every edit of its, so its copy is the host's model.
fn settle(joined: &mut Joined, s: &mut Session) -> Vec<Happened> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = Vec::new();
    while !joined.settled() {
        assert!(Instant::now() < deadline, "the host never answered");
        said.extend(joined.pump(s));
        std::thread::sleep(Duration::from_millis(5));
    }
    said
}

/// Pumps the guest until `ok` holds of its copy.
fn until(joined: &mut Joined, s: &mut Session, ok: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok(s) {
        assert!(Instant::now() < deadline, "the guest's copy never got there");
        joined.pump(s);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wall(y: i64) -> Value {
    json!({"points": [[0, y], [6000, y]]})
}

#[test]
fn a_project_longer_than_a_frame_comes_to_a_guest_in_parts() {
    // Issue #438: a whole model past the frame (64 MiB, 16 KiB here) went in one, and the guest hung up on it, saying the
    // connection closed. Now it comes in parts, the guest waiting for them all past the time a welcome is given to start.
    let host = Host::start();
    let model = host.model();
    let whole = json!({"op": "welcome", "delta": bimcraft_core::cowork::whole(&model).unwrap()}).to_string();
    assert!(crate::wire::deflate(whole.as_bytes()).unwrap().len() > 2 * FRAME, "the welcome must take several frames");
    let (_bo, copy) = join(&host, "Bo");
    assert_eq!(json_of(&copy.model), json_of(&model));
    host.end("done");
}

#[test]
fn a_guest_edits_the_hosts_model_and_both_keep_the_same_one() {
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    assert_eq!(bo.host(), "Ana");
    assert_eq!(json_of(&copy.model), json_of(&host.model()), "the welcome is the host's project");
    // An edit goes to the host; its answer comes after what it changed, so the copy has it at once.
    let n = walls(&copy.model);
    let made = bo.exec(&mut copy, "wall", &wall(40000)).unwrap();
    assert!(made.is_object() || made.is_array(), "{made}");
    assert_eq!(walls(&copy.model), n + 1);
    settle(&mut bo, &mut copy);
    assert_eq!(json_of(&copy.model), json_of(&host.model()));
    let top = host.on(|s, _| s.steps(false)[0].by.clone());
    assert_eq!(top.as_deref(), Some("Bo"), "the step is Bo's");
    // A batch is one step of his.
    bo.batch(&mut copy, "Draw", &[("wall", wall(43000)), ("wall", wall(46000))]).unwrap();
    assert_eq!(walls(&copy.model), n + 3);
    settle(&mut bo, &mut copy);
    assert_eq!(host.on(|s, _| (s.steps(false)[0].label.clone(), s.steps(false)[0].by.clone())), ("Draw".into(), Some("Bo".into())));
    // What reads runs on the copy; what would replace the project isn't done; the copy alone can't change.
    assert!(bo.exec(&mut copy, "inspect", &json!({})).unwrap()["counts"]["wall"].is_number());
    assert!(bo.exec(&mut copy, "open", &json!({"path": "/nowhere.bimc"})).unwrap_err().contains("leave"));
    assert!(copy.execute("wall", &wall(52000)).is_err(), "the copy is read-only");
    // The host's own edit reaches him between commands.
    host.on(|s, _| s.execute("wall", &wall(55000)).map(|_| ()).unwrap());
    until(&mut bo, &mut copy, |s| walls(&s.model) == n + 4);
    // His undo takes back his batch, not the host's wall after it.
    bo.exec(&mut copy, "undo", &json!({})).unwrap();
    assert_eq!(walls(&copy.model), n + 2);
    assert_eq!(walls(&host.model()), n + 2);
    // An error the copy finds is said at once, as the host would say it.
    let e = bo.exec(&mut copy, "door", &json!({"at": [99000, 99000]})).unwrap_err();
    assert!(e.contains("wall"), "{e}");
    let mut session = host.end("Ana ended the session");
    assert_eq!(session.author, None, "the host's steps are nobody's again");
    assert!(session.execute("undo", &json!({})).is_ok(), "and its undo is the plain one");
    // The ending is on its way: it comes when the guest's reader has it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !bo.pump(&mut copy).contains(&Happened::Over("Ana ended the session".into())) {
        assert!(Instant::now() < deadline, "the ending never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(bo.exec(&mut copy, "wall", &wall(60000)).unwrap_err().contains("ended"));
}

#[test]
fn a_guests_edit_group_is_the_hosts_and_the_copy_follows_it() {
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    let w = bo.exec(&mut copy, "wall", &wall(40000)).unwrap()["ids"][0].as_u64().unwrap();
    let g = bo.exec(&mut copy, "create_group", &json!({"ids": [w]})).unwrap()["id"].as_u64().unwrap();
    let said = settle(&mut bo, &mut copy);
    assert!(copy.model.elements.contains_key(g), "the group is on the copy as the host made it: {said:?}");
    let guid = copy.model.guid(g);
    // The edit is the host session's, which his next commands run in; his copy follows it, to show it as the host's does.
    bo.exec(&mut copy, "edit_group", &json!({"id": g})).unwrap();
    assert_eq!(host.on(|s, _| s.editing_group()), Some(guid));
    assert_eq!(copy.editing_group(), Some(guid));
    // His change to its wall is no conflict there, and Finish ends the edit in both.
    bo.exec(&mut copy, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap();
    settle(&mut bo, &mut copy);
    bo.exec(&mut copy, "finish_group", &json!({})).unwrap();
    assert_eq!(host.on(|s, _| s.editing_group()), None);
    assert_eq!(copy.editing_group(), None);
    assert_eq!(json_of(&copy.model), json_of(&host.model()));
    // A Cancel with no edit on the host leaves none in the copy either.
    bo.exec(&mut copy, "edit_group", &json!({"id": g})).unwrap();
    host.on(|s, _| s.execute("cancel_group", &json!({})).map(|_| ()).unwrap());
    assert!(bo.exec(&mut copy, "cancel_group", &json!({})).is_err());
    assert_eq!(copy.editing_group(), None);
    host.end("done");
}

#[test]
fn guests_coming_in_at_once_share_one_welcome_and_each_knows_who_it_is() {
    // The welcome is the same for everyone who comes in on one model, packed once; who each guest is goes ahead of it.
    let host = Host::start();
    let (at, code) = (host.at(), host.code.clone());
    let coming = ["Bo", "Cy"].map(|name| {
        let code = code.clone();
        std::thread::spawn(move || Joined::join_with(at, &code, name, quick(), Arc::new(|| {})).unwrap())
    });
    let model = host.model();
    // Both stay in until both are looked at: one that left would be gone from the other's list.
    let mut guests: Vec<(Joined, Session)> = coming
        .into_iter()
        .map(|joining| {
            let (joined, copy) = joining.join().unwrap();
            assert_eq!(json_of(&copy), json_of(&model));
            let mut s = Session::new();
            s.adopt(copy);
            (joined, s)
        })
        .collect();
    for ((joined, s), (me, other)) in guests.iter_mut().zip([("Bo", "Cy"), ("Cy", "Bo")]) {
        pump_until(joined, s, |j| j.others().values().any(|o| o.name == other));
        assert!(joined.others().values().all(|o| o.name != me), "{me} isn't one of the others: {:?}", joined.others());
    }
    host.end("done");
}

#[test]
fn guests_see_each_other_by_name_and_a_taken_name_gets_a_number() {
    let host = Host::start();
    let (mut a, mut sa) = join(&host, "Bo");
    let (_b, _sb) = join(&host, "Bo");
    let (_c, _sc) = join(&host, "Ana");
    let deadline = Instant::now() + Duration::from_secs(10);
    while a.people().len() < 3 {
        assert!(Instant::now() < deadline, "{:?}", a.people());
        a.pump(&mut sa);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(a.people(), ["Bo", "Bo (2)", "Ana (2)"]);
    let people = host.on(|_, h| h.as_ref().unwrap().people().into_iter().map(|(_, n)| n).collect::<Vec<_>>());
    assert_eq!(people, ["Bo", "Bo (2)", "Ana (2)"]);
}

#[test]
fn a_guest_that_loses_step_asks_for_the_whole_model_and_has_it() {
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    // A delta far ahead of the last he took: one is missing.
    bo.take(&mut copy, &json!({"op": "delta", "seq": 99, "delta": {"kind": "elements", "next_id": 1, "put": [], "gone": []}}));
    // Meanwhile the host goes on; the whole model he asked for has it.
    host.on(|s, _| s.execute("wall", &wall(40000)).map(|_| ()).unwrap());
    let want = json_of(&host.model());
    until(&mut bo, &mut copy, |s| json_of(&s.model) == want);
    // A delta that is no delta is a lost step too.
    bo.take(&mut copy, &json!({"op": "delta", "seq": 1000, "delta": {"kind": "nonsense"}}));
    host.on(|s, _| s.execute("wall", &wall(43000)).map(|_| ()).unwrap());
    let want = json_of(&host.model());
    until(&mut bo, &mut copy, |s| json_of(&s.model) == want);
}

#[test]
fn a_whole_model_a_guest_cant_take_in_ends_its_session_and_says_why() {
    // It stayed waiting for the whole model, dropping every delta after, on a stale copy, and said nothing.
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    let joined = json_of(&copy.model);
    // A step missing: he asks for the whole model; what comes doesn't read.
    bo.take(&mut copy, &json!({"op": "delta", "seq": 99, "delta": {"kind": "elements", "next_id": 1, "put": [], "gone": []}}));
    bo.take(&mut copy, &json!({"op": "delta", "seq": 0, "delta": {"kind": "whole", "model": "not a model", "links": {}}}));
    let said = bo.pump(&mut copy);
    let why = said.iter().find_map(|h| if let Happened::Over(why) = h { Some(why.clone()) } else { None });
    let why = why.unwrap_or_else(|| panic!("the session must be over for him: {said:?}"));
    assert!(why.contains("couldn't take in the host's project"), "{why}");
    assert_eq!(json_of(&copy.model), joined, "his copy is as it was");
    assert!(bo.exec(&mut copy, "wall", &wall(40000)).is_err(), "and he edits no more");
    host.end("done");
}

#[test]
fn a_whole_model_that_fails_once_is_asked_for_again() {
    // A whole model in the ordinary run of deltas (a type changed) that doesn't read may be a fault of the moment: he asks
    // for it again, and the session goes on.
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    bo.take(&mut copy, &json!({"op": "delta", "seq": 1, "delta": {"kind": "whole", "model": "not a model", "links": {}}}));
    host.on(|s, _| s.execute("wall", &wall(40000)).map(|_| ()).unwrap());
    let want = json_of(&host.model());
    until(&mut bo, &mut copy, |s| json_of(&s.model) == want);
    assert!(!bo.pump(&mut copy).iter().any(|h| matches!(h, Happened::Over(_))));
    host.end("done");
}

#[test]
fn guests_only_look_when_the_host_says_so() {
    let host = Host::start();
    host.on(|_, h| h.as_mut().unwrap().edit = false);
    let (mut bo, mut copy) = join(&host, "Bo");
    let n = walls(&copy.model);
    let e = bo.exec(&mut copy, "wall", &wall(40000)).unwrap_err();
    assert!(e.contains("only look"), "{e}");
    assert_eq!((walls(&copy.model), walls(&host.model())), (n, n));
    assert!(bo.exec(&mut copy, "inspect", &json!({})).is_ok());
}

#[test]
fn another_project_in_the_hosts_session_never_reaches_the_guests() {
    let host = Host::start();
    let (mut bo, mut copy) = join(&host, "Bo");
    let joined = json_of(&copy.model);
    host.on(|s, _| s.reset(Model::new("Other"), None));
    host.on(|s, _| s.execute("wall", &wall(40000)).map(|_| ()).unwrap());
    std::thread::sleep(Duration::from_millis(200));
    bo.pump(&mut copy);
    assert_eq!(json_of(&copy.model), joined, "the guest keeps the project it joined");
    assert_ne!(host.on(|_, h| h.as_ref().unwrap().project()), host.model().uid);
}

/// Pumps `who` until `ok` holds of it.
fn pump_until(who: &mut Joined, s: &mut Session, ok: impl Fn(&Joined) -> bool) -> Vec<Happened> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = Vec::new();
    while !ok(who) {
        assert!(Instant::now() < deadline, "never got there: {:?}", who.others());
        said.extend(who.pump(s));
        std::thread::sleep(Duration::from_millis(5));
    }
    said
}

#[test]
fn everyone_sees_where_the_others_are_and_who_changed_what_in_their_colours() {
    use bimcraft_core::cowork::Presence;
    use bimcraft_core::geom::P2;
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let (mut cy, mut sc) = join(&host, "Cy");
    let ids = host.on(|_, h| h.as_ref().unwrap().people().into_iter().map(|(id, _)| id).collect::<Vec<_>>());
    let (bo_id, cy_id) = (ids[0], ids[1]);
    let w = sb.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let p = Presence { cursor: Some(P2(1000.0, 2000.0)), selection: vec![sb.model.elements.guid(w).unwrap()], ..Default::default() };
    bo.present(p.clone());
    // Cy has it from the host, under Bo's name and colour; so has the host.
    pump_until(&mut cy, &mut sc, |c| c.others().get(&bo_id).is_some_and(|o| o.presence == p));
    let o = &cy.others()[&bo_id];
    assert_eq!((o.name.as_str(), o.colour), ("Bo", 1));
    assert_eq!((cy.others()[&0].name.as_str(), cy.others()[&0].colour), ("Ana", 0), "the host is 0, in colour 0");
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.on(move |_, h| h.as_ref().unwrap().others()[&bo_id].presence.clone()) != p {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The host's own, to both.
    let q = Presence { cursor: Some(P2(-500.0, 0.0)), ..Default::default() };
    let sent = q.clone();
    host.on(move |_, h| h.as_mut().unwrap().present(sent));
    pump_until(&mut bo, &mut sb, |b| b.others()[&0].presence == q);
    // What can't be drawn isn't kept: the host keeps Bo where he was.
    bo.present(Presence { cursor: Some(P2(f64::NAN, 0.0)), ..Default::default() });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(host.on(move |_, h| h.as_ref().unwrap().others()[&bo_id].presence.clone()), p);
    // Someone who comes in late sees everyone at once.
    let (mut di, mut sd) = join(&host, "Di");
    pump_until(&mut di, &mut sd, |d| d.others().get(&bo_id).is_some_and(|o| o.presence == p) && d.others()[&0].presence == q);
    assert_eq!(di.others()[&cy_id].name, "Cy");
    // Bo's wall lights in Bo's colour for the others, and not for Bo.
    let made = bo.exec(&mut sb, "wall", &wall(40000)).unwrap();
    let made = made["id"].as_u64().or_else(|| made["ids"][0].as_u64()).unwrap();
    let edited = Happened::Edited(bo_id, vec![made]);
    assert!(!bo.pump(&mut sb).contains(&edited), "his own edit doesn't light for him");
    let mut said = pump_until(&mut cy, &mut sc, |c| c.others().len() == 3);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !said.contains(&edited) {
        assert!(Instant::now() < deadline, "{said:?}");
        said.extend(cy.pump(&mut sc));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(host.said.lock().unwrap().contains(&edited), "nor for the host's window");
    // The host's own edit lights for the guests in the host's colour.
    host.on(|s, _| s.execute("wall", &wall(43000)).map(|_| ()).unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !said.iter().any(|h| matches!(h, Happened::Edited(0, ids) if ids.len() == 1)) {
        assert!(Instant::now() < deadline, "{said:?}");
        said.extend(cy.pump(&mut sc));
        std::thread::sleep(Duration::from_millis(5));
    }
    // One who leaves is no longer among the others.
    drop(di);
    pump_until(&mut cy, &mut sc, |c| c.others().len() == 2);
}

#[test]
fn a_guests_script_runs_on_the_hosts_model_as_one_step_of_theirs() {
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let n = walls(&sb.model);
    let script = "wall {\"points\": [[0, 40000], [6000, 40000]]}\nwall {\"points\": [[6000, 40000], [6000, 46000]]}";
    assert_eq!(bo.script(&mut sb, script).unwrap().len(), 2);
    assert_eq!(walls(&sb.model), n + 2, "his copy has them at once");
    let top = host.on(|s, _| (s.steps(false)[0].label.clone(), s.steps(false)[0].by.clone()));
    assert_eq!(top, ("Script".to_string(), Some("Bo".to_string())));
    assert!(bo.script(&mut sb, "new {}").is_err(), "never another project");
    // His Undo list is his own script, from the host.
    pump_until(&mut bo, &mut sb, |b| b.history(false).len() == 1);
    assert_eq!((bo.history(false)[0].label.as_str(), &bo.history(false)[0].made), ("Script", &vec![("wall".to_string(), 2)]));
    bo.exec(&mut sb, "undo", &json!({})).unwrap();
    pump_until(&mut bo, &mut sb, |b| b.history(false).is_empty() && b.history(true).len() == 1);
    assert_eq!(walls(&sb.model), n);
}

#[test]
fn a_guests_import_goes_to_the_host_with_its_file() {
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let dir = std::env::temp_dir().join(format!("bimcraft-guest-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pat = dir.join("mine.pat");
    std::fs::write(&pat, "*Bo Diagonal, his\n45, 0,0, 0,3.175\n").unwrap();
    bo.exec(&mut sb, "import_fill_patterns", &json!({"path": pat.to_string_lossy()})).unwrap();
    assert!(sb.model.fill_patterns.contains_key("Bo Diagonal"), "his copy has it");
    assert!(host.model().fill_patterns.contains_key("Bo Diagonal"), "the host's project has it");
    // A link stays the host's.
    let e = bo.exec(&mut sb, "import_cad", &json!({"path": pat.to_string_lossy(), "link": true})).unwrap_err();
    assert!(e.contains("host"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn whoever_has_a_key_pays_with_it_and_a_lent_one_is_for_those_who_have_none() {
    use crate::live::{AiKey, payer};
    use std::collections::BTreeMap;
    let key = |lends| AiKey { provider: "anthropic".into(), model: "m".into(), lends };
    let keys = BTreeMap::from([(1, key(false)), (2, key(true)), (4, key(true))]);
    for own_keys in [false, true] {
        assert_eq!(payer(1, true, own_keys, &keys), Some(1), "a guest with a key pays with it");
        assert_eq!(payer(0, true, own_keys, &keys), Some(0));
    }
    // One without: the host's while the host lends it, else the first guest in join order who lends.
    assert_eq!(payer(3, true, false, &keys), Some(0));
    assert_eq!(payer(3, true, true, &keys), Some(2));
    assert_eq!(payer(3, false, false, &keys), Some(2));
    assert_eq!(payer(0, false, false, &keys), Some(2), "the host without a key too");
    // The first lender left: the next.
    assert_eq!(payer(3, false, false, &BTreeMap::from([(1, key(false)), (4, key(true))])), Some(4));
    assert_eq!(payer(3, false, false, &BTreeMap::from([(1, key(false))])), None, "nobody lends");
}

/// Pumps `who` until it hears something `pick` takes.
fn hear<T>(who: &mut Joined, s: &mut Session, pick: impl Fn(&Happened) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(t) = who.pump(s).iter().find_map(&pick) {
            return t;
        }
        assert!(Instant::now() < deadline, "never heard it");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_chat_is_the_hosts_and_a_turn_on_a_guests_key_asks_that_guests_window() {
    use crate::live::AiKey;
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let bo_id = host.on(|_, h| h.as_ref().unwrap().people()[0].0);
    bo.ai_key(Some(AiKey { provider: "openai".into(), model: "gpt".into(), lends: true }));
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.on(|_, h| h.as_ref().unwrap().keys().len()) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(host.on(move |_, h| h.as_ref().unwrap().keys()[&bo_id].clone()).model, "gpt", "what the host has: never the key");
    // The chat as the host's window sends it, to everyone, and to whoever comes later at once.
    let state = json!({"log": [{"t": "you", "text": "hello"}], "busy": false});
    let sent = state.clone();
    host.on(move |_, h| h.as_mut().unwrap().chat(sent));
    let chat = |h: &Happened| match h {
        Happened::Chat(s) => Some(s.clone()),
        _ => None,
    };
    assert_eq!(hear(&mut bo, &mut sb, chat), state);
    let (mut cy, mut sc) = join(&host, "Cy");
    assert_eq!(hear(&mut cy, &mut sc, chat), state);
    // Bo's message comes to the host's window, and a refusal back to him.
    bo.say("draw a wall", json!([]));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !host
        .said
        .lock()
        .unwrap()
        .iter()
        .any(|h| matches!(h, Happened::ChatSay { peer, name, text, .. } if *peer == bo_id && name == "Bo" && text == "draw a wall"))
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    host.on(move |_, h| h.as_ref().unwrap().refuse(bo_id, "the assistant is still answering Ana"));
    hear(&mut bo, &mut sb, |h| matches!(h, Happened::Failed(w) if w.contains("still answering")).then_some(()));
    // A turn on Bo's key: the assistant's thread waits while Bo's window answers.
    let lend = host.on(move |_, h| h.as_ref().unwrap().lend(bo_id, false));
    let asking = std::thread::spawn({
        let lend = lend.clone();
        move || lend.ask("openai", "gpt", json!([{"t": "user", "text": "hi", "files": []}]))
    });
    let (reference, history) = hear(&mut bo, &mut sb, |h| match h {
        Happened::AiRequest { reference, own: false, provider, model, history } if provider == "openai" && model == "gpt" => {
            Some((*reference, history.clone()))
        }
        _ => None,
    });
    assert_eq!(history[0]["text"], "hi");
    bo.ai_reply(reference, Ok(json!({"t": "assistant", "text": "hello"})));
    assert_eq!(asking.join().unwrap().unwrap()["text"], "hello");
    // Bo leaves while a turn waits on him: it ends, saying so.
    let asking = std::thread::spawn(move || lend.ask("openai", "gpt", json!([])));
    hear(&mut bo, &mut sb, |h| matches!(h, Happened::AiRequest { .. }).then_some(()));
    drop(bo);
    let got = asking.join().unwrap();
    assert_eq!(got, Err("Bo left: ask again".into()));
}

#[test]
fn a_knock_comes_to_the_hosts_window_which_lets_it_in_with_the_code() {
    let host = Host::start();
    let addr = host.at();
    let (tx, rx) = std::sync::mpsc::channel();
    let bo = std::thread::spawn(move || crate::knock(addr, "Bo", VERSION, quick(), move |d| drop(tx.send(d.to_string()))));
    let deadline = Instant::now() + Duration::from_secs(10);
    let (k, digits) = loop {
        let found = host.said.lock().unwrap().iter().find_map(|h| match h {
            Happened::Knock { knock, name, digits } if name == "Bo" => Some((*knock, digits.clone())),
            _ => None,
        });
        if let Some(f) = found {
            break f;
        }
        assert!(Instant::now() < deadline, "the knock never came");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), digits);
    host.on(move |_, h| h.as_ref().unwrap().answer_knock(k, true));
    let code = bo.join().unwrap().unwrap();
    assert_eq!(code, host.code);
    let (joined, _) = Joined::join_with(addr, &code, "Bo", quick(), Arc::new(|| {})).unwrap();
    assert_eq!(joined.host(), "Ana");
}

#[test]
fn a_host_hands_the_session_to_a_guest_and_the_others_move_there() {
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let (mut cy, mut sc) = join(&host, "Cy");
    let bo_id = host.on(|_, h| h.as_ref().unwrap().people().into_iter().find(|(_, n)| n == "Bo").unwrap().0);
    host.on(|s, _| s.execute("wall", &wall(40000)).map(|_| ()).unwrap());
    let theirs = json_of(&host.model());
    let chat = json!({"v": 1, "log": [{"t": "you", "text": "hello"}], "history": [], "todos": []});
    let sent = chat.clone();
    host.on(move |s, h| h.as_mut().unwrap().hand_over(s, bo_id, sent)).unwrap();
    // Bo is asked to host, with the chat as the host's window kept it, and hosts from his copy, which has everything the host's had.
    let deadline = Instant::now() + Duration::from_secs(10);
    let given = loop {
        if let Some(c) = bo.pump(&mut sb).into_iter().find_map(|h| match h {
            Happened::HandOver(c) => Some(c),
            _ => None,
        }) {
            break c;
        }
        assert!(Instant::now() < deadline, "Bo was never asked");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(given, chat, "the chat goes with the session");
    assert_eq!(json_of(&sb.model), theirs);
    sb.read_only = None;
    let config = HostConfig {
        addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
        version: VERSION.into(),
        name: "Bo".into(),
        project: "House".into(),
        discovery: None,
        timing: quick(),
        wake: Arc::new(|| {}),
    };
    let mut hosting = Hosting::start(config, &mut sb).unwrap();
    bo.hosting(Ok((hosting.host().port(), hosting.host().code().clone())));
    // Cy is told where, and joins Bo there while Bo's window runs.
    let moved = loop {
        let said = cy.pump(&mut sc);
        if let Some(m) = said.iter().find_map(|h| match h {
            Happened::Moved { host, addr, code } => Some((host.clone(), *addr, code.clone())),
            _ => None,
        }) {
            break m;
        }
        assert!(Instant::now() < deadline, "Cy was never told");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!((moved.0.as_str(), moved.1.port()), ("Bo", hosting.host().port()));
    let rejoin = std::thread::spawn(move || Joined::join_with(moved.1, &moved.2, "Cy", quick(), Arc::new(|| {})));
    while !rejoin.is_finished() {
        hosting.pump(&mut sb);
        std::thread::sleep(Duration::from_millis(3));
    }
    let (_, model) = rejoin.join().unwrap().unwrap();
    assert_eq!(json_of(&model), theirs, "the project as it was, from its new host");
    assert!(host.said.lock().unwrap().contains(&Happened::HandedOver("Bo".into())), "the old host's window hears it is done");
}

#[test]
fn what_a_guest_is_editing_is_theirs_until_they_let_it_go() {
    use bimcraft_core::cowork::Presence;
    let host = Host::start();
    host.on(|_, h| h.as_mut().unwrap().let_go = Duration::from_millis(300));
    let (mut bo, mut sb) = join(&host, "Bo");
    let (mut cy, mut sc) = join(&host, "Cy");
    let bo_id = host.on(|_, h| h.as_ref().unwrap().people()[0].0);
    let made = bo.exec(&mut sb, "wall", &wall(40000)).unwrap();
    let w = made["id"].as_u64().or_else(|| made["ids"][0].as_u64()).unwrap();
    settle(&mut bo, &mut sb);
    let g = sb.model.elements.guid(w).unwrap();
    // Bo keeps it selected: it is his while he does.
    bo.present(Presence { selection: vec![g], ..Default::default() });
    pump_until(&mut cy, &mut sc, |c| c.leases().get(&g) == Some(&bo_id));
    // Neither Cy nor the host may change it meanwhile, and each is told who has it.
    let e = cy.exec(&mut sc, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap_err();
    assert!(e.contains("Bo is editing"), "{e}");
    let e = host.on(move |s, _| s.execute("move", &json!({"ids": [w], "by": [0, 500]}))).unwrap_err();
    assert!(e.contains("Bo"), "{e}");
    // Long after his edit, it is still his while it is selected.
    std::thread::sleep(Duration::from_millis(500));
    cy.pump(&mut sc);
    assert!(cy.exec(&mut sc, "move", &json!({"ids": [w], "by": [0, 500]})).is_err());
    // He lets it go: it is anyone's again.
    bo.present(Presence::default());
    pump_until(&mut cy, &mut sc, |c| !c.leases().contains_key(&g));
    cy.exec(&mut sc, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap();
    // Cy's edit makes it Cy's for a moment, then, unselected, nobody's.
    let cy_id = host.on(|_, h| h.as_ref().unwrap().people()[1].0);
    pump_until(&mut bo, &mut sb, |b| b.leases().get(&g) == Some(&cy_id));
    pump_until(&mut bo, &mut sb, |b| !b.leases().contains_key(&g));
    // A guest who leaves lets go of everything.
    cy.exec(&mut sc, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap();
    pump_until(&mut bo, &mut sb, |b| b.leases().get(&g) == Some(&cy_id));
    drop(cy);
    pump_until(&mut bo, &mut sb, |b| !b.leases().contains_key(&g));
    let session = host.end("done");
    assert!(session.held.is_empty(), "nothing is held once the session is over");
}

#[test]
fn a_change_of_the_whole_project_takes_it_for_a_moment_and_the_others_edits_wait() {
    let host = Host::start();
    host.on(|_, h| h.as_mut().unwrap().take_max = Duration::from_millis(600));
    let (mut bo, mut sb) = join(&host, "Bo");
    let (mut cy, mut sc) = join(&host, "Cy");
    let bo_id = host.on(|_, h| h.as_ref().unwrap().people()[0].0);
    bo.take_project(&mut sb, "the levels").unwrap();
    pump_until(&mut cy, &mut sc, |c| c.taken() == Some((bo_id, "the levels".to_string())));
    // The host's own edit is refused meanwhile, naming who has the project and why; Bo edits as ever.
    let e = host.on(|s, _| s.execute("wall", &wall(52000))).unwrap_err();
    assert!(e.contains("Bo has the project") && e.contains("the levels"), "{e}");
    let n = walls(&host.model());
    bo.exec(&mut sb, "wall", &wall(40000)).unwrap();
    settle(&mut bo, &mut sb);
    // Nobody else takes it while Bo has it.
    assert!(cy.take_project(&mut sc, "the units").unwrap_err().contains("Bo"));
    assert!(host.on(|s, h| h.as_mut().unwrap().take_project(s, "the units")).unwrap_err().contains("Bo"));
    // Cy's edit shows on his copy at once, and waits on the host until Bo is done: here when Bo's moment runs out.
    cy.exec(&mut sc, "wall", &wall(43000)).unwrap();
    assert_eq!((walls(&sc.model), walls(&host.model())), (n + 2, n + 1));
    let asked = Instant::now();
    settle(&mut cy, &mut sc);
    assert!(asked.elapsed() >= Duration::from_millis(200), "it waited");
    assert_eq!(walls(&host.model()), n + 2);
    pump_until(&mut cy, &mut sc, |c| c.taken().is_none());
    // Bo gives it back himself; then the host takes it, and Cy waits on the host.
    bo.take_project(&mut sb, "the units").unwrap();
    bo.release_project();
    pump_until(&mut cy, &mut sc, |c| c.taken().is_none());
    cy.exec(&mut sc, "wall", &wall(46000)).unwrap();
    settle(&mut cy, &mut sc);
    host.on(|s, h| h.as_mut().unwrap().take_project(s, "Object Styles")).unwrap();
    pump_until(&mut cy, &mut sc, |c| c.taken() == Some((0, "Object Styles".to_string())));
    host.on(|s, _| s.execute("wall", &wall(49000))).unwrap();
    host.on(|s, h| h.as_mut().unwrap().release_project(s));
    pump_until(&mut cy, &mut sc, |c| c.taken().is_none());
    // One who leaves with it gives it back.
    bo.take_project(&mut sb, "the levels").unwrap();
    pump_until(&mut cy, &mut sc, |c| c.taken().is_some());
    drop(bo);
    pump_until(&mut cy, &mut sc, |c| c.taken().is_none());
    let session = host.end("done");
    assert!(session.project_held.is_none());
}

#[test]
fn a_guests_edit_shows_at_once_and_the_hosts_answer_puts_it_right() {
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let n = walls(&sb.model);
    // The host is busy for a while: Bo's wall is on his copy at once all the same.
    host.jobs.send(Box::new(|_, _| std::thread::sleep(Duration::from_millis(800)))).unwrap();
    let asked = Instant::now();
    bo.exec(&mut sb, "wall", &wall(40000)).unwrap();
    assert!(asked.elapsed() < Duration::from_millis(400), "he didn't wait for the host");
    assert_eq!(walls(&sb.model), n + 1);
    assert!(!bo.settled());
    // Then the host's answer: the copy is the host's model, the wall made once.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !bo.settled() {
        assert!(Instant::now() < deadline);
        bo.pump(&mut sb);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(json_of(&sb.model), json_of(&host.model()));
    assert_eq!(walls(&host.model()), n + 1);
    // An edit the host refuses comes off the copy, and the window hears why: the host lets guests only look while Bo's move is
    // on its way.
    let w = sb.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).max().unwrap();
    let at = |m: &Model| serde_json::to_string(m.elements.get(w).unwrap()).unwrap();
    let before = at(&sb.model);
    // The move goes only once the host has taken the job up: a pass of the host's that came first would let it through.
    let (started, has_started) = channel();
    host.jobs
        .send(Box::new(move |_, h| {
            started.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            h.as_mut().unwrap().edit = false;
        }))
        .unwrap();
    has_started.recv_timeout(Duration::from_secs(10)).unwrap();
    bo.exec(&mut sb, "move", &json!({"ids": [w], "by": [0, 500]})).unwrap();
    assert_ne!(at(&sb.model), before, "moved on his copy at once");
    let said = {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut said = Vec::new();
        while !bo.settled() || !said.iter().any(|h| matches!(h, Happened::Failed(_))) {
            assert!(Instant::now() < deadline, "{said:?}");
            said.extend(bo.pump(&mut sb));
            std::thread::sleep(Duration::from_millis(5));
        }
        said
    };
    assert!(said.iter().any(|h| matches!(h, Happened::Failed(e) if e.contains("only look"))), "{said:?}");
    assert_eq!(at(&sb.model), before, "and back where the host has it");
    assert_eq!(json_of(&sb.model), json_of(&host.model()));
    // Told they may only look, the copy refuses at once. The word travels apart from the answer to the move above.
    pump_until(&mut bo, &mut sb, |b| !b.may_edit());
    assert!(bo.exec(&mut sb, "wall", &wall(45000)).unwrap_err().contains("only look"));
    host.on(|_, h| h.as_mut().unwrap().edit = true);
    pump_until(&mut bo, &mut sb, |b| b.may_edit());
    // One sent again isn't made twice.
    bo.exec(&mut sb, "wall", &wall(43000)).unwrap();
    bo.send_last_again();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !bo.settled() {
        assert!(Instant::now() < deadline);
        bo.pump(&mut sb);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(200));
    bo.pump(&mut sb);
    assert_eq!(walls(&host.model()), n + 2, "the wall at 43000 made once");
    assert_eq!(json_of(&sb.model), json_of(&host.model()));
}

#[test]
fn a_guest_that_loses_the_line_comes_back_from_the_last_delta_it_had() {
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let n = walls(&sb.model);
    bo.exec(&mut sb, "wall", &wall(40000)).unwrap();
    settle(&mut bo, &mut sb);
    // The line breaks; meanwhile the host draws, and so does Bo, on his copy.
    bo.cut();
    host.on(|s, _| s.execute("wall", &wall(43000)).map(|_| ()).unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = Vec::new();
    while !said.iter().any(|h| matches!(h, Happened::Rejoining(_))) {
        assert!(Instant::now() < deadline, "{said:?}");
        said.extend(bo.pump(&mut sb));
        std::thread::sleep(Duration::from_millis(5));
    }
    bo.exec(&mut sb, "wall", &wall(46000)).unwrap();
    // He is back, from his last delta: the host's wall comes, and his goes to the host, once.
    let deadline = Instant::now() + Duration::from_secs(15);
    while !(bo.settled() && walls(&sb.model) == n + 3 && said.contains(&Happened::Rejoined("Ana".into()))) {
        assert!(Instant::now() < deadline, "{said:?}");
        said.extend(bo.pump(&mut sb));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!said.iter().any(|h| matches!(h, Happened::Over(_))), "{said:?}");
    assert_eq!(json_of(&sb.model), json_of(&host.model()));
    assert_eq!(walls(&host.model()), n + 3);
    let host_said = host.said.lock().unwrap().clone();
    assert!(host_said.contains(&Happened::Rejoined("Bo".into())), "{host_said:?}");
    assert_eq!(host.on(|_, h| h.as_ref().unwrap().resumed), 1, "from his last delta, not the whole model");
    // He is still Bo, one of one, and his steps still his.
    assert_eq!(host.on(|_, h| h.as_ref().unwrap().people().into_iter().map(|(_, n)| n).collect::<Vec<_>>()), vec!["Bo".to_string()]);
    bo.exec(&mut sb, "undo", &json!({})).unwrap();
    assert_eq!(walls(&host.model()), n + 2, "his undo took back his own last wall");
}

#[test]
fn a_heavy_change_comes_in_the_background_and_the_deltas_past_it_wait_their_turn() {
    // A picture of noise, which no packing makes small: its delta is many frames long here.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("noise.png");
    let mut x: u32 = 2_463_534_242;
    let rgba: Vec<u8> = (0..300 * 300 * 4)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if i % 4 == 3 { 255 } else { x as u8 }
        })
        .collect();
    let png = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(300, 300).unwrap()).unwrap().encode_png().unwrap();
    std::fs::write(&path, png).unwrap();
    let host = Host::start();
    let (mut bo, mut sb) = join(&host, "Bo");
    let (n, pictures) = (walls(&sb.model), sb.model.images.len());
    let file = path.to_string_lossy().into_owned();
    host.on(move |s, h| {
        s.execute("image", &json!({"path": file, "at": [40000, 0], "width": 4000})).unwrap();
        h.as_mut().unwrap().pump(s);
        s.execute("wall", &wall(43000)).unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut said = Vec::new();
    while json_of(&sb.model) != json_of(&host.model()) {
        assert!(Instant::now() < deadline, "{said:?}");
        said.extend(bo.pump(&mut sb));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(walls(&sb.model), n + 1);
    assert_eq!(sb.model.images.len(), pictures + 1);
    assert!(said.iter().any(|h| matches!(h, Happened::Receiving { .. })), "{said:?}");
    assert!(!said.iter().any(|h| matches!(h, Happened::Over(_))), "{said:?}");
}
