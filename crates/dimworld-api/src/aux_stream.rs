            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: Default::default(),
            reasoning_effort: None,
            stop: Vec::new(),
        }
    }

    #[tokio::test]
    async fn hanging_model_is_cut_off_by_total_timeout() {
        let started = Instant::now();
        let err = collect_stream(Arc::new(HangingModel), request(), Duration::from_millis(30))
            .await
            .unwrap_err();
        assert!(matches!(err, AuxStreamError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn http_upstream_that_never_sends_body_is_cut_off() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            // 读完请求头后保持连接不写响应：模拟“连上了，但没有 body/首包”。
            let _ = socket.read(&mut request).await;
            std::future::pending::<()>().await;
        });

        let model: Arc<dyn ModelPort> = Arc::new(OpenAiCompatible::with_timeout(
            format!("http://{address}/v1"),
            "test",
            Duration::from_secs(30),
        ));
        let started = Instant::now();
        let err = collect_stream(model, request(), Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(matches!(err, AuxStreamError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(2));
        server.abort();
    }
}
