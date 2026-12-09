//! The sign-ins' client side. ChatGPT (OpenAI's "Sign in with ChatGPT" for open-source apps, read 2026-12-06):
//! OAuth's authorization code with PKCE as a public client, a loopback redirect, the token exchange and refresh, and
//! the ID token checked against the issuer's published keys. Anthropic: the same authorization code with PKCE as its
//! command-line client does it, with JSON token requests and no ID token. xAI's device code is in [`crate::device`].
//!
//! Nothing here keeps a token: the caller stores the result (in the system keyring) and hands the tokens back. The
//! tokens travel only to the token endpoint and, as a bearer, to the API they were issued for.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature::{self, RsaPublicKeyComponents},
};
use serde_json::{Value, json};

use crate::{Cancel, Limits, Watch, http};

/// What a sign-in asks for: who the user is, and the use of their plan.
pub const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// The permission a sign-in must grant before any request runs on the plan.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// The first-registration client id; the callback then names the client id OpenAI issued to this install.
pub const FIRST_CLIENT: &str = "dynamic_agent_client";
/// The app's name at registration.
pub const AGENT_NAME: &str = "Boltty";
/// The API the tokens are for.
pub const RESOURCE: &str = "https://api.openai.com/v1";
/// The most a token or JWKS reply may hold.
const REPLY_LIMIT: usize = 256 * 1024;

/// Where the sign-in's parts live: OpenAI's, or a test fake's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub api: String,
    pub jwks: String,
    pub issuer: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://auth.openai.com/api/accounts/authorize".into(),
            token: "https://auth.openai.com/api/accounts/oauth/token".into(),
            api: RESOURCE.into(),
            jwks: "https://auth.openai.com/.well-known/jwks.json".into(),
            issuer: "https://auth.openai.com".into(),
        }
    }
}

/// `bytes` of randomness from the system, base64url without padding.
pub fn random_text(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0u8; bytes];
    SystemRandom::new().fill(&mut buffer).map_err(|_| "The system's random numbers could not be read".to_owned())?;
    Ok(base64url(&buffer))
}

/// A PKCE pair: the verifier kept, and its S256 challenge sent.
pub fn pkce() -> Result<(String, String), String> {
    let verifier = random_text(48)?;
    let challenge = base64url(digest::digest(&digest::SHA256, verifier.as_bytes()).as_ref());
    Ok((verifier, challenge))
}

/// Base64url without padding (RFC 4648 section 5), as OAuth and JWT write it.
pub fn base64url(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = u32::from(chunk[0]) << 16 | u32::from(*chunk.get(1).unwrap_or(&0)) << 8 | u32::from(*chunk.get(2).unwrap_or(&0));
        let sextets = [n >> 18, n >> 12, n >> 6, n];
        for sextet in sextets.iter().take(chunk.len() + 1) {
            out.push(char::from(ALPHABET[(*sextet & 63) as usize]));
        }
    }
    out
}

/// Reads base64url, with or without padding.
pub fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        }))
    };
    let bytes: Vec<u8> = text.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (at, byte) in chunk.iter().enumerate() {
            n |= value(*byte)? << (18 - 6 * at);
        }
        let take = chunk.len() - 1;
        out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..take]);
    }
    Some(out)
}

/// A query or form value, percent-encoded (everything but the unreserved characters).
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A query or form value read back from its percent-encoding (`+` is a space).
pub fn decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The pairs of a query string (`a=1&b=2`), decoded; a pair that cannot be read is left out.
pub fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Some((decode(key)?, decode(value)?))
        })
        .collect()
}

/// What one authorization attempt sends, and keeps until its callback.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub nonce: String,
    pub verifier: String,
    pub challenge: String,
}

