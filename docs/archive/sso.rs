//! 内置 OIDC SSO：浏览器跳转到企业 IdP，回调后用签名 Cookie 维持会话。
//!
//! 这里实现的是标准 OIDC 授权码客户端（RP），不试图内置 IdP。用户目录仍由
//! `--users-file` / `--users-postgres` 提供；IdP 返回的 claim 必须能映射到目录
//! 里的稳定 `id`，未知用户一律 403，不会自动建号。
//!
//! 会话和登录 state 都用 `client_secret` 做 HMAC 签名后放进 HttpOnly Cookie，
//! 不依赖进程内 session 表，因此在多实例之间也能校验；代价是登出只能清 Cookie，
//! 不能瞬时吊销已经签发的会话。

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SESSION_COOKIE: &str = "dimworld_sso";
const STATE_COOKIE: &str = "dimworld_oidc_state";
const SESSION_TTL: Duration = Duration::from_secs(8 * 60 * 60);
const STATE_TTL: Duration = Duration::from_secs(10 * 60);
const DISCOVERY_TTL: Duration = Duration::from_secs(10 * 60);
const JWKS_TTL: Duration = Duration::from_secs(10 * 60);

/// OIDC 客户端配置。`client_secret` 同时用于给 Cookie 签名，不能为空。
#[derive(Clone)]
pub struct OidcSettings {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_url: String,
    pub scopes: String,
    pub user_claim: String,
}

impl OidcSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.issuer.trim().is_empty() {
            return Err("OIDC issuer 不能为空".into());
        }
        if self.client_id.trim().is_empty() {
            return Err("OIDC client id 不能为空".into());
        }
        if self.client_secret.is_empty() {
            return Err("OIDC client secret 不能为空".into());
        }
        if self.redirect_url.trim().is_empty() {
            return Err("OIDC redirect url 不能为空".into());
        }
        Ok(())
    }

    pub fn secure_cookie(&self) -> bool {
        self.redirect_url.trim_start().starts_with("https://")
    }
}

#[derive(Clone, Debug, Deserialize)]
struct DiscoveryDoc {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
    jwks_uri: String,
}

#[derive(Clone, Debug)]
struct Discovery {
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
    jwks_uri: String,
}

