//! The gateway stops and starts again while a node keeps sending.

mod wm_sec_09 {
    use std::time::Duration;

    use rumqttc::QoS;

    use crate::support::{
        Broker, GatewayProcess, Monitor, Pki, Placement, QUIET, connect, drive, frame, now_ms, reading,
        wait_gateway_ready,
    };

    /// One minute at one frame per second, what the broker queue is sized for (WM-PERF-03).
    const BACKLOG: u64 = 60;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_minute_of_queued_frames_passes_the_limit_after_a_restart() {
        let broker = Broker::start(&Pki::new(), [1]);
        let monitor = Monitor::start(&broker).await;
        let placements = [Placement {
            node: 1,
            room: "r1".to_owned(),
        }];
        let mut gateway = GatewayProcess::start(&broker, &placements);
        wait_gateway_ready(&broker, &monitor).await;
        gateway.interrupt();

        let (node, eventloop) = connect(broker.options("t-node", "1")).await.unwrap();
        let poll = drive(eventloop);
        let stopped_at = now_ms() - BACKLOG * 1000;
        for counter in 1..=BACKLOG {
            let bytes = frame(1, counter, reading(stopped_at + counter * 1000, QUIET));
            node.publish("wm/frames/1", QoS::AtLeastOnce, false, bytes)
                .await
                .unwrap();
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        gateway.run();
        tokio::time::sleep(Duration::from_secs(5)).await;
        poll.abort();

        let kept: Vec<u64> = gateway
            .stop()
            .iter()
            .filter(|f| f.node == 1)
            .map(|f| f.counter)
            .collect();
        assert_eq!(kept, (1..=BACKLOG).collect::<Vec<_>>());
    }
}
