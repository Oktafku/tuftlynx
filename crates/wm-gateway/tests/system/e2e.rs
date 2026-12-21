//! One simulated node, the broker and the gateway binary, end to end.

mod wm_alm_03 {
    use std::time::Duration;

    use wm_node::Node;
    use wm_node::sim::{Connection, Scenario};

    use crate::support::{Broker, GatewayProcess, Monitor, Pki, Placement, node_key, password, wait_gateway_ready};

    /// The loud scenario has an impact of about 120 dB(A) `L_AFmax` at seconds 0 and 10; each must reach a reader of
    /// `wm/alerts/hall` as a raised maximum-level alarm with the indicative notice, and clear again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn loud_impact_from_a_simulated_node_reaches_the_alert_topic() {
        let broker = Broker::start(&Pki::new(), [1]);
        let monitor = Monitor::start(&broker).await;
        let gateway = GatewayProcess::start(
            &broker,
            &[Placement {
                node: 1,
                room: "hall".into(),
            }],
        );
        wait_gateway_ready(&broker, &monitor).await;

        let conn = Connection {
            host: "localhost".into(),
            port: broker.port,
            tls: wm_gateway::tls::client_config(&broker.ca_file()).unwrap(),
            password: Some(password("1")),
        };
        let lost = Box::pin(wm_node::sim::run(
            Node::new(1, node_key(1), 1),
            Scenario::Loud,
            conn,
            Some(12),
        ))
        .await;
        assert_eq!(lost, 0, "node lost readings");

        let max_level = |a: &crate::support::Received| a.room == "hall" && a.rule == "noise_max_level";
        let alerts = monitor
            .wait_for(Duration::from_secs(5), |all| {
                all.iter().filter(|a| max_level(a)).count() >= 4
            })
            .await;
        let states: Vec<&str> = alerts
            .iter()
            .filter(|a| max_level(a))
            .map(|a| a.state.as_str())
            .collect();
        assert_eq!(states, ["raised", "cleared", "raised", "cleared"], "{alerts:#?}");
        let raised = alerts.iter().find(|a| max_level(a)).unwrap();
        assert!(raised.json["value"].as_f64().unwrap() >= 115.0, "{:?}", raised.json);
        assert_eq!(raised.json["requirement"], "WM-ALM-03");
        assert_eq!(raised.json["notice"], wm_shared::thresholds::INDICATIVE_NOTICE);

        let frames: Vec<_> = gateway.stop().into_iter().filter(|f| f.node == 1).collect();
        assert_eq!(frames.len(), 12, "accepted frames from node 1");
        assert!(
            frames.windows(2).all(|w| w[0].counter < w[1].counter),
            "counters not increasing"
        );
    }
}