#[derive(Clone, Debug, Deserialize)]
struct Jwk {
    kty: String,
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    alg: Option<String>,
    #[serde(default, rename = "use")]
    usage: Option<String>,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    id_token: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SessionClaims {
    v: u8,
    user: String,
    exp: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct StateClaims {
    v: u8,
    state: String,
    nonce: String,
    verifier: String,
    exp: u64,
}

pub struct LoginStart {
    pub url: String,
    pub state_cookie: String,
}

pub struct OidcSso {
    settings: OidcSettings,
    http: reqwest::Client,
    discovery: Mutex<Option<(Instant, Discovery)>>,
    jwks: Mutex<Option<(Instant, Vec<Jwk>)>>,
}

impl OidcSso {
    pub fn new(settings: OidcSettings) -> Result<Self, String> {
        settings.validate()?;
        Ok(Self {
            settings,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|err| format!("OIDC HTTP client 初始化失败: {err}"))?,
            discovery: Mutex::new(None),
            jwks: Mutex::new(None),
        })
    }

    pub fn secure_cookie(&self) -> bool {
        self.settings.secure_cookie()
    }

    async fn discovery(&self) -> Result<Discovery, String> {
        if let Ok(cache) = self.discovery.lock()
            && let Some((at, discovery)) = cache.as_ref()
            && at.elapsed() < DISCOVERY_TTL
        {
            return Ok(discovery.clone());
        }
        let url = format!(
            "{}/.well-known/openid-configuration",
            self.settings.issuer.trim_end_matches('/')
        );
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| format!("OIDC discovery 请求失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("OIDC discovery 返回错误: {err}"))?;
        let doc: DiscoveryDoc = response
            .json()
            .await
            .map_err(|err| format!("OIDC discovery JSON 无效: {err}"))?;
        if doc.issuer.trim_end_matches('/') != self.settings.issuer.trim_end_matches('/') {
            return Err(format!(
                "OIDC issuer 不匹配：配置 {}，发现 {}",
                self.settings.issuer, doc.issuer
            ));
        }
        let discovery = Discovery {
            authorization_endpoint: doc.authorization_endpoint,
            token_endpoint: doc.token_endpoint,
            userinfo_endpoint: doc.userinfo_endpoint,
            jwks_uri: doc.jwks_uri,
        };
        if let Ok(mut cache) = self.discovery.lock() {
            *cache = Some((Instant::now(), discovery.clone()));
        }
        Ok(discovery)
    }

    pub async fn start(&self) -> Result<LoginStart, String> {
        let discovery = self.discovery().await?;
        let state = uuid::Uuid::new_v4().simple().to_string();
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let verifier = new_code_verifier();
        let challenge = code_challenge(&verifier);
        let exp = unix_now().saturating_add(STATE_TTL.as_secs());
        let state_cookie = self.sign_json(&StateClaims {
            v: 2,
            state: state.clone(),
            nonce: nonce.clone(),
            verifier,
            exp,
        })?;
        let scopes = if self.settings.scopes.trim().is_empty() {
            "openid profile email"
        } else {
            self.settings.scopes.trim()
        };
        let url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&nonce={}&code_challenge={}&code_challenge_method=S256",
            discovery.authorization_endpoint,
            urlencoding::encode(&self.settings.client_id),
            urlencoding::encode(&self.settings.redirect_url),
            urlencoding::encode(scopes),
            urlencoding::encode(&state),
            urlencoding::encode(&nonce),
            urlencoding::encode(&challenge),
        );
        Ok(LoginStart { url, state_cookie })
    }

    /// 校验回调查询串里的 `state` 是否和开始登录时签发的 state Cookie 一致。
    pub fn validate_state(&self, headers: &axum::http::HeaderMap, state: &str) -> bool {
        self.state_verifier(headers, state).is_some()
    }

    /// 在 state 校验通过后取出 PKCE verifier 和 nonce；两者只存在于签名 Cookie 里。
    pub fn state_verifier(&self, headers: &axum::http::HeaderMap, state: &str) -> Option<(String, String)> {
        let raw = cookie_value(headers, STATE_COOKIE)?;
        let claims: StateClaims = self.verify_json(&raw)?;
        (claims.v == 2
            && claims.exp >= unix_now()
            && claims.state == state
            && !claims.verifier.is_empty()
            && !claims.nonce.is_empty())
        .then_some((claims.verifier, claims.nonce))
    }

    async fn jwks(&self, uri: &str, refresh: bool) -> Result<Vec<Jwk>, String> {
        if !refresh
            && let Ok(cache) = self.jwks.lock()
            && let Some((at, keys)) = cache.as_ref()
            && at.elapsed() < JWKS_TTL
        {
            return Ok(keys.clone());
        }
        let response = self
            .http
            .get(uri)
            .send()
            .await
            .map_err(|err| format!("OIDC JWKS 请求失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("OIDC JWKS 返回错误: {err}"))?;
        let jwks: Jwks = response
            .json()
            .await
            .map_err(|err| format!("OIDC JWKS JSON 无效: {err}"))?;
        if jwks.keys.is_empty() {
            return Err("OIDC JWKS 没有可用密钥".into());
        }
        if let Ok(mut cache) = self.jwks.lock() {
            *cache = Some((Instant::now(), jwks.keys.clone()));
        }
        Ok(jwks.keys)
    }

    /// 在本地验证 ID Token 的 RS256 签名、iss、aud、exp，再校验 nonce。
    /// 不能把“token endpoint 走 TLS”当作 ID Token 的签名保证：token endpoint
    /// 的响应可能被缓存、代理或错误配置污染，OIDC 规范要求 RP 自己验签。
    async fn verify_id_token(
        &self,
        id_token: &str,
        expected_nonce: &str,
        discovery: &Discovery,
    ) -> Result<serde_json::Value, String> {
        let header =
            decode_header(id_token).map_err(|err| format!("OIDC id_token 头部无效: {err}"))?;
        if header.alg != Algorithm::RS256 {
            return Err(format!(
                "OIDC id_token 只接受 RS256，收到 {:?}",
                header.alg
            ));
        }
        let kid = header.kid.as_deref();
        let mut keys = self.jwks(&discovery.jwks_uri, false).await?;
        let mut jwk = select_jwk(&keys, kid);
        if jwk.is_none() {
            // IdP 轮换密钥后旧缓存可能没有新 kid；强制刷新一次再试。
            keys = self.jwks(&discovery.jwks_uri, true).await?;
            jwk = select_jwk(&keys, kid);
        }
        let jwk = jwk.ok_or_else(|| {
            format!(
                "OIDC JWKS 找不到匹配的 RSA 签名密钥（kid={}）",
                kid.unwrap_or("<无>")
            )
        })?;
        let (Some(n), Some(e)) = (jwk.n.as_deref(), jwk.e.as_deref()) else {
            return Err("OIDC JWKS 的 RSA 密钥缺少 n/e".into());
        };
        let key = DecodingKey::from_rsa_components(n, e)
            .map_err(|err| format!("OIDC JWKS 公钥无效: {err}"))?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[self.settings.client_id.as_str()]);
        validation.set_issuer(&[self.settings.issuer.trim_end_matches('/')]);
        validation.set_required_spec_claims(&["exp", "iss", "aud"]);
        validation.leeway = 30;
        let claims = decode::<serde_json::Value>(id_token, &key, &validation)
            .map_err(|err| format!("OIDC id_token 验签/claims 校验失败: {err}"))?
            .claims;
        let nonce = claims
            .get("nonce")
            .and_then(|value| value.as_str())
            .ok_or_else(|| "OIDC id_token 缺少 nonce".to_string())?;
        if !constant_time_str_eq(nonce, expected_nonce) {
            return Err("OIDC id_token nonce 不匹配".into());
        }
        Ok(claims)
    }

    pub async fn complete(
        &self,
        code: &str,
        verifier: &str,
        expected_nonce: &str,
    ) -> Result<String, String> {
        let discovery = self.discovery().await?;
        let params = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.settings.redirect_url.as_str()),
            ("client_id", self.settings.client_id.as_str()),
            ("client_secret", self.settings.client_secret.as_str()),
            ("code_verifier", verifier),
        ];
        let response = self
            .http
            .post(&discovery.token_endpoint)
            .form(&params)
            .send()
            .await
            .map_err(|err| format!("OIDC token 请求失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("OIDC token 返回错误: {err}"))?;
        let token: TokenResponse = response
            .json()
            .await
            .map_err(|err| format!("OIDC token JSON 无效: {err}"))?;
        // OIDC 的 nonce 必须来自 ID Token，不能拿 userinfo 代替。这里校验
        // 签名 Cookie 里的 nonce 与 ID Token 的 nonce claim 一致，挡住
        // 登录 CSRF / 授权码注入；ID Token 签名本身由 IdP 的 TLS 端点提供。
        let id_token = token
            .id_token
            .as_deref()
            .ok_or_else(|| "OIDC token 响应缺少 id_token，无法校验 nonce".to_string())?;
        let nonce = id_token_nonce(id_token)
            .ok_or_else(|| "OIDC id_token 无法解析 nonce".to_string())?;
        if !constant_time_str_eq(&nonce, expected_nonce) {
            return Err("OIDC id_token nonce 不匹配".into());
        }
        let response = self
            .http
            .get(&discovery.userinfo_endpoint)
            .bearer_auth(&token.access_token)
            .send()
            .await
            .map_err(|err| format!("OIDC userinfo 请求失败: {err}"))?
            .error_for_status()
            .map_err(|err| format!("OIDC userinfo 返回错误: {err}"))?;
        let value: serde_json::Value = response
            .json()
            .await
            .map_err(|err| format!("OIDC userinfo JSON 无效: {err}"))?;
        let identity = value
            .get(&self.settings.user_claim)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                format!(
                    "OIDC userinfo 缺少配置的用户标识 claim `{}`",
                    self.settings.user_claim
                )
            })?;
        Ok(identity.to_string())
    }

