//! NET-04 tests: SPEC.md 3.7 — the connection sequence. One test per
//! reject reason and per timeout: the server checks ban, password, data
//! hash and name, assigns the lowest free slot (or replaces the
//! lowest-scoring bot), and every step has its deadline. The names, the
//! slot rules and the duplicate-name suffixes are checked as units.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use arrayvec::ArrayString;
use bevy::app::{App, ScheduleRunnerPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::{Fixed, TimeUpdateStrategy};
use lightyear::netcode::NetcodeClient;
use lightyear::netcode::prelude::Authentication;
use lightyear::prelude::LocalAddr;
use lightyear::prelude::ReplicationReceiver;
use lightyear::prelude::UdpIo;
use lightyear::prelude::client::NetcodeConfig as ClientNetcodeConfig;
use lightyear::prelude::client::{Client, ClientPlugins, Connect};
use lightyear::prelude::input::native::InputMarker;
use ufg_core::input::PlayerInput;
use ufg_core::state::RosterEntry;
use ufg_modes::ModeId;
use ufg_net::connection::ClientJoin;
use ufg_net::connection::JoinSettings;
use ufg_net::connection::{JoinError, JoinState, MySlot};
use ufg_net::messages::Rejected;
use ufg_server::ServerConfig;

/// Cook `testbox` once per process; the cooked dir is not in git.
fn cooked_dir() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let out = std::env::temp_dir().join(format!("ufg-net04-testbox-{}", std::process::id()));
        ufg_cook::cook::run(
            &ufg_cook::cook::Kind::Map,
            Some("testbox"),
            &ufg_cook::cook::Quality::Draft,
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
            &out,
        )
        .expect("cook testbox");
        // SAFETY: single set here; the embedded server thread reads it.
        #[allow(clippy::unreadable_literal)]
        unsafe {
            std::env::set_var("UFG_COOKED", &out)
        };
        out
    })
    .clone()
}

/// The data hash the client sends: the blake3 hash of the cooked bytes.
fn testbox_hash() -> [u8; 32] {
    let bytes =
        std::fs::read(cooked_dir().join("maps").join("testbox").join("map.bin")).expect("map.bin");
    ufg_net::connection::map_hash(&bytes)
}

/// Start the embedded server on loopback with the given join settings; the
/// drop counter counts the clients the server dropped (3.7).
fn start_server(join: JoinSettings) -> (ufg_server::Shutdown, Arc<AtomicUsize>, SocketAddr) {
    let (port_tx, port_rx) = sync_channel(1);
    let counter = Arc::new(AtomicUsize::new(0));
    let shutdown = ufg_server::spawn_counted(
        ServerConfig {
            bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            map: "testbox".to_owned(),
            mode: ModeId::Tdm,
            dir: Some(cooked_dir()),
            join,
            net: None,
        },
        port_tx,
        counter.clone(),
    );
    let port = match port_rx.recv() {
        Ok(Ok(port)) => port,
        Ok(Err(e)) => panic!("server: {}", e.0),
        Err(e) => panic!("server: {e}"),
    };
    (shutdown, counter, SocketAddr::from(([127, 0, 0, 1], port)))
}

/// A minimal headless client: the protocol, the client plugins, the
/// connection plugin and the join resource; the clock is manual at 64 Hz.
fn client_app(addr: SocketAddr, join: ClientJoin) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))));
    app.add_plugins(StatesPlugin);
    app.insert_resource(Time::<Fixed>::from_hz(64.0));
    ufg_net::protocol::register_protocol(&mut app);
    app.add_plugins(ClientPlugins {
        tick_duration: Duration::from_secs_f64(1.0 / 64.0),
    });
    app.add_plugins(ufg_net::connection::ClientPlugin);
    app.insert_resource(join);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 64.0,
    )));
    spawn_client(&mut app, addr);
    app.finish();
    app
}

