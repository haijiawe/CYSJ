// 从 lib.rs 拆出：SillyTavern 宏展开（变量、if 块、骰子）。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) fn apply_macros(text: &str, char_name: &str, user_name: &str) -> String {
    // 角色卡来自 PNG，Windows 下可能是 CRLF；进提示词前统一成 LF。
    // 不统一会在逐字对比时每个换行多一个 `\r`，还会影响 token 估算。
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .replace("{{char}}", char_name)
        .replace("<BOT>", char_name)
        .replace("{{user}}", user_name)
        .replace("<USER>", user_name)
}

pub(crate) struct MacroContext<'a> {
    pub(crate) char_name: &'a str,
    pub(crate) user_name: &'a str,
    pub(crate) persona_description: &'a str,
    pub(crate) character: &'a CharacterCard,
    pub(crate) chat: &'a [ChatMessage],
    pub(crate) preset: &'a GenerationPreset,
    pub(crate) settings: &'a PromptSettings,
    pub(crate) user_input: &'a str,
    pub(crate) memory_summary: Option<&'a str>,
    pub(crate) world_before: &'a [String],
    pub(crate) world_after: &'a [String],
    pub(crate) anchor_before: &'a str,
    pub(crate) anchor_after: &'a str,
    pub(crate) mes_examples: &'a str,
    pub(crate) variables: Rc<RefCell<VariableStore>>,
}

pub(crate) fn macro_random_u64(label: &str) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut hash = 0xcbf29ce484222325u64;
    for byte in label.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    splitmix64(hash ^ nanos ^ (label.len() as u64).wrapping_mul(0x9e3779b97f4a7c15))
}

