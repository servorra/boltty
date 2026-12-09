//! xAI's sign-in by device code (RFC 8628), as xAI's own command-line client does it: Boltty asks for a code, the
//! user enters it on xAI's page in any browser, and Boltty asks the token endpoint until the user has allowed it, has
//! refused, or the code has expired. No browser is needed on this computer and nothing listens.
//!
//! Nothing here keeps a token or waits: the caller polls at the interval [`Poll::Pending`] and [`Poll::SlowDown`]
//! give, and keeps the tokens.

use serde_json::Value;

use crate::oauth::{self, SignInTokens, TokenError};

/// xAI's public client id for its command-line client's sign-in.
pub const XAI_CLIENT: &str = "b1a00492-073a-47ea-816f-4c329264a828";
/// What an xAI sign-in asks for.
pub const XAI_SCOPES: &str = "openid profile email offline_access grok-cli:access api:access";
/// The interval when the endpoint names none (or 0), in seconds.
pub const DEFAULT_INTERVAL: u64 = 5;
/// What a `slow_down` adds to the interval, in seconds.
pub const SLOW_DOWN_STEP: u64 = 5;

/// Where the xAI sign-in's parts live: xAI's, or a test fake's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XaiEndpoints {
    pub device: String,
    pub token: String,
    /// The API the token is for.
    pub api: String,
}

impl Default for XaiEndpoints {
    fn default() -> Self {
        Self {
            device: "https://auth.x.ai/oauth2/device/code".into(),
            token: "https://auth.x.ai/oauth2/token".into(),
            api: "https://api.x.ai/v1".into(),
        }
    }
}

/// What the device endpoint answered: the code the user enters and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    /// Seconds between polls.
    pub interval: u64,
    /// Seconds the code lives.
    pub expires_in: u64,
}

/// The text when the device endpoint names a page that is not https.
pub const NOT_HTTPS: &str = "xAI sent a sign-in address that is not https. Nothing was saved.";

/// Asks for a device code. A verification address that is not https is refused: the user would type a code into a
/// page anyone on the way could change.
pub fn start(endpoints: &XaiEndpoints) -> Result<DeviceCode, TokenError> {
    let mut pairs = vec![("client_id", XAI_CLIENT), ("scope", XAI_SCOPES)];
    // The planted `device-extra-field` sends the referrer Pi sends.
    if crate::faults::planted("device-extra-field") {
        pairs.push(("referrer", "boltty"));
    }
    let value = oauth::post_token(&endpoints.device, "application/x-www-form-urlencoded", &oauth::form(&pairs))?;
    let text = |key: &str| value[key].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let unreadable = || TokenError { code: None, text: "xAI sent a sign-in code Boltty cannot read".into() };
    let verification_uri = text("verification_uri").ok_or_else(unreadable)?;
    let complete = text("verification_uri_complete");
    let https = |uri: &str| uri.starts_with("https://");
    if (!https(&verification_uri) || complete.as_deref().is_some_and(|uri| !https(uri)))
        && !crate::faults::planted("device-http-accepted")
    {
        return Err(TokenError { code: None, text: NOT_HTTPS.into() });
    }
    Ok(DeviceCode {
        device_code: text("device_code").ok_or_else(unreadable)?,
        user_code: text("user_code").ok_or_else(unreadable)?,
        verification_uri,
        verification_uri_complete: complete,
        interval: value["interval"].as_u64().filter(|seconds| *seconds > 0).unwrap_or(DEFAULT_INTERVAL),
        expires_in: value["expires_in"].as_u64().unwrap_or(900),
    })
}

/// What one poll found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    /// The user has not answered yet: wait the interval.
    Pending,
    /// Asked too often: wait the interval plus [`SLOW_DOWN_STEP`] from now on.
    SlowDown,
    /// The user refused.
    Denied,
    /// The code expired.
    Expired,
    Tokens(SignInTokens),
    /// Anything else: the text says what.
    Failed(String),
}

/// Asks the token endpoint once whether the user has allowed the device code.
pub fn poll(endpoints: &XaiEndpoints, device_code: &str) -> Poll {
    let pairs = [
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("client_id", XAI_CLIENT),
        ("device_code", device_code),
    ];
    match oauth::post_token(&endpoints.token, "application/x-www-form-urlencoded", &oauth::form(&pairs)) {
        Ok(value) => match oauth::sign_in_tokens(&value) {
            Ok(tokens) => Poll::Tokens(tokens),
            Err(error) => Poll::Failed(error.text),
        },
        Err(error) => match error.code.as_deref() {
            Some("authorization_pending") => Poll::Pending,
            Some("slow_down") => Poll::SlowDown,
            Some("access_denied" | "authorization_denied") => Poll::Denied,
            Some("expired_token") => Poll::Expired,
            _ => Poll::Failed(error.text),
        },
    }
}

/// New xAI tokens for a refresh token. xAI may send no new refresh token: then the caller keeps the old one.
pub fn refresh(endpoints: &XaiEndpoints, refresh_token: &str) -> Result<SignInTokens, TokenError> {
    let pairs = [("grant_type", "refresh_token"), ("client_id", XAI_CLIENT), ("refresh_token", refresh_token)];
    let value: Value =
        oauth::post_token(&endpoints.token, "application/x-www-form-urlencoded", &oauth::form(&pairs))?;
    oauth::sign_in_tokens(&value)
}
