//! Test support: a throwaway PKI, a Mosquitto broker started from the shipped `deploy/` files, the gateway binary,
//! and small MQTT helpers. Needs `mosquitto` and `mosquitto_passwd` (Mosquitto 2.x) on the machine.

use std::fmt::Write as _;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
use rumqttc::{AsyncClient, ConnectionError, Event, EventLoop, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use wm_gateway::core::Accepted;
use wm_shared::SigningKey;
use wm_shared::frame::{Frame, Reading};

/// User name of the gateway on the broker (the shipped ACL grants it `wm/frames/+`).
pub(crate) const GATEWAY_USER: &str = "wm-gateway";
/// User name of an alert reader on the broker (the shipped ACL grants it `wm/alerts/#`).
pub(crate) const MONITOR_USER: &str = "wm-monitor";
/// Node and room used to find out when the gateway is subscribed.
pub(crate) const PROBE_NODE: u32 = 4_000_000_000;

/// Test-only password of a broker user.
pub(crate) fn password(user: &str) -> String {
    format!("test-password-{user}")
}

/// Signing key of test node `id`, derived from the ID so the gateway's registry can be written in advance.
pub(crate) fn node_key(id: u32) -> SigningKey {
    let mut seed = [0x5A; 32];
    seed[..4].copy_from_slice(&id.to_le_bytes());
    SigningKey::from_bytes(&seed)
}

/// Milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> u64 {
    wm_gateway::service::now_ms()
}

/// A site CA and a server certificate for `localhost`, both made fresh for each test. All fields are PEM text.
pub(crate) struct Pki {
    pub(crate) ca: String,
    cert: String,
    key: String,
}

impl Pki {
    pub(crate) fn new() -> Self {
        let ca_key = KeyPair::generate().expect("CA key");
        let mut ca = CertificateParams::new(Vec::<String>::new()).expect("CA params");
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.distinguished_name
            .push(DnType::CommonName, "workshop monitor test CA");
        let ca_cert = ca.self_signed(&ca_key).expect("CA certificate");
        let issuer = Issuer::new(ca, ca_key);
        let key = KeyPair::generate().expect("server key");
        let server = CertificateParams::new(vec!["localhost".to_owned()]).expect("server params");
        let cert = server.signed_by(&key, &issuer).expect("server certificate");
        Self {
            ca: ca_cert.pem(),
            cert: cert.pem(),
            key: key.serialize_pem(),
        }
    }
}

/// A Mosquitto broker running the shipped `deploy/mosquitto.conf` and `deploy/acl`. Only the file directory
/// (`/etc/mosquitto/` becomes a temp dir) and the port number are changed. Killed on drop.
pub(crate) struct Broker {
    child: Child,
    pub(crate) port: u16,
    dir: tempfile::TempDir,
}

fn deploy_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy").join(name)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("free port")
        .port()
}

fn running_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status").is_ok_and(|s| {
        s.lines()
            .any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(1) == Some("0"))
    })
}

fn mosquitto() -> &'static str {
    if Path::new("/usr/sbin/mosquitto").exists() {
        "/usr/sbin/mosquitto"
    } else {
        "mosquitto"
    }
}