pub(crate) fn macro_value(inner: &str, ctx: &MacroContext<'_>) -> Option<String> {
    let inner = inner.trim();
    if inner.is_empty() {
        return Some(String::new());
    }
    if inner.starts_with("//") || inner.trim_start().starts_with("comment") {
        return Some(String::new());
    }
    let mut split = inner.splitn(2, ':');
    let name = split.next().unwrap_or("").trim().to_ascii_lowercase();
    let rest = split.next().unwrap_or("").trim();
    // `{{random::A::B}}` 在第一个冒号处切开后会剩下 `:A::B`，先去掉分隔符
    // 留下的前导冒号，再按 `::` 拆参数。
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let args: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else if rest.contains("::") {
        rest.split("::").collect()
    } else {
        vec![rest]
    };
    let value = match name.as_str() {
        "char" => ctx.char_name.to_string(),
        "user" => ctx.user_name.to_string(),
        "persona" => ctx.persona_description.to_string(),
        "description" | "chardescription" => ctx.character.description.clone(),
        "personality" | "charpersonality" => ctx.character.personality.clone(),
        "scenario" | "charscenario" => ctx.character.scenario.clone(),
        "chardepthprompt" => ctx
            .character
            .depth_prompt
            .as_ref()
            .map(|prompt| prompt.prompt.clone())
            .unwrap_or_default(),
        "charcreatornotes" => ctx.character.creator_notes.clone(),
        "charfirstmessage" => ctx.character.first_mes.clone(),
        "charversion" => ctx.character.character_version.clone(),
        "mesexamples" | "mes_examples" => ctx.character.mes_example.clone(),
        "mesexamplesraw" => ctx.mes_examples.to_string(),
        "wibefore" => ctx.world_before.join("\n"),
        "wiafter" => ctx.world_after.join("\n"),
        "anchorbefore" => ctx.anchor_before.to_string(),
        "anchorafter" => ctx.anchor_after.to_string(),
        "trim" => String::new(),
        "reverse" => args.to_vec().join("::").chars().rev().collect(),
        "group" => ctx.settings.group_name.clone(),
        "groupnotmuted" => ctx.settings.group_not_muted.join(", "),
        "notchar" => ctx.settings.not_char.join(", "),
        "model" => ctx.settings.model.clone(),
        "isMobile" | "ismobile" => "false".into(),
        "lastgenerationtype" => {
            let kind = ctx.settings.generation_type.trim();
            if kind.is_empty() {
                "normal".into()
            } else {
                kind.to_string()
            }
        }
        "hasextension" => "false".into(),
        "firstdisplayedmessageid" | "firstincludedmessageid" => "0".into(),
        "original" => String::new(),
        // 距最近一次用户发言多久；由 core 按 send_date 算好传进来。
        "idleduration" | "idle_duration" => ctx.settings.idle_duration.clone(),
        "timediff" => String::new(),
        "datetimeformat" | "datetimeformatdescription" => ctx.settings.now.isodate.clone(),
        // 变量宏：add/get/set/inc/dec/delete/has 及 key 版本。
        "getvar" => variable_get(rest, false, ctx),
        "getglobalvar" => variable_get(rest, true, ctx),
        "getvarkey" => variable_get_key(rest, false, ctx),
        "getglobalvarkey" => variable_get_key(rest, true, ctx),
        "setvar" => variable_set(rest, false, ctx),
        "setglobalvar" => variable_set(rest, true, ctx),
        "setvarkey" => variable_set_key(rest, false, ctx),
        "setglobalvarkey" => variable_set_key(rest, true, ctx),
        "addvar" => variable_add(rest, false, ctx),
        "addglobalvar" => variable_add(rest, true, ctx),
        "incvar" => variable_inc(rest, 1, false, ctx),
        "incglobalvar" => variable_inc(rest, 1, true, ctx),
        "decvar" => variable_inc(rest, -1, false, ctx),
        "decglobalvar" => variable_inc(rest, -1, true, ctx),
        "deletevar" => {
            ctx.variables.borrow_mut().delete_local(rest.trim());
            String::new()
        }
        "deleteglobalvar" | "delglobalvar" => {
            ctx.variables.borrow_mut().delete_global(rest.trim());
            String::new()
        }
        "hasvar" => ctx
            .variables
            .borrow()
            .local(rest.trim())
            .is_some()
            .to_string(),
        "hasglobalvar" => ctx
            .variables
            .borrow()
            .global(rest.trim())
            .is_some()
            .to_string(),
        "charprompt" => ctx
            .character
            .effective_system_prompt(&ctx.preset.system_prompt),
        "system" => ctx
            .character
            .effective_system_prompt(&ctx.preset.system_prompt),
        "charinstruction" => ctx
            .character
            .effective_post_history_instructions(&ctx.preset.post_history_instructions),
        "input" => ctx.user_input.to_string(),
        "lastmessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty())
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastusermessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| {
                m.is_user && !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty()
            })
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastcharmessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| {
                !m.is_user && !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty()
            })
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastmessageid" => ctx.chat.len().saturating_sub(1).to_string(),
        "lastswipeid" => ctx
            .chat
            .last()
            .map(|m| m.swipes.len().max(1).to_string())
            .unwrap_or_default(),
        "currentswipeid" => ctx
            .chat
            .last()
            .map(|m| (m.swipe_id + 1).to_string())
            .unwrap_or_default(),
        "allchatrange" => {
            if ctx.chat.is_empty() {
                String::new()
            } else {
                format!("0-{}", ctx.chat.len() - 1)
            }
        }
        "maxprompt" | "maxprompttokens" => ctx.settings.max_context.to_string(),
        "maxcontext" | "maxcontexttokens" => ctx.settings.max_context.to_string(),
        "maxresponse" | "maxresponsetokens" => ctx.preset.max_tokens.max(0).to_string(),
        "memory" => ctx.memory_summary.unwrap_or("").to_string(),
        "time" => ctx.settings.now.time.clone(),
        "date" => ctx.settings.now.date.clone(),
        "weekday" => ctx.settings.now.weekday.clone(),
        "isotime" => ctx.settings.now.isotime.clone(),
        "isodate" => ctx.settings.now.isodate.clone(),
        "newline" => "\n".into(),
        "space" => " ".into(),
        "noop" => String::new(),
        "roll" => macro_roll(rest, ctx),
        "random" | "pick" => {
            let choices: Vec<&str> = args
                .iter()
                .flat_map(|part| part.split(','))
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if choices.is_empty() {
                String::new()
            } else {
                let seed = macro_random_u64(&format!("{}:{}", inner, ctx.user_input));
                choices[(seed as usize) % choices.len()].to_string()
            }
        }
        "if" => {
            let condition = args.first().copied().unwrap_or("").trim();
            let then_value = args.get(1).copied().unwrap_or("");
            let else_value = args.get(2).copied().unwrap_or("");
            let truthy = !condition.is_empty()
                && !matches!(
                    condition.to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off" | "null"
                );
            if truthy {
                then_value.to_string()
            } else {
                else_value.to_string()
            }
        }
        _ => return None,
    };
    Some(value)
}