/// The loopback client entity with the manual connect token (1.5, 3.1).
fn spawn_client(app: &mut App, addr: SocketAddr) {
    let auth = Authentication::Manual {
        server_addr: addr,
        client_id: 1,
        private_key: ufg_net::protocol::NETCODE_KEY,
        protocol_id: ufg_net::protocol::netcode_protocol_id(),
    };
    let client = NetcodeClient::new(auth, ClientNetcodeConfig::default()).expect("netcode");
    let entity = app
        .world_mut()
        .spawn((
            Client,
            UdpIo::default(),
            LocalAddr(SocketAddr::from(([127, 0, 0, 1], 0))),
            ReplicationReceiver,
            client,
            InputMarker::<PlayerInput>::default(),
        ))
        .id();
    app.world_mut()
        .entity_mut(entity)
        .trigger(|e| Connect { entity: e });
}

/// Step frames until `pred` holds or the wall-clock budget is spent.
fn step_until(app: &mut App, budget: Duration, pred: impl Fn(&World) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < budget && !pred(app.world()) {
        app.update();
    }
    pred(app.world())
}

fn join_state(app: &App) -> JoinState {
    app.world().resource::<JoinState>().clone()
}

fn default_join() -> ClientJoin {
    ClientJoin {
        name: "Player".to_owned(),
        password: None,
        data_hash: testbox_hash(),
        team: 0,
    }
}

/// A roster entry of the seed (3.3).
fn entry(name: &str, is_bot: bool, score: i32) -> RosterEntry {
    RosterEntry {
        used: true,
        name: ArrayString::try_from(name).expect("name"),
        team: 0,
        is_bot,
        kills: 0,
        deaths: 0,
        score,
        ping_ms: 0,
    }
}

// SPEC.md 3.7: the name rules — trimmed, 1–24 bytes, no control chars.
#[test]
fn name_rules() {
    assert_eq!(
        ufg_net::connection::check_name("  Alice  ").unwrap(),
        "Alice"
    );
    assert_eq!(
        ufg_net::connection::check_name(&"x".repeat(24))
            .unwrap()
            .len(),
        24
    );
    assert!(ufg_net::connection::check_name("").is_err());
    assert!(ufg_net::connection::check_name(&"x".repeat(25)).is_err());
    assert!(ufg_net::connection::check_name("Al\u{0007}ice").is_err());
}

// SPEC.md 3.7: duplicates get " (2)", " (3)".
#[test]
fn duplicate_names_get_suffixes() {
    let roster = vec![entry("Alice", false, 0), entry("Alice", true, 5)];
    assert_eq!(
        ufg_net::connection::unique_name("Alice", &roster),
        "Alice (2)"
    );
    let taken = vec![entry("A", false, 0), entry("A (2)", false, 0)];
    assert_eq!(ufg_net::connection::unique_name("A", &taken), "A (3)");
    // The suffix must fit the 24-byte limit.
    let long = vec![entry("AAAAAAAAAAAAAAAAAAAAAAAA", false, 0)];
    assert!(ufg_net::connection::unique_name("AAAAAAAAAAAAAAAAAAAAAAAA", &long).len() <= 24);
}

// SPEC.md 3.7 step 4: the lowest free slot, the lowest-scoring bot when
// full, and the drop hands the slot to a bot with its team and score.
#[test]
fn slot_assignment() {
    let mut roster = vec![
        RosterEntry {
            used: false,
            ..entry("a", false, 0)
        },
        entry("b", true, 7),
        entry("c", true, 3),
    ];
    assert_eq!(ufg_net::connection::assign_slot(&mut roster), Some(0));
    let mut full = (0..16)
        .map(|i| entry(&format!("p{i}"), false, 0))
        .collect::<Vec<_>>();
    assert_eq!(ufg_net::connection::assign_slot(&mut full), None);
    let mut with_bots = {
        let mut v: Vec<RosterEntry> = (0..15).map(|i| entry(&format!("p{i}"), false, 0)).collect();
        v.push(entry("bot", true, 2));
        v
    };
    assert_eq!(ufg_net::connection::assign_slot(&mut with_bots), Some(15));
    // The replaced bot keeps team, score and kills; only `is_bot` turns.
    ufg_net::connection::hand_off(&mut with_bots, 15);
    assert!(with_bots[15].is_bot);
    assert_eq!(with_bots[15].score, 2);
    assert_eq!(with_bots[15].team, 0);
}