    pub fn session_cookie(&self, user: &str) -> Result<String, String> {
        let exp = unix_now().saturating_add(SESSION_TTL.as_secs());
        let token = self.sign_json(&SessionClaims {
            v: 1,
            user: user.to_string(),
            exp,
        })?;
        Ok(cookie_header(
            SESSION_COOKIE,
            &token,
            SESSION_TTL.as_secs(),
            self.secure_cookie(),
        ))
    }

    pub fn session_user(&self, headers: &axum::http::HeaderMap) -> Option<String> {
        let raw = cookie_value(headers, SESSION_COOKIE)?;
        let claims: SessionClaims = self.verify_json(&raw)?;
        (claims.v == 1 && claims.exp >= unix_now()).then_some(claims.user)
    }

    pub fn clear_cookies(&self) -> Vec<String> {
        vec![
            cookie_header(SESSION_COOKIE, "", 0, self.secure_cookie()),
            cookie_header(STATE_COOKIE, "", 0, self.secure_cookie()),
        ]
    }

    pub fn state_cookie_header(&self, token: &str) -> String {
        cookie_header(
            STATE_COOKIE,
            token,
            STATE_TTL.as_secs(),
            self.secure_cookie(),
        )
    }

    fn sign_json<T: Serialize>(&self, value: &T) -> Result<String, String> {
        let raw = serde_json::to_vec(value).map_err(|err| format!("SSO Cookie 序列化失败: {err}"))?;
        let payload = URL_SAFE_NO_PAD.encode(raw);
        let mut mac = Hmac::<Sha256>::new_from_slice(self.settings.client_secret.as_bytes())
            .map_err(|_| "OIDC client secret 不能作为 HMAC 密钥".to_string())?;
        mac.update(payload.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        Ok(format!("{payload}.{signature}"))
    }

    fn verify_json<T: for<'de> Deserialize<'de>>(&self, token: &str) -> Option<T> {
        let (payload, signature) = token.split_once('.')?;
        let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
        let mut mac = Hmac::<Sha256>::new_from_slice(self.settings.client_secret.as_bytes()).ok()?;
        mac.update(payload.as_bytes());
        mac.verify_slice(&signature).ok()?;
        let raw = URL_SAFE_NO_PAD.decode(payload).ok()?;
        serde_json::from_slice(&raw).ok()
    }
}

pub fn parse_callback_query(
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
) -> Result<(String, String), String> {
    if let Some(error) = error {
        return Err(format!(
            "OIDC 登录失败: {error}{}",
            error_description
                .map(|detail| format!("（{detail}）"))
                .unwrap_or_default()
        ));
    }
    let code = code
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "OIDC 回调缺少 code".to_string())?;
    let state = state
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "OIDC 回调缺少 state".to_string())?;
    Ok((code, state))
}