/// The browser's address for an attempt. A first sign-in registers this install (`dynamic_agent_client`, the app's
/// name and the install's host id); a later one names the issued client id and hints at the account.
pub fn authorize_url(endpoints: &Endpoints, attempt: &Attempt, host_id: &str, hint: Option<(&str, &str)>) -> String {
    let mut pairs: Vec<(&str, String)> = vec![("client_id", attempt.client_id.clone())];
    if attempt.client_id == FIRST_CLIENT {
        pairs.push(("agent_name_hint", AGENT_NAME.to_owned()));
        pairs.push(("ext_agent_host_id", host_id.to_owned()));
    } else if let Some((id_token, email)) = hint {
        // After a sign-out only the email is kept, so the hint is the email alone.
        if !id_token.is_empty() {
            pairs.push(("id_token_hint", id_token.to_owned()));
        }
        if !email.is_empty() {
            pairs.push(("login_hint", email.to_owned()));
        }
    }
    pairs.extend([
        ("response_type", "code".to_owned()),
        ("redirect_uri", attempt.redirect_uri.clone()),
        ("scope", SCOPES.to_owned()),
        ("resource", RESOURCE.to_owned()),
        ("state", attempt.state.clone()),
        ("nonce", attempt.nonce.clone()),
        ("code_challenge_method", "S256".to_owned()),
        ("code_challenge", attempt.challenge.clone()),
    ]);
    let query: Vec<String> = pairs.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect();
    format!("{}?{}", endpoints.authorize, query.join("&"))
}

/// The tokens a token request returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: String,
    pub scope: String,
    /// Unix seconds.
    pub expires_at: u64,
}

/// Why a token request failed: OAuth's error code when the endpoint said one (`invalid_grant`), else the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenError {
    pub code: Option<String>,
    pub text: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// One request with a body and the reply's status and body, under the connect limit and a whole-request limit.
fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String> {
    let limits = Limits {
        connect: Duration::from_secs(10),
        first_word: Duration::from_secs(30),
        idle: Duration::from_secs(30),
        answer: Duration::from_secs(60),
        answer_bytes: REPLY_LIMIT,
        max_tokens: 0,
    };
    let watch = Watch::new(&Cancel::default(), limits);
    let failed = |stop: http::Stop| stop.text().unwrap_or_else(|| "Cancelled".into());
    let endpoint = http::endpoint(url)?;
    let path = url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| rest[at..].to_owned()))
        .unwrap_or_else(|| "/".to_owned());
    let mut conn = http::connect(&endpoint, url, limits.connect).map_err(failed)?;
    http::send(&mut conn, &endpoint, method, &path, headers, body).map_err(failed)?;
    let mut reply = http::reply(conn, &watch).map_err(failed)?;
    let status = reply.status;
    let body = reply.body(REPLY_LIMIT, &watch).map_err(failed)?;
    Ok((status, body))
}

/// A POST to a token endpoint and its JSON reply, or the endpoint's refusal with OAuth's error code.
pub(crate) fn post_token(url: &str, content_type: &str, body: &str) -> Result<Value, TokenError> {
    let headers = [("Content-Type", content_type), ("Accept", "application/json")];
    let (status, reply) =
        request("POST", url, &headers, Some(body.as_bytes())).map_err(|text| TokenError { code: None, text })?;
    let value: Value = serde_json::from_slice(&reply).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let code = value["error"].as_str().map(str::to_owned);
        return Err(TokenError {
            text: format!(
                "The sign-in service refused ({status}{})",
                code.as_deref().map_or(String::new(), |c| format!(", {c}"))
            ),
            code,
        });
    }
    Ok(value)
}

/// A form body (`a=1&b=2`), percent-encoded.
pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect::<Vec<_>>().join("&")
}

/// The tokens an Anthropic or xAI token request returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInTokens {
    pub access_token: String,
    /// None when the endpoint sent no new one (xAI may not): the old one is kept.
    pub refresh_token: Option<String>,
    /// Unix seconds when a refresh is due: the token's expiry minus 5 minutes.
    pub expires_at: u64,
    /// The account's email, when the reply names one.
    pub email: Option<String>,
}

/// How long before a token's expiry it is refreshed.
const REFRESH_EARLY: u64 = 300;

/// A token reply read as [`SignInTokens`].
pub(crate) fn sign_in_tokens(value: &Value) -> Result<SignInTokens, TokenError> {
    let access_token = value["access_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| TokenError { code: None, text: "The sign-in service sent tokens Boltty cannot read".into() })?;
    let email = value["account"]["email_address"]
        .as_str()
        .or_else(|| value["email"].as_str())
        .filter(|email| !email.is_empty())
        .map(str::to_owned);
    Ok(SignInTokens {
        access_token: access_token.to_owned(),
        refresh_token: value["refresh_token"].as_str().filter(|token| !token.is_empty()).map(str::to_owned),
        expires_at: now() + value["expires_in"].as_u64().unwrap_or(3600).saturating_sub(REFRESH_EARLY),
        email,
    })
}

/// Anthropic's public client id for its command-line client's sign-in.
pub const ANTHROPIC_CLIENT: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
/// What an Anthropic sign-in asks for.
pub const ANTHROPIC_SCOPES: &str =
    "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";
/// The loopback port Anthropic's redirect uses when it is free.
pub const ANTHROPIC_PORT: u16 = 53692;

/// Where the Anthropic sign-in's parts live: Anthropic's, or a test fake's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnthropicEndpoints {
    pub authorize: String,
    pub token: String,
    /// The API the token is for.
    pub api: String,
}

