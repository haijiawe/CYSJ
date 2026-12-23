//! Token 配额检查、跨进程预扣账本与用量记账。

use super::*;

/// 生成前检查按 UTC 天累计的 token 配额。已用量、其他进程的预扣和本进程
/// 在途请求一起算，避免两个服务实例同时看到“还有余量”后一起穿透限额。
pub(crate) async fn enforce_token_quota(state: &Arc<ApiState>) -> Result<(), ApiError> {
    let Some(limit) = state.limits.daily_token_limit else {
        return Ok(());
    };
    let day = current_day_index();
    // 账本读写是同步文件锁，放到阻塞线程池，避免占住 async worker。
    state
        .blocking(move |state| {
            with_quota_ledger(state, |ledger| {
                let used = state
                    .engine
                    .store
                    .usage_summary(day)
                    .map_err(ApiError::from_store)?
                    .total_tokens;
                let reserved = ledger
                    .holds
                    .values()
                    .fold(0u64, |sum, hold| sum.saturating_add(hold.tokens));
                let committed = used.saturating_add(reserved);
                if committed >= limit {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        format!("今日 token 配额已用完：{committed}/{limit}（已含在途预扣）"),
                    ));
                }
                Ok(())
            })
        })
        .await
}

/// 跨进程预扣凭据持久化在 `usage/quota-reservations.json`，用
/// `locks/quota.lock` 串行化读写。预扣记录带 20 分钟租期：正常结算会立即
/// 删除，进程崩溃时最多占用 20 分钟，不会永久吃掉额度。
const QUOTA_HOLD_TTL_MS: u64 = 20 * 60 * 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaHold {
    tokens: u64,
    expires_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaLedger {
    day_index: u64,
    holds: BTreeMap<String, QuotaHold>,
}

impl Default for QuotaLedger {
    fn default() -> Self {
        Self {
            day_index: current_day_index(),
            holds: BTreeMap::new(),
        }
    }
}

fn quota_lock_path(state: &ApiState) -> PathBuf {
    state.engine.store.locks_dir().join("quota.lock")
}

fn quota_ledger_path(state: &ApiState) -> PathBuf {
    state
        .engine
        .store
        .usage_dir()
        .join("quota-reservations.json")
}

fn write_quota_ledger(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// 在 OS 文件锁内读改写配额账本。锁只覆盖很短的 JSON 读写，不覆盖生成。
fn with_quota_ledger<R>(
    state: &ApiState,
    f: impl FnOnce(&mut QuotaLedger) -> Result<R, ApiError>,
) -> Result<R, ApiError> {
    let usage_dir = state.engine.store.usage_dir();
    std::fs::create_dir_all(&usage_dir)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let lock_path = quota_lock_path(state);
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    lock.lock()
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    let path = quota_ledger_path(state);
    let mut ledger = if path.exists() {
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => QuotaLedger::default(),
        }
    } else {
        QuotaLedger::default()
    };
    let day = current_day_index();
    if ledger.day_index != day {
        ledger = QuotaLedger {
            day_index: day,
            holds: BTreeMap::new(),
        };
    }
    let now = current_time_ms();
    ledger.holds.retain(|_, hold| hold.expires_at_ms > now);

    let result = f(&mut ledger);
    if result.is_ok() {
        let bytes = serde_json::to_vec(&ledger)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
        if let Err(err) = write_quota_ledger(&path, &bytes) {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("写入配额账本失败: {err}"),
            ));
        }
    }
    result
}

fn release_quota_hold(state: &ApiState, id: &str) {
    let result = with_quota_ledger(state, |ledger| {
        ledger.holds.remove(id);
        Ok::<(), ApiError>(())
    });
    if let Err(err) = result {
        tracing::warn!(error = %err.message, hold = id, "释放 token 预扣失败");
    }
}

/// 运行期配额凭据：请求前按估算值预扣，结束后用实际 token 记账并释放差额。
pub(crate) struct QuotaReservation {
    state: Arc<ApiState>,
    actual: Mutex<Option<u64>>,
    hold_id: Mutex<Option<String>>,
}

impl Drop for QuotaReservation {
    fn drop(&mut self) {
        self.release_blocking();
    }
}

impl QuotaReservation {
    /// 只释放预扣，不写用量。调用方已经自己记账时用这个（例如单聊/群聊）。
    pub async fn settle(&self) {
        self.release_async().await;
    }

    /// 释放预扣，并把本次实际 token 记为 `agent` 用量。
    pub async fn settle_agent(&self) {
        let actual = self
            .actual
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(tokens) = actual.filter(|tokens| *tokens > 0) {
            record_generation_usage_tokens(&self.state.engine, "agent", "", "", tokens, 0, 0).await;
        }
        self.release_async().await;
    }