fn new_code_verifier() -> String {
    // 两个 UUID 拼起来正好 64 个 hex 字符，落在 RFC 7636 的 43–128 区间；
    // 用 hex 而不是 base64url，避免实现里再引入一个随机源。
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn select_jwk<'a>(keys: &'a [Jwk], kid: Option<&str>) -> Option<&'a Jwk> {
    let candidates = keys.iter().filter(|key| {
        key.kty == "RSA"
            && key.n.is_some()
            && key.e.is_some()
            && key.alg.as_deref().is_none_or(|alg| alg == "RS256")
            && key
                .usage
                .as_deref()
                .is_none_or(|usage| usage == "sig")
    });
    match kid {
        Some(kid) => candidates.into_iter().find(|key| key.kid.as_deref() == Some(kid)),
        None => {
            // 没有 kid 时只能接受唯一候选，避免在多密钥下猜错。
            let mut candidates = candidates;
            let first = candidates.next()?;
            candidates.next().is_none().then_some(first)
        }
    }
}

fn constant_time_str_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(axum::http::header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

fn cookie_header(name: &str, value: &str, max_age: u64, secure: bool) -> String {
    let mut cookie = format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

#[cfg(test)]
mod tests {
    use super::{OidcSettings, OidcSso};
    use axum::extract::Form;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use serde_json::{Value, json};
    use std::collections::HashMap;

    async fn token_endpoint(Form(params): Form<HashMap<String, String>>) -> axum::Json<Value> {
        assert_eq!(params.get("grant_type").map(String::as_str), Some("authorization_code"));
        assert_eq!(params.get("code").map(String::as_str), Some("code-1"));
        assert_eq!(params.get("client_secret").map(String::as_str), Some("test-secret"));
        axum::Json(json!({ "access_token": "access-1", "token_type": "Bearer" }))
    }

    async fn userinfo_endpoint(headers: HeaderMap) -> axum::Json<Value> {
        assert_eq!(
            headers
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer access-1")
        );
        axum::Json(json!({
            "sub": "subject-1",
            "preferred_username": "alice",
            "email": "alice@example.com"
        }))
    }

    fn sso() -> OidcSso {
        OidcSso::new(OidcSettings {
            issuer: "https://idp.example".into(),
            client_id: "troupe".into(),
            client_secret: "test-secret".into(),
            redirect_url: "https://troupe.example/auth/callback".into(),
            scopes: "openid profile email".into(),
            user_claim: "preferred_username".into(),
        })
        .unwrap()
    }

    #[test]
    fn session_cookie_roundtrips_and_rejects_tampering() {
        let sso = sso();
        let cookie = sso.session_cookie("alice").unwrap();
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(cookie.split(';').next().unwrap()).unwrap(),
        );
        assert_eq!(sso.session_user(&headers).as_deref(), Some("alice"));

        let mut tampered = cookie.split(';').next().unwrap().to_string();
        let replacement = if tampered.ends_with('A') { 'B' } else { 'A' };
        tampered.pop();
        tampered.push(replacement);
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(&tampered).unwrap(),
        );
        assert!(sso.session_user(&headers).is_none());
    }

    #[test]
    fn pkce_s256_matches_rfc_7636_vector() {
        assert_eq!(
            super::code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn state_cookie_is_bound_to_state() {
        let sso = sso();
        let token = sso
            .sign_json(&super::StateClaims {
                v: 2,
                state: "abc".into(),
                nonce: "n".into(),
                verifier: "v".repeat(64),
                exp: super::unix_now() + 60,
            })
            .unwrap();
        let cookie = sso.state_cookie_header(&token);
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(cookie.split(';').next().unwrap()).unwrap(),
        );
        assert!(sso.validate_state(&headers, "abc"));
        assert!(!sso.validate_state(&headers, "other"));
    }

    #[test]
    fn callback_query_reports_provider_error() {
        let err = super::parse_callback_query(
            None,
            None,
            Some("access_denied".into()),
            Some("user cancelled".into()),
        )
        .unwrap_err();
        assert!(err.contains("access_denied"));
    }

    #[tokio::test]
    async fn full_authorization_code_flow_maps_userinfo_to_directory_identity() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let discovery_issuer = issuer.clone();
        let app = axum::Router::new()
            .route(
                "/.well-known/openid-configuration",
                get(move || {
                    let issuer = discovery_issuer.clone();
                    async move {
                        axum::Json(json!({
                            "issuer": issuer,
                            "authorization_endpoint": format!("{issuer}/authorize"),
                            "token_endpoint": format!("{issuer}/token"),
                            "userinfo_endpoint": format!("{issuer}/userinfo"),
                            "jwks_uri": format!("{issuer}/jwks"),
                        }))
                    }
                }),
            )
            .route("/token", post(token_endpoint))
            .route("/jwks", get(jwks_endpoint))
            .route("/userinfo", get(userinfo_endpoint));
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let sso = OidcSso::new(OidcSettings {
            issuer: issuer.clone(),
            client_id: "troupe".into(),
            client_secret: "test-secret".into(),
            redirect_url: format!("{issuer}/auth/callback"),
            scopes: "openid profile email".into(),
            user_claim: "preferred_username".into(),
        })
        .unwrap();
        let start = sso.start().await.unwrap();
        assert!(start.url.starts_with(&format!("{issuer}/authorize?")));
        let state = start
            .url
            .split("state=")
            .nth(1)
            .and_then(|tail| tail.split('&').next())
            .expect("authorize URL 必须带 state")
            .to_string();

        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(
                sso.state_cookie_header(&start.state_cookie)
                    .split(';')
                    .next()
                    .unwrap(),
            )
            .unwrap(),
        );
        assert!(sso.validate_state(&headers, &state));
        assert!(!sso.validate_state(&headers, "other"));
        let verifier = sso
            .state_verifier(&headers, &state)
            .expect("state Cookie 里必须带 PKCE verifier");
        assert!((43..=128).contains(&verifier.len()));
        assert!(
            start
                .url
                .contains(&format!("code_challenge={}", super::code_challenge(&verifier))),
            "授权 URL 必须带 S256 challenge：{}",
            start.url
        );
        assert!(start.url.contains("code_challenge_method=S256"));

        let user = sso.complete("code-1", &verifier, &nonce).await.unwrap();
        assert_eq!(user, "alice");
        let cookie = sso.session_cookie(&user).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(cookie.split(';').next().unwrap()).unwrap(),
        );
        assert_eq!(sso.session_user(&headers).as_deref(), Some("alice"));

        server.abort();
    }

    #[tokio::test]
    async fn id_token_signature_and_nonce_are_verified_locally() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let jwks_uri = format!("http://{}/jwks", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/jwks", get(jwks_endpoint));
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let sso = sso();
        let discovery = super::Discovery {
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            userinfo_endpoint: String::new(),
            jwks_uri,
        };
        let valid = signed_id_token("nonce-1", "https://idp.example");
        let claims = sso
            .verify_id_token(&valid, "nonce-1", &discovery)
            .await
            .unwrap();
        assert_eq!(claims["sub"], "subject-1");

        let err = sso
            .verify_id_token(&valid, "nonce-2", &discovery)
            .await
            .unwrap_err();
        assert!(err.contains("nonce"), "{err}");

        let mut tampered = valid;
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        let err = sso
            .verify_id_token(&tampered, "nonce-1", &discovery)
            .await
            .unwrap_err();
        assert!(err.contains("验签") || err.contains("claims"), "{err}");

        server.abort();
    }
}

