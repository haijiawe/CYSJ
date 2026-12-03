# 宏的本地时间：实现与实证

`{{time}}` / `{{date}}` / `{{weekday}}` 这类宏是给人看的，所以取的是**运行机器的本地时区**，不是 UTC。实现只有两支持支路：

| 平台 | 取时间方式 | 时区来源 |
|---|---|---|
| Windows | `GetLocalTime`（kernel32） | 系统区域设置 |
| Unix | `localtime_r`（libc） | `TZ` 环境变量，未设时用 `/etc/localtime` |
| 其它 | `SystemTime` + 自算日历 | 固定 UTC |

代码在 `crates/troupe-core/src/lib.rs` 的 `macro_time_now()`。Unix 支路不自己算时区偏移，也不读 `zoneinfo`——只是把「秒数 → 本地年月日时分」这件事交给 libc，避免在一个宏上引入时区数据库。

## 为什么需要实证

Windows 的 `GetLocalTime` 语义没有歧义。Unix 这边容易犯两个错：

1. 用 `gmtime_r` 而不是 `localtime_r`，结果永远是 UTC；
2. 以为「容器里就是 UTC」，于是不做本地化。

所以除了代码审查，还在真 Linux 上跑了一次。

## 实证（2026-11-29，Ubuntu 22.04 / glibc 2.35）

没有用 Rust 交叉编译——`ring` 需要 `x86_64-linux-gnu-gcc`，在这个 Windows 机器上装不全。改成直接用 C 调同一个 libc 函数，验证的是同一件事：`localtime_r` 会不会按 `TZ` 走。

```c
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

int main(void) {
    time_t t = 1795953180;           /* 2026-11-29T11:53:00Z 附近 */
    struct tm lt;
    char buf[64];
    localtime_r(&t, &lt);
    strftime(buf, sizeof buf, "%Y-%m-%d %H:%M %Z(%z)", &lt);
    printf("TZ=%-20s -> %s\n", getenv("TZ") ? getenv("TZ") : "(unset)", buf);
    return 0;
}
```

`gcc -O1 -o probe probe.c`，然后：

| `TZ` | 输出 | 判定 |
|---|---|---|
| `Asia/Shanghai` | `2026-11-29 19:53 CST(+0800)` | 正确（UTC+8） |
| `America/New_York` | `2026-11-29 06:53 EST(-0500)` | 正确（UTC−5） |
| `Europe/Berlin` | `2026-11-29 12:53 CET(+0100)` | 正确（UTC+1） |
| `UTC0`（POSIX 格式，不读文件） | `2026-11-29 11:53 UTC(+0000)` | 正确 |
| `UTC` | `2026-11-29 19:53 CST(+0800)` | **错**，原因见下 |

`UTC` 那一行不是实现的问题：这台机器的 `/usr/share/zoneinfo/Etc/UTC` 是 561 字节，和 `Asia/Shanghai` 一样大，`zdump -v Etc/UTC` 显示它的 LMT 是 `gmtoff=29143`（+8:05:43，上海地方时）。也就是说镜像里的 UTC 时区文件被换成了上海数据。同一台机器上 `TZ=America/New_York` 和 `TZ=Europe/Berlin` 都正确，`TZ=UTC0` 也正确，足以证明 `localtime_r` 是按 `TZ` 走的。

## 两个已知边界

- **进程内改 `TZ` 不会自动生效。** glibc 在第一次 `localtime_r` 时 `tzset`，之后不再重新读环境变量。本项目启动后不再改 `TZ`，所以不影响；如果以后要做「用户切换时区」，得显式调 `tzset`（libc 已随 `localtime_r` 引入）。
- **镜像的 `zoneinfo` 可能被改。** 如上。要排查「时间差 8 小时」，先 `zdump -v /usr/share/zoneinfo/Etc/UTC | head` 看一眼时区文件本身对不对。

## 怎么复核

```bash
# Linux
for tz in Asia/Shanghai America/New_York UTC0; do TZ=$tz ./probe; done
# Windows（PowerShell）
Get-Date -Format "yyyy-MM-dd HH:mm dddd"
```

两条命令的结果应该和同机的 `date` / `Get-Date` 一致。
