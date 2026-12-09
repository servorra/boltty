//! How a request reaches its model: with a key, or with a sign-in's token. A sign-in route sends the token as a bearer
//! and, for Anthropic, the headers and the first system block Anthropic's own command-line client sends with such a
//! token, so the API takes it. The rest of the request (body, stream, limits) is the protocol's, whichever the route.

use crate::{Model, Protocol, faults};

/// The fixed first system block of a request on an Anthropic sign-in. It is not part of Boltty's prompt: the
/// composed prompt follows it as a block of its own, and no prompt setting removes it.
pub const IDENTITY: &str = "You are Claude Code, Anthropic's official CLI for Claude.";
/// The client version the Anthropic sign-in's user agent names; moved in a patch release when Anthropic asks.
pub const CLAUDE_CLI_VERSION: &str = "2.1.322";
/// The betas an Anthropic sign-in's requests name.
pub const ANTHROPIC_SIGNIN_BETAS: &str = "claude-code-20250219,oauth-2025-04-20";
/// What Ask and the panel say when xAI refuses a sign-in's token with 403: an account xAI does not let use it.
pub const XAI_NOT_ELIGIBLE: &str =
    "xAI answered 403: this account is not eligible for a sign-in. Use an API key below instead.";
/// Anthropic's API version this client speaks.
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// The route a request takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    /// The model's key (or none, for a local server without a token), in its protocol's header.
    #[default]
    Key,
    /// The ChatGPT sign-in: its access token as a bearer, OpenAI's Responses API.
    ChatGpt,
    /// The Anthropic sign-in: its access token as a bearer, with Anthropic's client headers and first system block.
    AnthropicSignIn,
    /// The xAI sign-in: its access token as a bearer, xAI's Responses API, no other header.
    XaiSignIn,
}

impl Route {
    /// Whether the route sends a sign-in's token rather than a key.
    pub fn signed_in(self) -> bool {
        self != Route::Key
    }

    /// The provider's name in messages.
    pub fn provider(self) -> &'static str {
        match self {
            Route::Key => "",
            Route::ChatGpt => "ChatGPT",
            Route::AnthropicSignIn => "Anthropic",
            Route::XaiSignIn => "xAI",
        }
    }
}

/// The system text as blocks: an Anthropic sign-in's fixed line first, then the composed prompt; the composed
/// prompt alone on every other route. The planted `identity-missing` leaves the fixed line out.
pub fn system_blocks(route: Route, composed: &str) -> Vec<String> {
    if route == Route::AnthropicSignIn && !faults::planted("identity-missing") {
        vec![IDENTITY.to_owned(), composed.to_owned()]
    } else {
        vec![composed.to_owned()]
    }
}

/// The headers that carry the model's key or token, and the protocol's own.
pub(crate) fn headers(model: &Model) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    let key = model.key.as_deref();
    if model.route.signed_in() {
        if let Some(token) = key {
            headers.push(("Authorization", format!("Bearer {token}")));
        }
    } else {
        match model.protocol {
            Protocol::OpenAi | Protocol::Responses => {
                if let Some(key) = key {
                    headers.push(("Authorization", format!("Bearer {key}")));
                }
            }
            Protocol::Anthropic => {
                if let Some(key) = key {
                    headers.push(("x-api-key", key.to_owned()));
                }
            }
        }
    }
    if model.protocol == Protocol::Anthropic && !faults::planted("anthropic-no-version") {
        headers.push(("anthropic-version", ANTHROPIC_VERSION.to_owned()));
    }
    // The planted `xai-gets-identity` sends the Anthropic client headers on an xAI sign-in too.
    if model.route == Route::AnthropicSignIn
        || (model.route == Route::XaiSignIn && faults::planted("xai-gets-identity"))
    {
        headers.push(("anthropic-beta", ANTHROPIC_SIGNIN_BETAS.to_owned()));
        headers.push(("anthropic-dangerous-direct-browser-access", "true".to_owned()));
        headers.push(("User-Agent", format!("claude-cli/{CLAUDE_CLI_VERSION}")));
        headers.push(("x-app", "cli".to_owned()));
    }
    headers
}

/// A sign-in route's own message for a reply that is not a success; None leaves it to the protocol's message.
pub(crate) fn status_error(model: &Model, status: u16) -> Option<String> {
    match (model.route, status) {
        (Route::XaiSignIn, 403) => Some(XAI_NOT_ELIGIBLE.to_owned()),
        (Route::AnthropicSignIn | Route::XaiSignIn, 401 | 403) => Some(format!(
            "{} no longer accepts this sign-in. Sign in again on Accounts & models, or choose another model.",
            model.route.provider()
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(route: Route, protocol: Protocol) -> Model {
        Model {
            name: "m".into(),
            protocol,
            url: "https://api.example.com".into(),
            model: "m1".into(),
            cloud: true,
            key: Some("token-value".into()),
            route,
        }
    }

    #[test]
    fn an_anthropic_sign_in_sends_a_bearer_and_the_client_headers() {
        let headers = headers(&model(Route::AnthropicSignIn, Protocol::Anthropic));
        let get = |name: &str| headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
        assert_eq!(get("Authorization"), Some("Bearer token-value"));
        assert_eq!(get("x-api-key"), None);
        assert_eq!(get("x-app"), Some("cli"));
        assert_eq!(get("User-Agent"), Some("claude-cli/2.1.322"));
        assert_eq!(get("anthropic-beta"), Some("claude-code-20250219,oauth-2025-04-20"));
    }

    #[test]
    fn a_key_and_an_xai_sign_in_send_no_client_headers() {
        let key = headers(&model(Route::Key, Protocol::Anthropic));
        assert!(key.iter().any(|(n, v)| *n == "x-api-key" && v == "token-value"));
        assert!(!key.iter().any(|(n, _)| *n == "Authorization" || *n == "x-app"));
        let xai = headers(&model(Route::XaiSignIn, Protocol::Responses));
        assert_eq!(xai, vec![("Authorization", "Bearer token-value".to_owned())]);
    }

    #[test]
    fn only_an_anthropic_sign_in_gets_the_fixed_first_block() {
        assert_eq!(system_blocks(Route::AnthropicSignIn, "P"), vec![IDENTITY.to_owned(), "P".to_owned()]);
        assert_eq!(system_blocks(Route::Key, "P"), vec!["P".to_owned()]);
        assert_eq!(system_blocks(Route::XaiSignIn, "P"), vec!["P".to_owned()]);
    }
}