pub(crate) fn macro_value_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

pub(crate) fn variable_get(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let name = rest.trim();
    let store = ctx.variables.borrow();
    let value = if global {
        store.global(name)
    } else {
        store.local(name)
    };
    value.map(macro_value_text).unwrap_or_default()
}

pub(crate) fn variable_get_key(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let key = split.next().unwrap_or("").trim();
    let store = ctx.variables.borrow();
    let value = if global {
        store.global_key(name, key)
    } else {
        store.local_key(name, key)
    };
    value.unwrap_or_default()
}

pub(crate) fn variable_set(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    let parsed = serde_json::from_str::<serde_json::Value>(value)
        .ok()
        .filter(|value| !value.is_null())
        .unwrap_or_else(|| serde_json::Value::String(value.to_string()));
    let text = macro_value_text(&parsed);
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.set_global(name, parsed);
    } else {
        store.set_local(name, parsed);
    }
    text
}

pub(crate) fn variable_set_key(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(3, "::");
    let name = split.next().unwrap_or("").trim();
    let key = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() || key.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.set_global_key(name, key, value);
    } else {
        store.set_local_key(name, key, value);
    }
    value.to_string()
}

pub(crate) fn variable_add(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.add_global(name, value)
    } else {
        store.add_local(name, value)
    }
}

pub(crate) fn variable_inc(rest: &str, delta: i64, global: bool, ctx: &MacroContext<'_>) -> String {
    let name = rest.trim();
    if name.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.inc_global(name, delta)
    } else {
        store.inc_local(name, delta)
    }
}

/// 展开常用宏。未知宏原样保留，避免吞掉卡作者写错的占位符。
pub(crate) fn expand_macros(text: &str, ctx: &MacroContext<'_>) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let with_blocks = expand_if_blocks(&normalized, ctx);
    expand_macro_tokens(&with_blocks, ctx, 3)
}

pub(crate) fn macro_tag_at(text: &str, start: usize) -> Option<(usize, &str)> {
    if !text.get(start..).is_some_and(|tail| tail.starts_with("{{")) {
        return None;
    }
    let end = start + 2 + text[start + 2..].find("}}")?;
    Some((end, &text[start + 2..end]))
}

pub(crate) fn strip_macro_name<'a>(inner: &'a str, name: &str) -> Option<&'a str> {
    let trimmed = inner.trim();
    if trimmed.len() >= name.len()
        && trimmed
            .get(..name.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(name))
    {
        Some(&trimmed[name.len()..])
    } else {
        None
    }
}

pub(crate) fn if_block_condition(inner: &str) -> Option<&str> {
    let rest = strip_macro_name(inner, "if")?;
    if rest.trim_start().starts_with(':') {
        return None;
    }
    Some(rest.trim())
}

pub(crate) fn is_if_close(inner: &str) -> bool {
    let trimmed = inner.trim();
    trimmed.len() == 3
        && trimmed
            .get(1..)
            .is_some_and(|name| name.eq_ignore_ascii_case("if"))
        && trimmed.starts_with('/')
}

pub(crate) fn is_else_tag(inner: &str) -> bool {
    inner.trim().eq_ignore_ascii_case("else")
}

pub(crate) struct IfBlock<'a> {
    pub(crate) then_branch: &'a str,
    pub(crate) else_branch: Option<&'a str>,
    pub(crate) next: usize,
}

/// 从开标签之后扫描配对的 `{{/if}}`，并记录同层的 `{{else}}`。
pub(crate) fn find_if_block(text: &str, open_end: usize) -> Option<IfBlock<'_>> {
    let mut depth = 1usize;
    let mut cursor = open_end;
    let mut else_range: Option<(usize, usize)> = None;
    while let Some(rel) = text[cursor..].find("{{") {
        let start = cursor + rel;
        let (end, inner) = macro_tag_at(text, start)?;
        if let Some(rest) = strip_macro_name(inner, "if") {
            if !rest.trim_start().starts_with(':') {
                depth += 1;
            }
        } else if is_if_close(inner) {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                let (then_end, else_branch) = match else_range {
                    Some((else_start, else_end)) => (else_start, Some(&text[else_end..start])),
                    None => (start, None),
                };
                return Some(IfBlock {
                    then_branch: &text[open_end..then_end],
                    else_branch,
                    next: end + 2,
                });
            }
        } else if is_else_tag(inner) && depth == 1 && else_range.is_none() {
            else_range = Some((start, end + 2));
        }
        cursor = end + 2;
    }
    None
}

