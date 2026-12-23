use super::*;

use super::*;

    #[test]
    fn stream_event_shape_is_stable() {
        let value = serde_json::to_value(StreamEvent::Delta { text: "hi".into() }).unwrap();
        assert_eq!(value["type"], "delta");
        assert_eq!(value["text"], "hi");
    }

    #[test]
    fn write_responses_keep_their_keys() {
        assert_eq!(
            serde_json::to_string(&OkResponse::default()).unwrap(),
            r#"{"ok":true}"#
        );
        let value = serde_json::to_value(ChatWriteResponse {
            ok: true,
            messages: 3,
        })
        .unwrap();
        assert_eq!(value["messages"], 3);
        assert_eq!(value["ok"], true);
    }
