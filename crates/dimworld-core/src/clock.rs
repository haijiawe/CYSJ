//! 时间、星期、时间戳解析与相对时间文案。

use crate::*;
#[cfg(windows)]
#[repr(C)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(windows)]
// SAFETY: 声明与 kernel32 导出的 GetLocalTime 签名一致（单个输出指针、system 调用约定），
// 只在这里使用，调用点保证指针指向可写的 SYSTEMTIME。
unsafe extern "system" {
    fn GetLocalTime(time: *mut WinSystemTime);
}

/// 宏使用的时间快照。Windows 走 `GetLocalTime`，Unix 走 `localtime_r`，
/// 都是本地时区——宏是给人看的，「现在是下午三点」指玩家本地三点。
/// 只认这两种平台：其它平台回退 UTC，不为了一个宏引入时区数据库。
///
/// Unix 分支在 Ubuntu 22.04 / glibc 2.35 上实测过（2026-11-29）：
/// `TZ=America/New_York` 得 EST(-0500)、`TZ=Europe/Berlin` 得 CET(+0100)、
/// `TZ=UTC0` 得 UTC，说明它确实按 `TZ` 走而不是恒定 UTC。注意两点：
/// 一是 glibc 只在 `tzset` 之后读一次 `TZ`，进程内改环境变量不会自动生效
/// （本项目启动后不改，够用）；二是如果镜像的 `zoneinfo/Etc/UTC` 被换成
/// 别的地区数据，`TZ=UTC` 会显示错的偏移——那是镜像问题，不是实现问题。
pub fn macro_time_now() -> MacroTime {
    #[cfg(windows)]
    {
        let mut raw = WinSystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        // SAFETY: raw 是本栈帧里已初始化的 WinSystemTime，GetLocalTime 只写入不读取，
        // 指针在整个调用期间有效。
        unsafe { GetLocalTime(&mut raw) };
        let weekday = WEEKDAYS
            .get(raw.day_of_week as usize)
            .copied()
            .unwrap_or("Sunday");
        MacroTime {
            time: format!("{:02}:{:02}", raw.hour, raw.minute),
            date: format!("{:04}-{:02}-{:02}", raw.year, raw.month, raw.day),
            weekday: weekday.into(),
            isotime: format!("{:02}:{:02}", raw.hour, raw.minute),
            isodate: format!("{:04}-{:02}-{:02}", raw.year, raw.month, raw.day),
        }
    }
    #[cfg(all(not(windows), unix))]
    {
        let seconds = unix_now_seconds();
        let (year, month, day, hour, minute, weekday) = unix_local_parts(seconds);
        MacroTime {
            time: format!("{hour:02}:{minute:02}"),
            date: format!("{year:04}-{month:02}-{day:02}"),
            weekday: weekday.into(),
            isotime: format!("{hour:02}:{minute:02}"),
            isodate: format!("{year:04}-{month:02}-{day:02}"),
        }
    }
    #[cfg(all(not(windows), not(unix)))]
    {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = seconds.div_euclid(86_400);
        let secs = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let hour = secs / 3_600;
        let minute = (secs % 3_600) / 60;
        MacroTime {
            time: format!("{hour:02}:{minute:02}"),
            date: format!("{year:04}-{month:02}-{day:02}"),
            weekday: weekday_from_days(days).into(),
            isotime: format!("{hour:02}:{minute:02}"),
            isodate: format!("{year:04}-{month:02}-{day:02}"),
        }
    }
}

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

#[cfg(not(windows))]
fn unix_now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 1970-01-01 是周四，所以 `days % 7 == 0` 对应 Thursday。
#[cfg(not(windows))]
fn weekday_from_days(days: i64) -> &'static str {
    const ORDER: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    ORDER[(days.rem_euclid(7)) as usize]
}

/// 取本地年月日时分与星期；`localtime_r` 失败（TZ 坏、容器缺 zoneinfo）时
/// 退回 UTC，宁可差几个小时也不要让宏渲染直接崩掉。
#[cfg(all(not(windows), unix))]
fn unix_local_parts(seconds: i64) -> (i64, u32, u32, u32, u32, &'static str) {
    // SAFETY: libc::tm 是纯 POD，全零即合法初值，localtime_r 会覆写每个字段。
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let stamp: libc::time_t = seconds as libc::time_t;
    // SAFETY: stamp 与 tm 都在本栈帧，指针在调用期间有效；localtime_r 只读 stamp、
    // 只写 tm，返回 NULL 时下方已按 UTC 回退。
    let local = unsafe { libc::localtime_r(&stamp, &mut tm) };
    if local.is_null() {
        let days = seconds.div_euclid(86_400);
        let secs = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        return (
            year,
            month,
            day,
            (secs / 3_600) as u32,
            ((secs % 3_600) / 60) as u32,
            weekday_from_days(days),
        );
    }
    (
        tm.tm_year as i64 + 1900,
        tm.tm_mon as u32 + 1,
        tm.tm_mday as u32,
        tm.tm_hour as u32,
        tm.tm_min as u32,
        WEEKDAYS[(tm.tm_wday.rem_euclid(7)) as usize],
    )
}

#[cfg(not(windows))]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

/// 一条 send_date 的时间基准：带时区（Z/±HH:MM）或数字时间戳按 UTC 理解，
/// 裸写“年月日时分秒”按本地墙钟理解。两条路径各自和自己的“现在”相减，
/// 这样不用在进程里推算本地偏移。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SendStamp {
    Utc(i64),
    Local(i64),
}

