//! The shipped broker configuration: TLS only, one listener, password and topic access per user.

mod wm_sec_04 {
    use std::process::{Command, Stdio};

    use rumqttc::{ConnectionError, MqttOptions};

    use crate::support::{Broker, GATEWAY_USER, Pki, connect, password};

    fn openssl_handshake(port: u16, version_flag: &str) -> bool {
        Command::new("openssl")
            .args([
                "s_client",
                "-connect",
                &format!("127.0.0.1:{port}"),
                "-servername",
                "localhost",
                version_flag,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("openssl")
            .success()
    }

    #[tokio::test]
    async fn tls13_client_that_trusts_the_site_ca_connects() {
        let broker = Broker::start(&Pki::new(), [1]);
        let result = connect(broker.options("t-ok", GATEWAY_USER)).await;
        assert!(result.is_ok(), "{:?}\n{}", result.err(), broker.log());
    }

    #[tokio::test]
    async fn plaintext_mqtt_is_refused() {
        let broker = Broker::start(&Pki::new(), [1]);
        let mut opts = MqttOptions::new("t-plain", "localhost", broker.port);
        opts.set_credentials(GATEWAY_USER, password(GATEWAY_USER));
        assert!(connect(opts).await.is_err(), "plaintext MQTT was accepted");
    }

    #[test]
    fn tls12_handshake_is_refused_and_tls13_is_accepted() {
        let broker = Broker::start(&Pki::new(), [1]);
        assert!(
            openssl_handshake(broker.port, "-tls1_3"),
            "TLS 1.3 control handshake failed"
        );
        assert!(
            !openssl_handshake(broker.port, "-tls1_2"),
            "TLS 1.2 handshake succeeded"
        );
    }

    #[tokio::test]
    async fn client_rejects_a_broker_certificate_from_another_ca() {
        let broker = Broker::start(&Pki::new(), [1]);
        let other = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(other.path(), Pki::new().ca).unwrap();
        let tls = wm_gateway::tls::client_config(other.path()).unwrap();
        let mut opts = broker.options("t-other-ca", GATEWAY_USER);
        opts.set_transport(rumqttc::Transport::tls_with_config(rumqttc::TlsConfiguration::Rustls(
            tls,
        )));
        match connect(opts).await {
            Err(ConnectionError::Tls(_)) => {}
            other => panic!("expected a TLS failure, got {:?}", other.map(|_| ())),
        }
    }
}

mod wm_sec_11 {
    use std::time::Duration;

    use crate::support::{Broker, GatewayProcess, Monitor, Pki, Placement, listening_sockets, wait_gateway_ready};

    #[test]
    fn broker_listens_on_exactly_one_port() {
        let broker = Broker::start(&Pki::new(), [1]);
        let (tcp, udp) = listening_sockets(broker.pid());
        assert_eq!(tcp, vec![broker.port], "broker listens on {tcp:?}");
        assert_eq!(udp, 0, "broker holds UDP sockets");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn gateway_process_listens_on_no_port() {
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
        tokio::time::sleep(Duration::from_millis(200)).await;
        let (tcp, udp) = listening_sockets(gateway.pid());
        assert!(tcp.is_empty(), "gateway listens on {tcp:?}");
        assert_eq!(udp, 0, "gateway holds UDP sockets");
        gateway.stop();
    }
}

mod wm_sec_12 {
    use std::time::Duration;

    use rumqttc::{ConnectionError, Event, Packet, QoS};

    use crate::support::{Broker, GATEWAY_USER, Pki, connect, drive};

    /// Collects payloads on `wm/frames/+` as the gateway user for `secs` seconds after `act` runs.
    async fn frames_seen(broker: &Broker, secs: u64, act: impl AsyncFnOnce()) -> Vec<usize> {
        let (reader, mut events) = connect(broker.options("wm-gateway", GATEWAY_USER))
            .await
            .expect("gateway user connects");
        reader
            .subscribe("wm/frames/+", QoS::AtLeastOnce)
            .await
            .expect("subscribe");
        let mut act = Some(act);
        let mut sizes = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(secs), async {
            loop {
                match events.poll().await {
                    Ok(Event::Incoming(Packet::SubAck(_))) => {
                        if let Some(a) = act.take() {
                            a().await;
                        }
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => sizes.push(p.payload.len()),
                    Ok(_) => {}
                    Err(e) => panic!("gateway connection lost: {e}"),
                }
            }
        })
        .await;
        sizes
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_account_cannot_take_over_the_gateway_session() {
        let broker = Broker::start(&Pki::new(), [1]);
        let mut held = None;
        let seen = frames_seen(&broker, 3, async || {
            let (node, l) = connect(broker.options("wm-gateway", "1")).await.unwrap();
            let p = drive(l);
            node.publish("wm/frames/1", QoS::AtLeastOnce, false, vec![0u8; 100])
                .await
                .unwrap();
            held = Some((node, p));
        })
        .await;
        assert_eq!(
            seen,
            vec![100],
            "gateway kept its connection and got the frame\n{}",
            broker.log()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn packets_over_one_kib_are_refused_and_other_frames_still_arrive() {
        let broker = Broker::start(&Pki::new(), [1, 2]);
        let mut held = Vec::new();
        let seen = frames_seen(&broker, 3, async || {
            let (n1, l1) = connect(broker.options("n1", "1")).await.unwrap();
            let (n2, l2) = connect(broker.options("n2", "2")).await.unwrap();
            n1.publish("wm/frames/1", QoS::AtLeastOnce, false, vec![0u8; 2048])
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
            n2.publish("wm/frames/2", QoS::AtLeastOnce, false, vec![0u8; 128])
                .await
                .unwrap();
            held.push((n1, drive(l1)));
            held.push((n2, drive(l2)));
        })
        .await;
        assert_eq!(seen, vec![128], "only the normal frame arrives\n{}", broker.log());
    }

    #[tokio::test]
    async fn failed_logins_are_logged() {
        let broker = Broker::start(&Pki::new(), [1]);
        let mut wrong = broker.options("t-wrong", "1");
        wrong.set_credentials("1", "not-the-password");
        assert!(matches!(
            connect(wrong).await,
            Err(ConnectionError::ConnectionRefused(_))
        ));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            broker.log().contains("not authorised"),
            "no log line:\n{}",
            broker.log()
        );
    }
}

/// Broker-side access control from the shipped password file and ACL (threat model T3, T4).
mod broker_access {
    use std::time::Duration;

    use rumqttc::{ConnectionError, Event, Packet, QoS};

    use crate::support::{Broker, GATEWAY_USER, Pki, connect, drive};

    #[tokio::test]
    async fn anonymous_and_wrong_password_are_refused() {
        let broker = Broker::start(&Pki::new(), [1]);
        let mut anonymous = broker.options("t-anon", GATEWAY_USER);
        anonymous.set_credentials("", "");
        assert!(
            matches!(connect(anonymous).await, Err(ConnectionError::ConnectionRefused(_))),
            "anonymous accepted"
        );
        let mut wrong = broker.options("t-wrong", "1");
        wrong.set_credentials("1", "not-the-password");
        assert!(
            matches!(connect(wrong).await, Err(ConnectionError::ConnectionRefused(_))),
            "wrong password accepted"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_can_publish_only_to_its_own_frame_topic() {
        let broker = Broker::start(&Pki::new(), [1, 2]);
        let (reader, mut events) = connect(broker.options("t-reader", GATEWAY_USER)).await.unwrap();
        reader.subscribe("wm/frames/+", QoS::AtLeastOnce).await.unwrap();
        let (node1, l1) = connect(broker.options("t-n1", "1")).await.unwrap();
        let (node2, l2) = connect(broker.options("t-n2", "2")).await.unwrap();
        let (p1, p2) = (drive(l1), drive(l2));

        let mut received = Vec::new();
        let mut subscribed = false;
        let collect = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match events.poll().await.unwrap() {
                    Event::Incoming(Packet::SubAck(_)) if !subscribed => {
                        subscribed = true;
                        node2
                            .publish("wm/frames/1", QoS::AtLeastOnce, false, "spoofed")
                            .await
                            .unwrap();
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        node1
                            .publish("wm/frames/1", QoS::AtLeastOnce, false, "own")
                            .await
                            .unwrap();
                    }
                    Event::Incoming(Packet::Publish(p)) => {
                        received.push(String::from_utf8_lossy(&p.payload).into_owned());
                        if received.iter().any(|r| r == "own") {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        })
        .await;
        p1.abort();
        p2.abort();
        assert!(collect.is_ok(), "own frame never arrived");
        assert_eq!(received, vec!["own".to_owned()], "node 2 reached node 1's topic");
    }
}

mod wm_sec_16 {
    use std::time::Duration;

    use rumqttc::{Event, Packet, QoS};

    use crate::support::{Broker, GATEWAY_USER, MONITOR_USER, Pki, connect, drive};

    /// `max_queued_bytes` in the shipped `deploy/mosquitto.conf`.
    const QUEUE_CAP: usize = 16 * 1024 * 1024;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_account_can_read_neither_frames_nor_alerts() {
        let broker = Broker::start(&Pki::new(), [1, 2]);
        let (spy, mut events) = connect(broker.options("t-spy", "1")).await.unwrap();
        for filter in ["#", "wm/frames/+", "wm/frames/1", "wm/alerts/#"] {
            spy.subscribe(filter, QoS::AtLeastOnce).await.unwrap();
        }
        let (gateway, lg) = connect(broker.options("t-gw", GATEWAY_USER)).await.unwrap();
        let (reader, mut alerts) = connect(broker.options("t-reader", MONITOR_USER)).await.unwrap();
        let (node, ln) = connect(broker.options("t-n2", "2")).await.unwrap();
        let tasks = [drive(lg), drive(ln)];
        reader.subscribe("wm/alerts/#", QoS::AtLeastOnce).await.unwrap();

        let mut subscribed = 0;
        let mut leaked = Vec::new();
        let mut delivered = false;
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                tokio::select! {
                    e = events.poll() => match e.expect("spy stays connected") {
                        Event::Incoming(Packet::SubAck(_)) => {
                            subscribed += 1;
                            if subscribed == 4 {
                                node.publish("wm/frames/2", QoS::AtLeastOnce, false, "frame").await.unwrap();
                                gateway.publish("wm/alerts/hall", QoS::AtLeastOnce, false, "alert").await.unwrap();
                            }
                        }
                        Event::Incoming(Packet::Publish(p)) => leaked.push(p.topic),
                        _ => {}
                    },
                    e = alerts.poll() => {
                        delivered |= matches!(e.expect("reader stays connected"), Event::Incoming(Packet::Publish(_)));
                    }
                }
            }
        })
        .await;
        for t in tasks {
            t.abort();
        }
        assert_eq!(subscribed, 4, "every subscription was answered");
        assert!(
            delivered,
            "the alert reached its reader, so the broker was passing messages on"
        );
        assert!(leaked.is_empty(), "node 1 received {leaked:?}");
    }

    /// Queues more than the cap for an absent gateway, then counts what the broker kept.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_broker_keeps_at_most_16_mib_for_an_absent_gateway() {
        const SIZE: usize = 900;
        const SENT: usize = QUEUE_CAP / SIZE + 2_000;
        let broker = Broker::start(&Pki::new(), [1]);
        let session = || {
            let mut opts = broker.options("wm-gateway", GATEWAY_USER);
            opts.set_clean_session(false);
            opts
        };
        let (gateway, mut events) = connect(session()).await.unwrap();
        gateway.subscribe("wm/frames/+", QoS::AtLeastOnce).await.unwrap();
        while !matches!(events.poll().await.unwrap(), Event::Incoming(Packet::SubAck(_))) {}
        drop((gateway, events));

        let (node, mut acks) = connect(broker.options("t-n1", "1")).await.unwrap();
        let publisher = tokio::spawn(async move {
            for _ in 0..SENT {
                node.publish("wm/frames/1", QoS::AtLeastOnce, false, vec![0u8; SIZE])
                    .await
                    .unwrap();
            }
            node
        });
        let mut acked = 0;
        while acked < SENT {
            if let Event::Incoming(Packet::PubAck(_)) = acks.poll().await.unwrap() {
                acked += 1;
            }
        }
        publisher.await.unwrap();

        let (_gateway, mut events) = connect(session()).await.unwrap();
        let mut kept = 0;
        while let Ok(event) = tokio::time::timeout(Duration::from_secs(2), events.poll()).await {
            if let Event::Incoming(Packet::Publish(p)) = event.unwrap() {
                kept += p.payload.len();
            }
        }
        // The broker checks the cap before it adds a message, so the last one may cross it.
        assert!(kept < QUEUE_CAP + SIZE, "broker kept {kept} bytes");
        assert!(
            kept > QUEUE_CAP / 2,
            "only {kept} bytes kept: the cap was not what stopped the queue"
        );
    }
}