impl Broker {
    /// Starts a broker with users for the gateway, the monitor and each node in `nodes`.
    pub(crate) fn start(pki: &Pki, nodes: impl IntoIterator<Item = u32>) -> Self {
        let dir = tempfile::tempdir().expect("broker directory");
        let path = dir.path();
        std::fs::write(path.join("wm-ca.pem"), &pki.ca).expect("wm-ca.pem");
        std::fs::write(path.join("wm-server.pem"), &pki.cert).expect("wm-server.pem");
        std::fs::write(path.join("wm-server.key"), &pki.key).expect("wm-server.key");
        std::fs::copy(deploy_file("acl"), path.join("wm-acl")).expect("wm-acl");

        let mut users = String::new();
        for user in [GATEWAY_USER.to_owned(), MONITOR_USER.to_owned()]
            .into_iter()
            .chain(nodes.into_iter().chain([PROBE_NODE]).map(|n| n.to_string()))
        {
            writeln!(users, "{user}:{}", password(&user)).expect("write to string");
        }
        std::fs::write(path.join("wm-passwd"), users).expect("wm-passwd");
        restrict(&path.join("wm-passwd"));
        let status = Command::new("mosquitto_passwd")
            .arg("-U")
            .arg(path.join("wm-passwd"))
            .status()
            .expect("mosquitto_passwd (install Mosquitto 2.x)");
        assert!(status.success(), "mosquitto_passwd -U failed");

        let port = free_port();
        let shipped = std::fs::read_to_string(deploy_file("mosquitto.conf")).expect("deploy/mosquitto.conf");
        assert!(
            shipped.contains("/etc/mosquitto/wm-") && shipped.contains("listener 8883\n"),
            "config changed shape"
        );
        let conf = shipped
            .replace("/etc/mosquitto/", &format!("{}/", path.display()))
            .replace("listener 8883\n", &format!("listener {port}\n"));
        std::fs::write(path.join("mosquitto.conf"), conf).expect("mosquitto.conf");

        for f in ["wm-passwd", "wm-acl", "wm-server.key"] {
            restrict(&path.join(f));
        }
        if running_as_root() {
            // Mosquitto started as root drops to the `mosquitto` user, which must be able to read the files.
            let status = Command::new("chown")
                .arg("-R")
                .arg("mosquitto:")
                .arg(path)
                .status()
                .expect("chown");
            assert!(status.success(), "chown to mosquitto failed");
        }

        let log = std::fs::File::create(path.join("broker.log")).expect("broker log");
        let child = Command::new(mosquitto())
            .arg("-c")
            .arg(path.join("mosquitto.conf"))
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("mosquitto (install Mosquitto 2.x)");
        let mut broker = Self { child, port, dir };
        broker.wait_listening();
        broker
    }

    fn wait_listening(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            if let Ok(Some(status)) = self.child.try_wait() {
                panic!("mosquitto exited ({status}): {}", self.log());
            }
            assert!(Instant::now() < deadline, "mosquitto did not listen: {}", self.log());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What the broker wrote to stderr.
    pub(crate) fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("broker.log")).unwrap_or_default()
    }

    /// Process ID of the broker.
    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The site CA file.
    pub(crate) fn ca_file(&self) -> PathBuf {
        self.dir.path().join("wm-ca.pem")
    }

    /// MQTT options for `user` over TLS 1.3, trusting the site CA, with the user's password.
    pub(crate) fn options(&self, client_id: &str, user: &str) -> MqttOptions {
        let tls = wm_gateway::tls::client_config(&self.ca_file()).expect("client TLS config");
        let mut opts = MqttOptions::new(client_id, "localhost", self.port);
        opts.set_keep_alive(Duration::from_secs(5))
            .set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(tls)))
            .set_credentials(user, password(user));
        opts
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("chmod 600");
}

/// Connects and waits for the broker's answer: the client on success, the connection error otherwise.
pub(crate) async fn connect(opts: MqttOptions) -> Result<(AsyncClient, EventLoop), ConnectionError> {
    let (client, mut eventloop) = AsyncClient::new(opts, 100);
    let answer = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => return Ok(()),
                Ok(_) => {}
                Err(e) => return Err(e),
            }
        }
    })
    .await
    .expect("broker answered within 10 s");
    answer.map(|()| (client, eventloop))
}

/// Keeps polling an event loop in the background so publishes leave and acknowledgements arrive.
pub(crate) fn drive(mut eventloop: EventLoop) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move { while eventloop.poll().await.is_ok() {} })
}

/// One alert as a reader on `wm/alerts/#` received it.
#[derive(Debug, Clone)]
pub(crate) struct Received {
    pub(crate) at_ms: u64,
    pub(crate) arrived_ms: u64,
    pub(crate) room: String,
    pub(crate) rule: String,
    pub(crate) state: String,
    pub(crate) json: serde_json::Value,
}

/// A reader subscribed to all alert topics, recording every alert with the time it arrived.
pub(crate) struct Monitor {
    alerts: Arc<Mutex<Vec<Received>>>,
    _task: tokio::task::JoinHandle<()>,
}

