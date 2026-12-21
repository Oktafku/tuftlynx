//! Load runs (nextest profile `load`): 1000 simulated nodes against the shipped broker configuration and the
//! `wm-gateway` binary, all on one machine. Every frame flips its room's maximum-level alarm (WM-ALM-03), so each
//! accepted frame produces exactly one alert, and a reader on `wm/alerts/#` measures latency and throughput from the
//! alert stream. Latency is taken where the reader receives the alert, one broker hop after the gateway publishes
//! it, so the value is an upper bound. Run length: `WM_LOAD_SECONDS` (default 60); shorter runs record no evidence.

use std::time::Duration;

use rumqttc::QoS;
use tokio::task::JoinSet;

use crate::support::{
    Broker, GatewayProcess, LOUD, Monitor, PROBE_NODE, Pki, Placement, QUIET, Received, connect, drive, frame, now_ms,
    reading, wait_gateway_ready,
};

/// Design load: nodes per gateway (WM-PERF-01).
const NODES: u32 = 1_000;
/// Run length the requirements ask for.
const REQUIRED_SECONDS: u64 = 60;

fn seconds() -> u64 {
    std::env::var("WM_LOAD_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(REQUIRED_SECONDS)
}

fn as_f64(v: u64) -> f64 {
    f64::from(u32::try_from(v).unwrap_or(u32::MAX))
}

/// What one load run produced.
struct Run {
    published: u64,
    accepted: u64,
    alerts: Vec<Received>,
}

/// Runs `NODES` nodes, each sending one frame every `period_ms`, for `seconds`.
async fn run(period_ms: u64, seconds: u64) -> Run {
    let placements: Vec<Placement> = (1..=NODES)
        .map(|n| Placement {
            node: n,
            room: format!("r{n}"),
        })
        .collect();
    let broker = Broker::start(&Pki::new(), placements.iter().map(|p| p.node));
    let monitor = Monitor::start(&broker).await;
    let gateway = GatewayProcess::start(&broker, &placements);
    wait_gateway_ready(&broker, &monitor).await;

    // Connect every node first (50 handshakes at a time, as nodes would come up over a few seconds), then start
    // the clocks together, spread evenly over one frame period.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(50));
    let mut connecting = JoinSet::new();
    for n in 1..=NODES {
        let opts = broker.options(&format!("load-{n}"), &n.to_string());
        let gate = std::sync::Arc::clone(&gate);
        connecting.spawn(async move {
            let _permit = gate.acquire_owned().await.expect("semaphore open");
            (n, connect(opts).await.expect("node connects"))
        });
    }
    let mut nodes = Vec::new();
    while let Some(joined) = connecting.join_next().await {
        let (n, (client, eventloop)) = joined.expect("connect task");
        nodes.push((n, client, drive(eventloop)));
    }

    let period = Duration::from_millis(period_ms);
    let start = tokio::time::Instant::now() + Duration::from_secs(1);
    let frames_per_node = seconds * 1_000 / period_ms;
    let mut sending = JoinSet::new();
    for (n, client, _) in &nodes {
        let (n, client) = (*n, client.clone());
        let mut tick = tokio::time::interval_at(start + period * n / NODES, period);
        sending.spawn(async move {
            let topic = format!("wm/frames/{n}");
            for k in 0..frames_per_node {
                tick.tick().await;
                let level = if k % 2 == 0 { LOUD } else { QUIET };
                let bytes = frame(n, k + 1, reading(now_ms(), level));
                client
                    .publish(&topic, QoS::AtLeastOnce, false, bytes)
                    .await
                    .expect("queue publish");
            }
            frames_per_node
        });
    }
    let mut published = 0;
    while let Some(sent) = sending.join_next().await {
        published += sent.expect("send task");
    }

    let is_load_alarm = |a: &Received| a.rule == "noise_max_level" && a.room != "probe";
    let expected = usize::try_from(published).expect("count fits");
    monitor
        .wait_for(Duration::from_secs(30), |all| {
            all.iter().filter(|a| is_load_alarm(a)).count() >= expected
        })
        .await;
    let frames = gateway.stop();
    for (_, client, poll) in nodes {
        let _ = client.disconnect().await;
        poll.abort();
    }
    let accepted = frames.iter().filter(|f| f.node != PROBE_NODE).count();
    Run {
        published,
        accepted: u64::try_from(accepted).expect("count fits"),
        alerts: monitor.alerts().into_iter().filter(is_load_alarm).collect(),
    }
}

/// Nearest-rank percentile of sorted values.
fn percentile(sorted: &[u64], p: usize) -> u64 {
    let rank = (p * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

/// One run serves two requirements, so the test sits in both modules and Snoutfox links it to both.
mod wm_perf_01 {
    mod wm_perf_03 {
        use crate::load::{NODES, REQUIRED_SECONDS, as_f64, percentile, run, seconds};

        /// 1000 nodes at one frame per second: p99 alarm latency (WM-PERF-01) and frame loss (WM-PERF-03).
        #[tokio::test(flavor = "multi_thread")]
        async fn alarm_latency_and_frame_loss_at_1000_nodes_1_hz() {
            let secs = seconds();
            let r = run(1_000, secs).await;
            let mut latency: Vec<u64> = r.alerts.iter().map(|a| a.arrived_ms.saturating_sub(a.at_ms)).collect();
            latency.sort_unstable();
            let p99 = percentile(&latency, 99);
            let lost = r.published - r.accepted.min(r.published);
            let loss_ratio = as_f64(lost) / as_f64(r.published);
            let source = format!("tests/system/load.rs: {NODES} nodes, 1 Hz, {secs} s, one machine");
            if secs >= REQUIRED_SECONDS {
                wm_evidence::record("WM-PERF-01", "alarm_latency_p99_ms", as_f64(p99), &source).unwrap();
                wm_evidence::record("WM-PERF-03", "frame_loss_ratio", loss_ratio, &source).unwrap();
            }
            println!(
                "published {} accepted {} alerts {} p50 {} ms p99 {} ms max {} ms",
                r.published,
                r.accepted,
                latency.len(),
                percentile(&latency, 50),
                p99,
                latency.last().copied().unwrap_or_default()
            );
            assert_eq!(lost, 0, "frames lost");
            assert_eq!(
                latency.len(),
                usize::try_from(r.accepted).unwrap(),
                "one alert per accepted frame"
            );
            assert!(p99 <= 200, "p99 alarm latency {p99} ms");
        }
    }
}

mod wm_perf_02 {
    use super::{NODES, REQUIRED_SECONDS, as_f64, run, seconds};

    /// Offered load 2500 frames per second (1000 nodes, one frame every 400 ms). The recorded value is what the
    /// gateway processed, measured from the first to the last alert, so it cannot exceed the offered load.
    #[tokio::test(flavor = "multi_thread")]
    async fn gateway_sustains_2000_frames_per_second() {
        let secs = seconds();
        let r = run(400, secs).await;
        let (first, last) = (r.alerts.first().unwrap(), r.alerts.last().unwrap());
        let window_s = as_f64(last.arrived_ms - first.arrived_ms) / 1_000.0;
        let rate = as_f64(u64::try_from(r.alerts.len()).unwrap() - 1) / window_s;
        if secs >= REQUIRED_SECONDS {
            let source = format!("tests/system/load.rs: {NODES} nodes, 2.5 Hz offered, {secs} s, one machine");
            wm_evidence::record("WM-PERF-02", "gateway_frames_per_s", rate, &source).unwrap();
        }
        println!(
            "published {} accepted {} rate {rate:.0} frames/s over {window_s:.1} s",
            r.published, r.accepted
        );
        assert_eq!(r.accepted, r.published, "frames lost");
        assert!(rate >= 2_000.0, "{rate:.0} frames/s");
    }
}
