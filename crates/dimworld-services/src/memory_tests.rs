use super::*;

use super::safe_id;

    #[test]
    fn plain_ids_stay_stable() {
        assert_eq!(safe_id("chat_123"), "chat_123");
        assert_eq!(safe_id("group-abc"), "group-abc");
        assert_eq!(safe_id("角色一"), "角色一");
    }

    #[test]
    fn sanitized_ids_do_not_collide() {
        let slash = safe_id("a/b");
        let space = safe_id("a b");
        let plain = safe_id("ab");
        assert_ne!(slash, space);
        assert_ne!(slash, plain);
        assert_ne!(space, plain);
        assert_ne!(slash, safe_id("a_b"));
    }

    #[test]
    fn long_and_empty_ids_remain_safe_path_components() {
        let long = safe_id(&"x".repeat(100));
        assert!(long.len() <= 81);
        assert!(!long.contains('/'));
        let empty = safe_id("");
        assert!(!empty.is_empty());
        assert_ne!(empty, ".");
        assert_ne!(empty, "..");
    }