impl Monitor {
    pub(crate) async fn start(broker: &Broker) -> Self {
        let mut opts = broker.options("wm-test-monitor", MONITOR_USER);
        opts.set_inflight(1_000);
        let (client, mut eventloop) = AsyncClient::new(opts, 100);
        client
            .subscribe("wm/alerts/#", QoS::AtLeastOnce)
            .await
            .expect("subscribe");
        let alerts = Arc::new(Mutex::new(Vec::new()));
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let sink = Arc::clone(&alerts);
        let task = tokio::spawn(async move {
            let mut ready = Some(ready_tx);
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Packet::SubAck(_))) => {
                        if let Some(tx) = ready.take() {
                            let _ = tx.send(());
                        }
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => {
                        let arrived_ms = now_ms();
                        let json: serde_json::Value = serde_json::from_slice(&p.payload).expect("alert is JSON");
                        let field = |k: &str| json[k].as_str().unwrap_or_default().to_owned();
                        let alert = Received {
                            at_ms: json["at_ms"].as_u64().expect("at_ms"),
                            arrived_ms,
                            room: field("room"),
                            rule: field("rule"),
                            state: field("state"),
                            json,
                        };
                        sink.lock().expect("alerts lock").push(alert);
                    }
                    Ok(_) => {}
                    Err(_) => break, // broker gone at the end of a test; missing alerts show in the counts
                }
            }
        });
        tokio::time::timeout(Duration::from_secs(10), ready_rx)
            .await
            .expect("monitor subscribed within 10 s")
            .expect("monitor task alive");
        Self { alerts, _task: task }
    }

    /// Alerts received so far.
    pub(crate) fn alerts(&self) -> Vec<Received> {
        self.alerts.lock().expect("alerts lock").clone()
    }

    /// Waits up to `timeout` until `done` holds for the alerts received so far.
    pub(crate) async fn wait_for(&self, timeout: Duration, done: impl Fn(&[Received]) -> bool) -> Vec<Received> {
        let deadline = Instant::now() + timeout;
        loop {
            let alerts = self.alerts();
            if done(&alerts) || Instant::now() > deadline {
                return alerts;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// A room with one node, as it appears in `site.toml`.
pub(crate) struct Placement {
    pub(crate) node: u32,
    pub(crate) room: String,
}

/// The `wm-gateway` binary running `run` on its own data directory. Stopped with SIGINT, like Ctrl-C.
pub(crate) struct GatewayProcess {
    child: Option<Child>,
    pub(crate) data_dir: tempfile::TempDir,
}

impl GatewayProcess {
    /// Writes `site.toml` for `placements` (plus the probe node) and starts the gateway against `broker`.
    pub(crate) fn start(broker: &Broker, placements: &[Placement]) -> Self {
        let data_dir = tempfile::tempdir().expect("gateway data directory");
        std::fs::copy(broker.ca_file(), data_dir.path().join("ca.pem")).expect("copy CA");
        let mut site = format!(
            "[gateway]\nbroker_host = \"localhost\"\nbroker_port = {}\nca_file = \"ca.pem\"\nusername = \"{GATEWAY_USER}\"\n",
            broker.port
        );
        let probe = Placement {
            node: PROBE_NODE,
            room: "probe".to_owned(),
        };
        let mut rooms = std::collections::BTreeSet::new();
        for p in placements.iter().chain([&probe]) {
            if rooms.insert(p.room.clone()) {
                write!(site, "\n[[room]]\nid = \"{}\"\nwork_type = \"other\"\n", p.room).expect("write to string");
            }
        }
        for p in placements.iter().chain([&probe]) {
            let key = hex::encode(node_key(p.node).verifying_key().to_bytes());
            write!(
                site,
                "\n[[node]]\nid = {}\nroom = \"{}\"\npublic_key = \"{key}\"\n",
                p.node, p.room
            )
            .expect("write to string");
        }
        std::fs::write(data_dir.path().join(wm_gateway::store::SITE), site).expect("site.toml");
        let mut gateway = Self { child: None, data_dir };
        gateway.run();
        gateway
    }

    /// Starts the binary on the existing data directory, also after [`Self::interrupt`].
    pub(crate) fn run(&mut self) {
        let log = std::fs::File::create(self.data_dir.path().join("gateway.log")).expect("gateway log");
        let child = Command::new(env!("CARGO_BIN_EXE_wm-gateway"))
            .arg("--data-dir")
            .arg(self.data_dir.path())
            .arg("run")
            .env("WM_BROKER_PASSWORD", password(GATEWAY_USER))
            .env("RUST_LOG", "warn")
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("wm-gateway binary");
        self.child = Some(child);
    }

    /// Process ID of the gateway.
    pub(crate) fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }

    /// What the gateway wrote to stderr.
    pub(crate) fn log(&self) -> String {
        std::fs::read_to_string(self.data_dir.path().join("gateway.log")).unwrap_or_default()
    }

    /// Stops the gateway as Ctrl-C would and returns every frame it logged as accepted.
    pub(crate) fn stop(mut self) -> Vec<Accepted> {
        self.interrupt();
        wm_gateway::store::read_frames(self.data_dir.path())
            .expect("frame log")
            .frames
    }

    /// Stops the gateway as Ctrl-C would and keeps its data directory.
    pub(crate) fn interrupt(&mut self) {
        let mut child = self.child.take().expect("gateway running");
        let pid = child.id().to_string();
        let sent = Command::new("kill").args(["-INT", &pid]).status().expect("kill");
        assert!(sent.success(), "SIGINT to gateway failed");
        let status = child.wait().expect("gateway exit");
        assert!(status.success(), "gateway exit {status}: {}", self.log());
    }
}

impl Drop for GatewayProcess {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Maximum A-weighted level of a loud test reading: 120 dB, above the 115 dB limit (WM-ALM-03).
pub(crate) const LOUD: u16 = 12_000;
/// Maximum A-weighted level of a quiet test reading: 80 dB.
pub(crate) const QUIET: u16 = 8_000;

/// A reading in a normal room with the given maximum A-weighted level (centi-dB).
pub(crate) fn reading(timestamp_ms: u64, lafmax_centi_db: u16) -> Reading {
    Reading {
        timestamp_ms,
        temperature_centi_c: 2_000,
        humidity_deci_pct: 450,
        laeq_centi_db: 7_000,
        lafmax_centi_db,
        lcpeak_centi_db: 10_000,
        co2_ppm: 600,
        illuminance_lux: 500,
    }
}

/// Signs a frame of test node `node`.
pub(crate) fn frame(node: u32, counter: u64, reading: Reading) -> Vec<u8> {
    Frame {
        node_id: node,
        counter,
        reading,
    }
    .seal(&node_key(node))
    .as_bytes()
    .to_vec()
}

/// Sends loud and quiet frames from the probe node until the gateway answers with an alert, so the test knows the
/// gateway is connected and subscribed. Frames sent before that would be dropped by the broker.
pub(crate) async fn wait_gateway_ready(broker: &Broker, monitor: &Monitor) {
    let user = PROBE_NODE.to_string();
    let (client, eventloop) = connect(broker.options("wm-test-probe", &user))
        .await
        .expect("probe connects");
    let poll = drive(eventloop);
    let topic = format!("wm/frames/{PROBE_NODE}");
    let deadline = Instant::now() + Duration::from_secs(20);
    for counter in 1.. {
        let level = if counter % 2 == 1 { LOUD } else { QUIET };
        let bytes = frame(PROBE_NODE, counter, reading(now_ms(), level));
        client
            .publish(&topic, QoS::AtLeastOnce, false, bytes)
            .await
            .expect("probe publish");
        tokio::time::sleep(Duration::from_millis(200)).await;
        if monitor.alerts().iter().any(|a| a.room == "probe") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "gateway did not answer the probe within 20 s"
        );
    }
    let _ = client.disconnect().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    poll.abort();
}

/// TCP ports the process `pid` listens on, and the number of UDP sockets it holds (Linux `/proc`).
pub(crate) fn listening_sockets(pid: u32) -> (Vec<u16>, usize) {
    let inodes: std::collections::HashSet<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .expect("process fd table")
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .filter_map(|l| {
            let l = l.to_string_lossy().into_owned();
            l.strip_prefix("socket:[")?.strip_suffix(']').map(str::to_owned)
        })
        .collect();
    let rows = |table: &str| -> Vec<Vec<String>> {
        std::fs::read_to_string(format!("/proc/{pid}/net/{table}"))
            .unwrap_or_default()
            .lines()
            .skip(1)
            .map(|l| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
            .filter(|cols| cols.len() > 9 && inodes.contains(&cols[9]))
            .collect()
    };
    let mut tcp: Vec<u16> = ["tcp", "tcp6"]
        .iter()
        .flat_map(|t| rows(t))
        .filter(|cols| cols[3] == "0A")
        .filter_map(|cols| u16::from_str_radix(cols[1].rsplit(':').next()?, 16).ok())
        .collect();
    tcp.sort_unstable();
    tcp.dedup();
    let udp = ["udp", "udp6"].iter().map(|t| rows(t).len()).sum();
    (tcp, udp)
}
