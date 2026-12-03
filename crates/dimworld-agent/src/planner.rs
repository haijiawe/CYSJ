            .decide(&request())
            .await
            .expect("原生完成决策失败");
        match output.decision {
            AgentDecision::Finish { answer, .. } => assert_eq!(answer, "直接回答"),
            _ => panic!("应产生完成决策"),
        }
    }

    #[tokio::test]
    async fn native_planner_rejects_malformed_arguments() {
        let model = Arc::new(NativeModel {
            deltas: vec![ChatDelta::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_1".into()),
                name: Some("echo".into()),
                arguments: Some("{not-json".into()),
            })],
        });
        let error = NativeToolPlanner::new(model, "test")
            .decide(&request())
            .await
            .expect_err("畸形参数应被拒绝");
        assert!(error.to_string().contains("不是合法 JSON"));
    }
}