/// 「每次生成重掷」用的单调计数：从 1 开始，0 保留给“固定种子”。
static ROLL_NONCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_roll_nonce() -> u64 {
    ROLL_NONCE.fetch_add(1, Ordering::Relaxed) + 1
}

/// 供 API 层复用同一套单调计数：群聊 `natural` 策略每次生成也要重掷一次。
pub fn roll_nonce() -> u64 {
    next_roll_nonce()
}

/// 距最近一次用户发言的可读时长，供 `{{idleDuration}}`。
/// 找不到“已经有人接过的用户发言”、或时间戳不可解析时返回空串——
/// 依赖这个宏的卡看到空值，比看到一个编出来的数字安全。
pub(crate) fn idle_duration_label(chat: &ChatFile) -> String {
    let Some(message) = last_answered_user_message(chat) else {
        return String::new();
    };
    let Some(stamp) = send_date_stamp(&message.send_date) else {
        return String::new();
    };
    let seconds = match stamp {
        SendStamp::Utc(seconds) => now_epoch_seconds() - seconds,
        SendStamp::Local(seconds) => local_now_seconds() - seconds,
    };
    humanize_duration(seconds)
}

/// 与既有约定一致：找最近一条“后面还有非系统消息”的用户发言，
/// 而不是最后一条消息（那一轮还没被角色接上）。
fn last_answered_user_message(chat: &ChatFile) -> Option<&ChatMessage> {
    let mut take_next = false;
    for message in chat.messages.iter().rev() {
        if message.is_system {
            continue;
        }
        if message.is_user && take_next {
            return Some(message);
        }
        take_next = true;
    }
    None
}

fn send_date_stamp(value: &serde_json::Value) -> Option<SendStamp> {
    match value {
        serde_json::Value::Number(number) => {
            let raw = number.as_f64()?;
            if !raw.is_finite() || raw <= 0.0 {
                return None;
            }
            // 本项目写毫秒时间戳；旧数据里也有秒。
            let seconds = if raw >= 1e11 {
                (raw / 1000.0) as i64
            } else {
                raw as i64
            };
            Some(SendStamp::Utc(seconds))
        }
        serde_json::Value::String(text) => parse_send_date_text(text),
        _ => None,
    }
}

pub(crate) fn parse_send_date_text(text: &str) -> Option<SendStamp> {
    let text = text.trim();
    if text.len() < 10 {
        return None;
    }
    let (year, month, day) = parse_ymd(text.get(0..10)?)?;
    let days = days_from_civil(year, month, day);
    let rest = text
        .get(10..)
        .unwrap_or("")
        .trim_start_matches(['T', 't', ' ']);
    if rest.is_empty() {
        return Some(SendStamp::Local(days * 86_400));
    }
    let hour: i64 = rest.get(0..2)?.parse().ok()?;
    let minute: i64 = rest.get(3..5)?.parse().ok()?;
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }
    let mut second = 0i64;
    let mut tail = rest.get(5..).unwrap_or("");
    if let Some(stripped) = tail.strip_prefix(':') {
        second = stripped.get(0..2)?.parse().ok()?;
        if second > 60 {
            return None;
        }
        tail = stripped.get(2..).unwrap_or("");
    }
    if let Some(stripped) = tail.strip_prefix('.') {
        let digits = stripped.chars().take_while(char::is_ascii_digit).count();
        tail = stripped.get(digits..).unwrap_or("");
    }
    let base = days * 86_400 + hour * 3_600 + minute * 60 + second;
    let tail = tail.trim();
    if tail.is_empty() {
        return Some(SendStamp::Local(base));
    }
    if tail.eq_ignore_ascii_case("z") {
        return Some(SendStamp::Utc(base));
    }
    let sign = match tail.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return None,
    };
    let offset = tail.get(1..)?;
    let (offset_hour, offset_minute) = match offset.split_once(':') {
        Some((hour, minute)) => (hour.parse::<i64>().ok()?, minute.parse::<i64>().ok()?),
        None if offset.len() == 4 => (
            offset.get(0..2)?.parse().ok()?,
            offset.get(2..4)?.parse().ok()?,
        ),
        None => return None,
    };
    Some(SendStamp::Utc(
        base - sign * (offset_hour * 3_600 + offset_minute * 60),
    ))
}

fn parse_ymd(text: &str) -> Option<(i64, u32, u32)> {
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

/// 公历日期到 1970-01-01 的天数（Howard Hinnant 算法）。
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = i64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn now_epoch_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn local_now_seconds() -> i64 {
    let now = macro_time_now();
    let Some((year, month, day)) = parse_ymd(&now.date) else {
        return now_epoch_seconds();
    };
    let seconds_of_day = now
        .time
        .split_once(':')
        .and_then(|(hour, minute)| {
            Some(hour.parse::<i64>().ok()? * 3_600 + minute.parse::<i64>().ok()? * 60)
        })
        .unwrap_or(0);
    days_from_civil(year, month, day) * 86_400 + seconds_of_day
}

pub(crate) fn humanize_duration(seconds: i64) -> String {
    if seconds < 60 {
        return "不到 1 分钟".into();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes} 分钟");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours} 小时");
    }
    format!("{} 天", hours / 24)
}
