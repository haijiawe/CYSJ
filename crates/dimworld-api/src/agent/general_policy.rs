//! 命令安全边界：拒绝解释器/绝对路径/环境变量展开等逃逸写法。

use super::*;

/// 命令字符串的安全边界。它不是操作系统级沙箱：子进程仍可能通过程序自身的
/// 配置或网络访问工作区外资源；这里先挡住“命令文本里直接写绝对路径 / ..
/// / 环境变量展开 / 解释器内联代码”的常见逃逸路径，所有进程工具共用。
const DENIED_COMMAND_HEADS: &[&str] = &[
    "powershell",
    "pwsh",
    "cmd",
    "wsl",
    "bash",
    "sh",
    "zsh",
    "cscript",
    "wscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "start",
    "call",
    "runas",
    "forfiles",
    "wmic",
    "msiexec",
];

pub(crate) fn validate_command(command: &str) -> Result<(), ToolError> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidArguments("command 不能为空".into()));
    }
    if trimmed.chars().count() > MAX_COMMAND_CHARS {
        return Err(ToolError::InvalidArguments(format!(
            "command 最多 {MAX_COMMAND_CHARS} 字"
        )));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(ToolError::Denied(
            "命令不能包含 NUL、换行或回车；请拆成单条命令".into(),
        ));
    }
    // 只校验首个 token 时，`echo ok & powershell ...` 这类写法会把第二条命令
    // 偷偷交给 cmd/sh 执行。这里直接拒绝复合命令与重定向/子 shell 控制符。
    if trimmed
        .chars()
        .any(|ch| matches!(ch, '&' | '|' | ';' | '<' | '>' | '^' | '(' | ')'))
    {
        return Err(ToolError::Denied(
            "命令不能包含 & | ; < > ^ ( ) 等 shell 控制符；每次只允许运行一条命令".into(),
        ));
    }

    let raw_head = trimmed.split_whitespace().next().unwrap_or_default();
    if raw_head.contains(['"', '\'']) {
        return Err(ToolError::Denied(
            "命令名不能使用引号包裹或拼接；请直接写程序名".into(),
        ));
    }
    let head = raw_head.to_ascii_lowercase();
    let file_name = head.rsplit(['\\', '/']).next().unwrap_or(head.as_str());
    let head = file_name.strip_suffix(".exe").unwrap_or(file_name);
    if DENIED_COMMAND_HEADS.contains(&head) {
        return Err(ToolError::Denied(format!(
            "命令解释器 {head} 被安全边界拒绝；请直接调用目标程序"
        )));
    }

    if dangerous_command_re().is_match(trimmed) {
        return Err(ToolError::Denied(
            "命令包含系统级危险操作，已被安全边界拒绝".into(),
        ));
    }
    if inline_interpreter_re().is_match(trimmed) {
        return Err(ToolError::Denied(
            "不允许通过解释器内联执行代码；请把脚本写入工作区后再运行".into(),
        ));
    }
    if absolute_path_re().is_match(trimmed) {
        return Err(ToolError::Denied(
            "命令不能直接引用工作区外的绝对路径".into(),
        ));
    }
    if parent_path_re().is_match(trimmed) {
        return Err(ToolError::Denied(
            "命令不能通过 .. 跳出 Agent 工作区".into(),
        ));
    }
    if expansion_re().is_match(trimmed) {
        return Err(ToolError::Denied(
            "命令不能使用环境变量、反引号或 $() 展开；请直接使用工作区内相对路径".into(),
        ));
    }
    if home_path_re().is_match(trimmed) {
        return Err(ToolError::Denied("命令不能使用 ~ 家目录路径".into()));
    }
    Ok(())
}

pub(super) fn dangerous_command_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|[\s;&|])(?:format|diskpart|bcdedit|shutdown|restart-computer|stop-computer|reg(?:\.exe)?\s+(?:add|delete|import|load|restore|save)|net\s+user|sc(?:\.exe)?\s+(?:create|delete|config)|takeown|icacls)(?:\s|$)",
        )
        .expect("危险命令正则")
    })
}

pub(super) fn inline_interpreter_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|[\s;&|])(?:python[0-9.]*|py|node|perl|ruby|php)\s+(?:-c|-e|-r|--command|--eval)\b|(?:^|[\s;&|])(?:powershell|pwsh)(?:\.exe)?\s+(?:-e|-c|-enc|-encodedcommand|-command)\b",
        )
        .expect("解释器内联正则")
    })
}

pub(super) fn absolute_path_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:^|[\s"'=])(?:[a-z]:[\\/]|\\\\|/(?:home|tmp|etc|var|usr|mnt|opt|root|proc|dev|sys|bin|sbin|lib|lib64|boot|srv|media|run)(?:[\\/]|$))"#,
        )
        .expect("绝对路径正则")
    })
}

pub(super) fn parent_path_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?:^|[\s\\/])\.\.(?:[\\/]|\s|$)").expect("父目录路径正则"))
}

pub(super) fn expansion_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r#"%[A-Za-z_][A-Za-z0-9_]*%|\$\{?[A-Za-z_][A-Za-z0-9_]|\$\(|`"#)
            .expect("展开表达式正则")
    })
}

pub(super) fn home_path_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?:^|\s)~[\\/]?(?:\s|$)").expect("家目录正则"))
}