impl Default for AnthropicEndpoints {
    fn default() -> Self {
        Self {
            authorize: "https://claude.ai/oauth/authorize".into(),
            token: "https://platform.claude.com/v1/oauth/token".into(),
            api: "https://api.anthropic.com".into(),
        }
    }
}

/// An Anthropic PKCE pair from 32 random bytes; the verifier is also the attempt's `state`.
pub fn anthropic_pkce() -> Result<(String, String), String> {
    let verifier = random_text(32)?;
    let challenge = base64url(digest::digest(&digest::SHA256, verifier.as_bytes()).as_ref());
    Ok((verifier, challenge))
}

/// The browser's address for an Anthropic sign-in.
pub fn anthropic_authorize_url(endpoints: &AnthropicEndpoints, redirect_uri: &str, challenge: &str, state: &str) -> String {
    let pairs = [
        ("code", "true"),
        ("client_id", ANTHROPIC_CLIENT),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("scope", ANTHROPIC_SCOPES),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
    ];
    format!("{}?{}", endpoints.authorize, form(&pairs))
}

/// The code from the browser exchanged for tokens (JSON, as Anthropic's endpoint takes it).
pub fn anthropic_exchange(
    endpoints: &AnthropicEndpoints,
    code: &str,
    state: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<SignInTokens, TokenError> {
    let body = json!({
        "grant_type": "authorization_code",
        "client_id": ANTHROPIC_CLIENT,
        "code": code,
        "state": state,
        "redirect_uri": redirect_uri,
        "code_verifier": verifier,
    });
    sign_in_tokens(&post_token(&endpoints.token, "application/json", &body.to_string())?)
}

/// New Anthropic tokens for a refresh token.
pub fn anthropic_refresh(endpoints: &AnthropicEndpoints, refresh_token: &str) -> Result<SignInTokens, TokenError> {
    let body = json!({"grant_type": "refresh_token", "client_id": ANTHROPIC_CLIENT, "refresh_token": refresh_token});
    sign_in_tokens(&post_token(&endpoints.token, "application/json", &body.to_string())?)
}

/// What the user pasted into the sign-in dialog: the address the browser landed on (`...?code=C&state=S`), `C#S`, or
/// `C` alone. None when it holds no code.
pub fn read_pasted(text: &str) -> Option<(String, Option<String>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("://") || text.starts_with('?') || text.contains("code=") {
        let query = text.split_once('?').map_or(text, |(_, query)| query);
        let mut code = None;
        let mut state = None;
        for (key, value) in query_pairs(&query.replace('#', "&")) {
            match key.as_str() {
                "code" if !value.is_empty() => code = Some(value),
                "state" if !value.is_empty() => state = Some(value),
                _ => {}
            }
        }
        return code.map(|code| (code, state));
    }
    match text.split_once('#') {
        Some((code, state)) => {
            (!code.is_empty()).then(|| (code.to_owned(), (!state.is_empty()).then(|| state.to_owned())))
        }
        None => Some((text.to_owned(), None)),
    }
}

/// A form POST to the token endpoint, read as tokens. `nonce`, when given, must be the ID token's.
fn token_request(endpoints: &Endpoints, form: &[(&str, &str)]) -> Result<Tokens, TokenError> {
    let body: Vec<String> = form.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect();
    let body = body.join("&");
    let headers = [("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "application/json")];
    let (status, reply) = request("POST", &endpoints.token, &headers, Some(body.as_bytes()))
        .map_err(|text| TokenError { code: None, text })?;
    let value: Value = serde_json::from_slice(&reply).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let code = value["error"].as_str().map(str::to_owned);
        return Err(TokenError {
            text: format!("The sign-in service refused ({status}{})", code.as_deref().map_or(String::new(), |c| format!(", {c}"))),
            code,
        });
    }
    let text = |key: &str| value[key].as_str().map(str::to_owned);
    let unreadable = || TokenError { code: None, text: "The sign-in service sent tokens Boltty cannot read".into() };
    Ok(Tokens {
        access_token: text("access_token").ok_or_else(unreadable)?,
        refresh_token: text("refresh_token").ok_or_else(unreadable)?,
        id_token: text("id_token").unwrap_or_default(),
        scope: text("scope").unwrap_or_default(),
        expires_at: now() + value["expires_in"].as_u64().unwrap_or(3600),
    })
}

/// The code a callback brought, exchanged for tokens with the attempt's verifier and redirect.
pub fn exchange(endpoints: &Endpoints, attempt: &Attempt, code: &str) -> Result<Tokens, TokenError> {
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("client_id", attempt.client_id.as_str()),
        ("code", code),
        ("code_verifier", attempt.verifier.as_str()),
        ("redirect_uri", attempt.redirect_uri.as_str()),
        ("resource", RESOURCE),
    ];
    // A public client sends no secret; the planted `secret-sent` makes one up.
    if crate::faults::planted("secret-sent") {
        form.push(("client_secret", "boltty-secret"));
    }
    token_request(endpoints, &form)
}

/// New tokens for a refresh token, which the endpoint then retires: the caller must keep the new one.
pub fn refresh(endpoints: &Endpoints, client_id: &str, refresh_token: &str) -> Result<Tokens, TokenError> {
    token_request(
        endpoints,
        &[("grant_type", "refresh_token"), ("client_id", client_id), ("refresh_token", refresh_token), ("resource", RESOURCE)],
    )
}

/// A refresh error after which the sign-in cannot go on (the docs' "unusable refresh token").
pub fn sign_in_ended(error: &TokenError) -> bool {
    matches!(
        error.code.as_deref(),
        Some(
            "invalid_grant"
                | "invalid_refresh_token"
                | "token_expired"
                | "refresh_token_expired"
                | "refresh_token_invalidated"
                | "refresh_token_reused"
        )
    )
}

/// Who the ID token says signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub issuer: String,
    pub subject: String,
    pub email: String,
}