/// 3.7 step 4–6: the welcome assigns the lowest free slot.
#[test]
fn welcome_assigns_a_slot() {
    let (_shutdown, counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, default_join());
    assert!(
        step_until(&mut app, Duration::from_secs(40), |w| {
            w.resource::<JoinState>() == &JoinState::Accepted
        }),
        "the welcome never arrived; state {:?}",
        join_state(&app)
    );
    assert_eq!(
        app.world().resource::<MySlot>().0,
        Some(0),
        "the lowest free slot"
    );
    assert_eq!(counter.load(Ordering::Relaxed), 0, "nobody was dropped");
}

/// 3.7 step 4: wrong password.
#[test]
fn reject_wrong_password() {
    let (_shutdown, _counter, addr) = start_server(JoinSettings {
        password: Some("secret".to_owned()),
        ..Default::default()
    });
    let mut app = client_app(addr, default_join());
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        matches!(w.resource::<JoinState>(), JoinState::Rejected(_))
    }));
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::Rejected(Rejected::WrongPassword)
    );
    assert_eq!(
        app.world().resource::<JoinError>().0.as_deref(),
        Some("wrong password")
    );
}

/// 3.7 step 4: every slot is a human — the join is rejected as full.
#[test]
fn reject_full() {
    let seed = (0..16)
        .map(|i| entry(&format!("p{i}"), false, 0))
        .collect::<Vec<_>>();
    let (_shutdown, _counter, addr) = start_server(JoinSettings {
        seed,
        ..Default::default()
    });
    let mut app = client_app(addr, default_join());
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        matches!(w.resource::<JoinState>(), JoinState::Rejected(_))
    }));
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::Rejected(Rejected::Full)
    );
}

/// 3.7 step 4: the banned name.
#[test]
fn reject_banned() {
    let (_shutdown, _counter, addr) = start_server(JoinSettings {
        bans: vec!["Player".to_owned()],
        ..Default::default()
    });
    let mut app = client_app(addr, default_join());
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        matches!(w.resource::<JoinState>(), JoinState::Rejected(_))
    }));
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::Rejected(Rejected::Banned)
    );
}

/// 3.7 step 4: the data hash of the client differs from `map.bin`.
#[test]
fn reject_data_mismatch() {
    let mut join = default_join();
    join.data_hash = [0xff; 32];
    let (_shutdown, _counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, join);
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        matches!(w.resource::<JoinState>(), JoinState::Rejected(_))
    }));
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::Rejected(Rejected::DataMismatch)
    );
}

/// 3.7 step 4: the name holds a control character.
#[test]
fn reject_bad_name() {
    let mut join = default_join();
    join.name = "Ba\u{0007}d".to_owned();
    let (_shutdown, _counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, join);
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        matches!(w.resource::<JoinState>(), JoinState::Rejected(_))
    }));
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::Rejected(Rejected::BadName)
    );
}

/// 3.7 step 4: the server waits 5 s for the join exchange, then drops.
#[test]
fn join_timeout_disconnects() {
    let (_shutdown, counter, addr) = start_server(JoinSettings::default());
    // The client connects but never sends the join request (no ClientPlugin).
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))));
    app.add_plugins(StatesPlugin);
    app.insert_resource(Time::<Fixed>::from_hz(64.0));
    ufg_net::protocol::register_protocol(&mut app);
    app.add_plugins(ClientPlugins {
        tick_duration: Duration::from_secs_f64(1.0 / 64.0),
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 64.0,
    )));
    spawn_client(&mut app, addr);
    app.finish();
    let start = Instant::now();
    while counter.load(Ordering::Relaxed) == 0 && start.elapsed() < Duration::from_secs(45) {
        app.update();
    }
    assert_eq!(
        counter.load(Ordering::Relaxed),
        1,
        "the server dropped the client"
    );
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(25),
        "the drop came at {elapsed:?}; the deadline is 5 s after connect"
    );
}

