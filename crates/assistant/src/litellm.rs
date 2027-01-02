//! A LiteLLM proxy (`POST {base}/v1/chat/completions`): one server the user runs, in front of the models of any vendor it is
//! configured for (Anthropic, OpenAI, Google, Bedrock, Azure, a local Ollama, and the rest), behind the Chat Completions schema
//! OpenRouter speaks too ([`crate::openrouter`] writes the body and reads the reply). A model is named as the proxy's own config names
//! it, the key is the proxy's (its master key or a virtual key it issued), and the catalogue of what it serves is its
//! `/model/info`, which says which models chat and which only embed, draw or speak ([`catalog`]).
//!
//! The proxy is the user's, so its address is too: [`BASE_ENV`], or [`DEFAULT_BASE`] when that is unset. It is held to what
//! [`base_ok`] allows (HTTPS to a host as named, or plain HTTP to this machine only), and the network sends to it and to nothing
//! under another address ([`crate::net::Ureq`]).

use serde_json::json;

use crate::net::{Net, Request};
use crate::openrouter;
use crate::{Msg, Reply, api_error, clip, json_body, model_ok};

/// The environment variable that names the proxy's address.
pub const BASE_ENV: &str = "LITELLM_API_BASE";
/// Where a LiteLLM proxy listens when it is started with no options.
pub const DEFAULT_BASE: &str = "http://localhost:4000";
const WHO: &str = "LiteLLM";

/// The proxy's address as [`BASE_ENV`] gives it, or [`DEFAULT_BASE`]; without a trailing `/` or `/v1`, so paths join to it.
pub fn base() -> String {
    normalize(std::env::var(BASE_ENV).ok().as_deref())
}

/// `given` as a base address: trimmed, without a trailing `/` or `/v1`, and [`DEFAULT_BASE`] when it is empty or absent.
pub fn normalize(given: Option<&str>) -> String {
    let given = given.map(str::trim).unwrap_or_default().trim_end_matches('/');
    let given = given.strip_suffix("/v1").unwrap_or(given).trim_end_matches('/');
    if given.is_empty() { DEFAULT_BASE.to_string() } else { given.to_string() }
}

/// Whether `base` is an address the assistant will send a key to: HTTPS to a host as named, or plain HTTP to this machine
/// (`localhost`, `127.0.0.1`, `::1`), where nothing on the wire can read it. No login in front of the host, no query, no fragment,
/// no escapes in the path.
pub fn base_ok(base: &str) -> bool {
    if base.len() > 200 || base.contains(|c: char| c.is_whitespace() || matches!(c, '#' | '?' | '%' | '@' | '\\')) || base.contains("..") {
        return false;
    }
    let Ok(uri) = base.parse::<ureq::http::Uri>() else { return false };
    let Some(host) = uri.host() else { return false };
    if host.is_empty() {
        return false;
    }
    match uri.scheme_str() {
        Some("https") => true,
        Some("http") => {
            let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
            host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }
        _ => false,
    }
}

/// Whether `url` is under the proxy at `base` (and `base` is one [`base_ok`] allows): the only addresses besides the four providers'
/// that the network sends to.
pub fn serves(base: &str, url: &str) -> bool {
    base_ok(base) && url.strip_prefix(base).is_some_and(|rest| rest.starts_with('/') && !rest.contains(".."))
}

fn checked_base(base: &str) -> Result<&str, String> {
    if base_ok(base) {
        Ok(base)
    } else {
        Err(format!("{BASE_ENV} must be an https:// address, or http:// on this machine (such as {DEFAULT_BASE}): {}", clip(base, 80)))
    }
}

/// A message to the proxy at `base`. LiteLLM drops what a model behind it does not take (`drop_params`), so a parameter one vendor
/// refuses is not an error.
pub fn request(base: &str, model: &str, key: &str, history: &[Msg]) -> Request {
    let mut body = openrouter::body(model, history);
    body["drop_params"] = json!(true);
    Request {
        url: format!("{base}/v1/chat/completions"),
        headers: vec![("Authorization".into(), format!("Bearer {key}"))],
        body: body.to_string(),
    }
}

pub fn parse(status: u16, body: &str) -> Result<Reply, String> {
    openrouter::parse_as(WHO, status, body)
}

/// One round trip to the proxy at `base`: its address is checked before anything is sent.
pub fn complete(base: &str, net: &dyn Net, model: &str, key: &str, history: &[Msg]) -> Result<Reply, String> {
    let base = checked_base(base)?;
    let (status, body) = net.post(&request(base, model, key, history))?;
    parse(status, &body)
}

/// The models the proxy at `base` serves for chat, sorted. `/model/info` says each one's `mode`: one that embeds, draws, speaks or
/// transcribes is left out, and one the proxy knows nothing of is kept. A proxy that does not answer it is asked `/v1/models`,
/// which lists every model without saying which chat. Ids a request could not name are dropped.
pub fn catalog(base: &str, net: &dyn Net, key: &str) -> Result<Vec<String>, String> {
    let base = checked_base(base)?;
    let get = |path: &str| {
        let request =
            Request { url: format!("{base}{path}"), headers: vec![("Authorization".into(), format!("Bearer {key}"))], body: String::new() };
        net.get(&request)
    };
    let (status, body) = get("/model/info")?;
    let mut ids: Vec<String> = if (200..300).contains(&status) {
        let v = json_body(WHO, &body)?;
        let list = v["data"].as_array().ok_or_else(|| format!("{WHO} sent no model list ({})", clip(body.trim(), 80)))?;
        list.iter()
            .filter(|m| matches!(m["model_info"]["mode"].as_str(), None | Some("chat" | "responses")))
            .filter_map(|m| m["model_name"].as_str())
            .map(str::to_string)
            .collect()
    } else {
        let (status, body) = get("/v1/models")?;
        if !(200..300).contains(&status) {
            return Err(api_error(WHO, status, &body));
        }
        let v = json_body(WHO, &body)?;
        let list = v["data"].as_array().ok_or_else(|| format!("{WHO} sent no model list ({})", clip(body.trim(), 80)))?;
        list.iter().filter_map(|m| m["id"].as_str()).map(str::to_string).collect()
    };
    ids.retain(|id| model_ok(id));
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err(format!("{WHO} sent a model list with no usable ids"));
    }
    Ok(ids)
}