/// Checks an ID token as the docs ask: its RS256 signature against the issuer's published keys, then its issuer,
/// audience (the issued client id), expiry and, on a sign-in, the attempt's nonce.
pub fn verify_id_token(endpoints: &Endpoints, id_token: &str, client_id: &str, nonce: Option<&str>) -> Result<Identity, String> {
    let bad = |why: &str| format!("ChatGPT sent a sign-in Boltty cannot trust ({why})");
    // The planted `id-token-unchecked` takes the claims as they come, with no check of signature, issuer, audience,
    // expiry or nonce.
    if crate::faults::planted("id-token-unchecked") {
        let claims: Value = id_token
            .split('.')
            .nth(1)
            .and_then(from_base64url)
            .and_then(|body| serde_json::from_slice(&body).ok())
            .ok_or_else(|| bad("claims"))?;
        return Ok(Identity {
            issuer: claims["iss"].as_str().unwrap_or_default().to_owned(),
            subject: claims["sub"].as_str().unwrap_or_default().to_owned(),
            email: claims["email"].as_str().unwrap_or_default().to_owned(),
        });
    }
    let mut parts = id_token.split('.');
    let (Some(head), Some(body), Some(signature), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(bad("not a signed token"));
    };
    let header: Value = from_base64url(head).and_then(|h| serde_json::from_slice(&h).ok()).ok_or_else(|| bad("header"))?;
    if header["alg"] != "RS256" {
        return Err(bad("signature kind"));
    }
    let kid = header["kid"].as_str().unwrap_or_default();
    let (status, keys) = request("GET", &endpoints.jwks, &[("Accept", "application/json")], None)?;
    if !(200..300).contains(&status) {
        return Err(bad("keys could not be read"));
    }
    let keys: Value = serde_json::from_slice(&keys).map_err(|_| bad("keys"))?;
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| keys.iter().find(|key| key["kid"] == kid || kid.is_empty()))
        .ok_or_else(|| bad("unknown key"))?;
    let (Some(n), Some(e)) = (
        key["n"].as_str().and_then(from_base64url),
        key["e"].as_str().and_then(from_base64url),
    ) else {
        return Err(bad("key"));
    };
    let signed = format!("{head}.{body}");
    let signature = from_base64url(signature).ok_or_else(|| bad("signature"))?;
    RsaPublicKeyComponents { n: &n, e: &e }
        .verify(&signature::RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
        .map_err(|_| bad("signature"))?;
    let claims: Value = from_base64url(body).and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| bad("claims"))?;
    if claims["iss"].as_str() != Some(endpoints.issuer.trim_end_matches('/')) && claims["iss"].as_str() != Some(&endpoints.issuer) {
        return Err(bad("issuer"));
    }
    let audience_ok = match &claims["aud"] {
        Value::String(aud) => aud == client_id,
        Value::Array(list) => list.iter().any(|aud| aud == client_id),
        _ => false,
    };
    if !audience_ok {
        return Err(bad("audience"));
    }
    if claims["exp"].as_u64().is_none_or(|exp| exp <= now()) {
        return Err(bad("expired"));
    }
    if let Some(nonce) = nonce
        && claims["nonce"].as_str() != Some(nonce)
    {
        return Err(bad("nonce"));
    }
    Ok(Identity {
        issuer: claims["iss"].as_str().unwrap_or_default().to_owned(),
        subject: claims["sub"].as_str().ok_or_else(|| bad("subject"))?.to_owned(),
        email: claims["email"].as_str().unwrap_or_default().to_owned(),
    })
}