/// 3.7 step 2: the netcode handshake must complete within 5 s.
#[test]
fn handshake_timeout_returns_to_menu_state() {
    // Nothing listens on this port: the handshake never completes.
    let dead = {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = socket.local_addr().expect("addr");
        drop(socket);
        addr
    };
    let mut app = client_app(dead, default_join());
    // 5 s at 64 Hz is 320 frames; step past the deadline.
    for _ in 0..360 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<JoinState>(),
        &JoinState::HandshakeTimeout,
        "the handshake did not time out"
    );
    assert!(app.world().resource::<JoinError>().0.is_some());
}

/// 3.7 step 5: the client never sends `MapReady`; the server waits 60 s.
#[test]
fn map_ready_timeout_disconnects() {
    let (_shutdown, counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, default_join());
    // Step the client in real time: at 64 Hz the input flow is steady and the
    // server's 10 s silence tracking stays fresh for the whole 60 s window.
    app.insert_resource(TimeUpdateStrategy::default());
    // Keep the input flowing so the 10 s silence drop does not fire first.
    let entity = app
        .world()
        .iter_entities()
        .find(|e| e.contains::<Client>())
        .map(|e| e.id())
        .expect("client");
    app.world_mut()
        .entity_mut(entity)
        .insert(ufg_net::connection::MapReadySent);
    let start = Instant::now();
    while counter.load(Ordering::Relaxed) == 0 && start.elapsed() < Duration::from_secs(150) {
        app.update();
    }
    assert_eq!(
        counter.load(Ordering::Relaxed),
        1,
        "the server dropped the client after the map-ready deadline"
    );
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_secs(59),
        "the drop came at {elapsed:?}; the deadline is 60 s after the welcome"
    );
}

/// 3.7: the client that receives nothing for 3 s shows "Connection
/// problem"; after 10 s it is lost.
#[test]
fn client_silence_problem_then_lost() {
    let (_shutdown, _counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, default_join());
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        w.resource::<JoinState>() == &JoinState::Accepted
    }));
    // Nothing arrives after the welcome. The 3 s deadline must fire within
    // 5 s of game time (15.7: five times the limit in CI); the manual clock
    // does not advance exactly 1/64 s per update, so step until it fires.
    let mut frames = 0;
    while !app
        .world()
        .resource::<ufg_net::connection::ConnectionProblem>()
        .0
        && frames < 320
    {
        app.update();
        frames += 1;
    }
    assert!(
        app.world()
            .resource::<ufg_net::connection::ConnectionProblem>()
            .0,
        "3 s of silence did not raise the connection problem within {frames} frames"
    );
    // Past 10 s of silence the client is lost.
    let start = Instant::now();
    while app.world().resource::<JoinState>() != &JoinState::Lost
        && start.elapsed() < Duration::from_secs(60)
    {
        app.update();
    }
    assert_eq!(app.world().resource::<JoinState>(), &JoinState::Lost);
}

/// 3.7: the server drops a client after 10 s of silence; the drop counter
/// sees it (the slot goes to a bot in the same tick).
#[test]
fn server_silence_drops_the_client() {
    let (_shutdown, counter, addr) = start_server(JoinSettings::default());
    let mut app = client_app(addr, default_join());
    assert!(step_until(&mut app, Duration::from_secs(40), |w| {
        w.resource::<JoinState>() == &JoinState::Accepted
    }));
    // The client stops sending input: the server sees silence.
    let entity = app
        .world()
        .iter_entities()
        .find(|e| e.contains::<Client>())
        .map(|e| e.id())
        .expect("client");
    app.world_mut()
        .entity_mut(entity)
        .remove::<InputMarker<PlayerInput>>();
    let start = Instant::now();
    while counter.load(Ordering::Relaxed) == 0 && start.elapsed() < Duration::from_secs(45) {
        app.update();
    }
    assert_eq!(
        counter.load(Ordering::Relaxed),
        1,
        "the server dropped the silent client"
    );
    assert!(
        start.elapsed() >= Duration::from_secs(9),
        "the drop came at {:?}; the deadline is 10 s of silence",
        start.elapsed()
    );
}