    /// 显式结算走这里：文件锁读写放到阻塞线程池。
    async fn release_async(&self) {
        let id = self
            .hold_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let Some(id) = id else {
            return;
        };
        let state = Arc::clone(&self.state);
        let hold_id = id.clone();
        let result = state
            .blocking(move |state| {
                with_quota_ledger(state, |ledger| {
                    ledger.holds.remove(&hold_id);
                    Ok::<(), ApiError>(())
                })
            })
            .await;
        if let Err(err) = result {
            tracing::warn!(error = %err.message, hold = id, "释放 token 预扣失败");
        }
    }

    /// Drop 不能 await，只能同步兜底；正常结算路径都应先走 `release_async`。
    fn release_blocking(&self) {
        let id = self
            .hold_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(id) = id {
            release_quota_hold(&self.state, &id);
        }
    }

    pub fn record_actual(&self, tokens: u64) {
        *self
            .actual
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(tokens);
    }
}

pub(crate) async fn reserve_token_quota_for(
    state: &Arc<ApiState>,
    estimated: u64,
) -> Result<QuotaReservation, ApiError> {
    let reservation = QuotaReservation {
        state: Arc::clone(state),
        actual: Mutex::new(None),
        hold_id: Mutex::new(None),
    };
    let Some(limit) = state.limits.daily_token_limit else {
        return Ok(reservation);
    };
    let day = current_day_index();
    let estimate = estimated.max(1);
    let id = uuid::Uuid::new_v4().to_string();
    let hold_id_for_ledger = id.clone();
    // 账本用同步文件锁；放到阻塞线程池，避免高并发预扣把 tokio worker 占住。
    state
        .blocking(move |state| {
            with_quota_ledger(state, |ledger| {
                let used = state
                    .engine
                    .store
                    .usage_summary(day)
                    .map_err(ApiError::from_store)?
                    .total_tokens;
                let active = ledger
                    .holds
                    .values()
                    .fold(0u64, |sum, hold| sum.saturating_add(hold.tokens));
                let Some(committed) = used
                    .checked_add(active)
                    .and_then(|value| value.checked_add(estimate))
                else {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        "token 配额预扣溢出",
                    ));
                };
                if committed > limit {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        format!(
                            "今日 token 配额不足：已用 {used}，在途 {active}，本次预估 {estimate}，上限 {limit}"
                        ),
                    ));
                }
                ledger.holds.insert(
                    hold_id_for_ledger,
                    QuotaHold {
                        tokens: estimate,
                        expires_at_ms: current_time_ms().saturating_add(QUOTA_HOLD_TTL_MS),
                    },
                );
                Ok(())
            })
        })
        .await?;
    *reservation
        .hold_id
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id);
    Ok(reservation)
}

/// 后台写回会话抢生成租约：短时间内重试，避免和其它后台写回的毫秒级临界区
/// （场景更新、摘要、心智复盘、记忆抽取）撞车时就直接放弃；如果租约被前台
/// 长生成持有，重试窗口过后仍然返回 None（调用方按“会话正在生成”跳过）。
pub(crate) async fn acquire_generation_lease(
    state: &Arc<ApiState>,
    kind: &'static str,
    owner: &str,
    chat_id: &str,
    max_wait: std::time::Duration,
) -> Option<dimworld_store::ChatGenerationLease> {
    let deadline = std::time::Instant::now() + max_wait;
    loop {
        let owner = owner.to_string();
        let chat = chat_id.to_string();
        let lease = state
            .blocking(move |state| {
                state
                    .engine
                    .store
                    .try_lock_generation(kind, &owner, &chat)
                    .map_err(ApiError::from_store)
            })
            .await;
        match lease {
            Ok(Some(lease)) => return Some(lease),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            }
            Err(err) => {
                tracing::warn!(error = %err.message(), chat = chat_id, "后台任务抢会话租约失败");
                return None;
            }
        }
    }
}

/// 新版调用方按 token 数记账；旧账本没有 cached 列，这里忽略缓存命中数。
pub(crate) async fn record_generation_usage_tokens(
    engine: &Engine,
    kind: &str,
    character: &str,
    chat: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
) {
    record_generation_usage_tokens_for(
        engine,
        &engine.config.model,
        kind,
        character,
        chat,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_generation_usage_tokens_for(
    engine: &Engine,
    model: &str,
    kind: &str,
    character: &str,
    chat: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    _cached_tokens: u64,
) {
    let record = UsageRecord {
        day_index: current_day_index(),
        kind: kind.into(),
        model: model.into(),
        character: character.into(),
        chat: chat.into(),
        prompt_tokens,
        completion_tokens,
        ..Default::default()
    };
    if let Err(err) = engine.store.append_usage(&record) {
        tracing::warn!(error = %err, kind, character, chat, "写入 token 用量账本失败");
    }
}
