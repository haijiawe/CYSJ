        use super::{environment_block, push_quoted, resolve_program};
        use std::collections::BTreeMap;

        #[test]
        fn quotes_arguments_like_create_process() {
            let mut output = String::new();
            push_quoted(&mut output, "plain");
            output.push(' ');
            push_quoted(&mut output, "two words");
            output.push(' ');
            push_quoted(&mut output, r#"a"b"#);
            output.push(' ');
            push_quoted(&mut output, r#"C:\path with space\"#);
            assert_eq!(output, r#"plain "two words" "a\"b" "C:\path with space\\""#);
        }

        #[test]
        fn environment_block_is_utf16_and_sorted() {
            let mut environment = BTreeMap::new();
            environment.insert("B".into(), "2".into());
            environment.insert("A".into(), "1".into());
            let block = environment_block(true, &environment)
                .expect("环境块")
                .expect("非空环境块");
            let text: Vec<u16> = "A=1\0B=2\0\0".encode_utf16().collect();
            assert_eq!(block, text);
        }

        #[test]
        fn resolves_cmd_from_path() {
            let program = resolve_program("cmd", None).expect("cmd 应在 PATH 中");
            assert!(program.is_file());
        }