pub(crate) fn macro_condition(raw: &str, ctx: &MacroContext<'_>) -> bool {
    let mut condition = raw.trim();
    let mut inverted = false;
    if let Some(rest) = condition.strip_prefix('!') {
        inverted = true;
        condition = rest.trim();
    }
    let mut resolved = expand_macro_tokens(condition, ctx, 3);
    resolved = resolved.trim().to_string();
    if !condition.contains(' ')
        && !condition.contains("{{")
        && let Some(value) = macro_value(condition, ctx)
    {
        resolved = value;
    }
    let falsy = resolved.trim().is_empty()
        || matches!(
            resolved.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no" | "null" | "disabled"
        );
    if inverted { falsy } else { !falsy }
}

/// 只删除配对的 `{{if}}...{{else}}...{{/if}}` 块，其他宏留给后面的通用展开。
pub(crate) fn expand_if_blocks(text: &str, ctx: &MacroContext<'_>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("{{") {
        let start = cursor + rel;
        let Some((end, inner)) = macro_tag_at(text, start) else {
            break;
        };
        out.push_str(&text[cursor..start]);
        if let Some(condition) = if_block_condition(inner)
            && let Some(block) = find_if_block(text, end + 2)
        {
            let chosen = if macro_condition(condition, ctx) {
                block.then_branch
            } else {
                block.else_branch.unwrap_or("")
            };
            out.push_str(&expand_if_blocks(chosen, ctx));
            cursor = block.next;
            continue;
        }
        out.push_str(&text[start..end + 2]);
        cursor = end + 2;
    }
    out.push_str(&text[cursor..]);
    out
}

pub(crate) fn expand_macro_tokens(text: &str, ctx: &MacroContext<'_>, rounds: usize) -> String {
    let mut out = text.replace("\r\n", "\n").replace('\r', "\n");
    for _ in 0..rounds {
        let mut changed = false;
        let mut result = String::with_capacity(out.len());
        let mut cursor = 0usize;
        while let Some(start) = out[cursor..].find("{{") {
            let start = cursor + start;
            result.push_str(&out[cursor..start]);
            let Some(end) = out[start + 2..].find("}}") else {
                result.push_str(&out[start..]);
                cursor = out.len();
                break;
            };
            let end = start + 2 + end;
            let inner = &out[start + 2..end];
            if let Some(value) = macro_value(inner, ctx) {
                result.push_str(&value);
                changed = true;
            } else {
                result.push_str(&out[start..end + 2]);
            }
            cursor = end + 2;
        }
        result.push_str(&out[cursor..]);
        out = result
            .replace("<BOT>", ctx.char_name)
            .replace("<USER>", ctx.user_name);
        if !changed {
            break;
        }
    }
    out
}

pub(crate) fn wrap_context_template(
    template: &str,
    name: &str,
    role: &str,
    message: &str,
) -> String {
    template
        .replace("{{name}}", name)
        .replace("{{role}}", role)
        .replace("{{message}}", message)
}

pub(crate) fn macro_roll(arg: &str, ctx: &MacroContext<'_>) -> String {
    let spec = arg.trim();
    if spec.is_empty() {
        return String::new();
    }
    let (count, sides) = if let Some((a, b)) = spec.split_once('d') {
        (
            a.trim().parse::<u64>().unwrap_or(1).clamp(1, 100),
            b.trim().parse::<u64>().unwrap_or(6).clamp(1, 1000),
        )
    } else if let Some((a, b)) = spec.split_once('w') {
        (
            a.trim().parse::<u64>().unwrap_or(1).clamp(1, 100),
            b.trim().parse::<u64>().unwrap_or(6).clamp(1, 1000),
        )
    } else {
        (1, spec.parse::<u64>().unwrap_or(6).clamp(1, 1000))
    };
    let mut total = 0u64;
    let mut rolls = Vec::new();
    let seed = macro_random_u64(&format!("{}:{}:{}", ctx.user_input, ctx.chat.len(), spec));
    for index in 0..count {
        let value = splitmix64(seed ^ index.wrapping_mul(0x9e3779b97f4a7c15)) % sides + 1;
        total += value;
        rolls.push(value.to_string());
    }
    if count == 1 {
        total.to_string()
    } else {
        format!("{} ({})", total, rolls.join(" + "))
    }
}
