//! One node account floods the broker while another node keeps sending.

mod wm_sec_09 {
    use std::time::{Duration, Instant};

    use rumqttc::QoS;

    use crate::support::{
        Broker, GatewayProcess, Monitor, Pki, Placement, QUIET, connect, drive, frame, now_ms, reading,
        wait_gateway_ready,
    };

    /// Longer than the shared broker queue took to overflow before the limit moved ahead of the signature check.
    const FLOOD: Duration = Duration::from_secs(20);

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_flood_of_forged_frames_costs_another_node_no_reading() {
        let broker = Broker::start(&Pki::new(), [1, 2]);
        let monitor = Monitor::start(&broker).await;
        let placements = [1, 2].map(|node| Placement {
            node,
            room: format!("r{node}"),
        });
        let gateway = GatewayProcess::start(&broker, &placements);
        wait_gateway_ready(&broker, &monitor).await;

        let (flooder, l1) = connect(broker.options("t-flood", "1")).await.unwrap();
        let (honest, l2) = connect(broker.options("t-honest", "2")).await.unwrap();
        let polls = [drive(l1), drive(l2)];
        let mut forged = frame(1, 1, reading(now_ms(), QUIET));
        *forged.last_mut().unwrap() ^= 1;
        let flood = tokio::spawn(async move {
            let end = Instant::now() + FLOOD;
            let mut sent = 0_u32;
            while Instant::now() < end {
                flooder
                    .publish("wm/frames/1", QoS::AtLeastOnce, false, forged.clone())
                    .await
                    .unwrap();
                sent += 1;
            }
            sent
        });

        let mut sent = Vec::new();
        while !flood.is_finished() {
            let counter = u64::try_from(sent.len()).unwrap() + 1;
            honest
                .publish(
                    "wm/frames/2",
                    QoS::AtLeastOnce,
                    false,
                    frame(2, counter, reading(now_ms(), QUIET)),
                )
                .await
                .unwrap();
            sent.push(counter);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let forged_sent = flood.await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        for p in polls {
            p.abort();
        }
        let kept: Vec<u64> = gateway
            .stop()
            .iter()
            .filter(|f| f.node == 2)
            .map(|f| f.counter)
            .collect();
        println!(
            "flood: {forged_sent} frames; node 2 kept {} of {}",
            kept.len(),
            sent.len()
        );
        assert!(
            forged_sent > 60_000,
            "only {forged_sent} frames: the flood could not have filled the queue"
        );
        assert_eq!(kept, sent, "node 2 lost readings");
    }
}