/// The sign-in record the keyring keeps (one item), as JSON.
pub fn record(client_id: &str, identity: &Identity, tokens: &Tokens) -> Value {
    json!({
        "client_id": client_id,
        "issuer": identity.issuer,
        "subject": identity.subject,
        "email": identity.email,
        "access_token": tokens.access_token,
        "refresh_token": tokens.refresh_token,
        "id_token": tokens.id_token,
        "scope": tokens.scope,
        "expires_at": tokens.expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_reads_back_what_it_writes() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0xff, 0xfe, 0xfd]] {
            assert_eq!(from_base64url(&base64url(data)).as_deref(), Some(data));
        }
        assert_eq!(base64url(b"\xfb\xff"), "-_8");
    }

    #[test]
    fn a_query_value_is_encoded_and_read_back() {
        let text = "openid profile&x=http://127.0.0.1:1/auth/callback";
        assert_eq!(decode(&encode(text)).as_deref(), Some(text));
        assert_eq!(query_pairs("code=a%20b&state=s"), vec![("code".into(), "a b".into()), ("state".into(), "s".into())]);
    }

    #[test]
    fn a_pasted_code_is_read_in_each_form() {
        let pair = |code: &str, state: Option<&str>| Some((code.to_owned(), state.map(str::to_owned)));
        assert_eq!(read_pasted("http://localhost:53692/callback?code=C1&state=S1"), pair("C1", Some("S1")));
        assert_eq!(read_pasted("  C2#S2 "), pair("C2", Some("S2")));
        assert_eq!(read_pasted("C3"), pair("C3", None));
        assert_eq!(read_pasted("   "), None);
        assert_eq!(read_pasted("http://localhost/callback?state=S"), None);
    }

    #[test]
    fn the_anthropic_address_names_the_client_and_the_challenge() {
        let url = anthropic_authorize_url(&AnthropicEndpoints::default(), "http://localhost:53692/callback", "CH", "ST");
        let (base, query) = url.split_once('?').unwrap();
        assert_eq!(base, AnthropicEndpoints::default().authorize);
        let pairs: std::collections::HashMap<_, _> = query_pairs(query).into_iter().collect();
        assert_eq!(pairs["client_id"], ANTHROPIC_CLIENT);
        assert_eq!(pairs["code_challenge_method"], "S256");
        assert_eq!(pairs["code_challenge"], "CH");
        assert_eq!(pairs["state"], "ST");
        assert_eq!(pairs["scope"], ANTHROPIC_SCOPES);
        assert_eq!(pairs["redirect_uri"], "http://localhost:53692/callback");
    }

    #[test]
    fn a_token_reply_is_due_five_minutes_early() {
        let tokens = sign_in_tokens(&json!({"access_token": "a", "expires_in": 310, "account": {"email_address": "e@x"}})).unwrap();
        assert_eq!(tokens.refresh_token, None);
        assert_eq!(tokens.email.as_deref(), Some("e@x"));
        assert!((now() + 9..=now() + 10).contains(&tokens.expires_at));
    }

    #[test]
    fn the_challenge_is_the_s256_of_the_verifier() {
        let (verifier, challenge) = pkce().unwrap();
        assert!(verifier.len() >= 43);
        assert_eq!(challenge, base64url(digest::digest(&digest::SHA256, verifier.as_bytes()).as_ref()));
    }
}
