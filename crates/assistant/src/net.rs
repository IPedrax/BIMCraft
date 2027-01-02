//! The assistant's network: HTTPS to the four providers' API hosts, through ureq with rustls (Mozilla's root certificates
//! built in), and to the user's own LiteLLM proxy ([`crate::litellm`]: HTTPS, or plain HTTP on this machine only), and nowhere
//! else. A request goes only to an address [`allowed`] or the proxy's says yes to, a redirect is never followed (so no
//! reply can send the key anywhere else), and a reply is read up to [`MAX_REPLY`]. The key travels in a header, never in an
//! address, and no message made here has it in it.

use std::fmt;
use std::io::Read;
use std::time::Duration;

use ureq::Agent;
use ureq::http::Uri;

use crate::MAX_REPLY;

/// A request as the providers take it: where, with which headers (the key is one), and the JSON body.
#[derive(Clone, PartialEq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Not the headers: the key is in one.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Request {{ url: {:?}, body: {} bytes }}", self.url, self.body.len())
    }
}

/// The network as the assistant needs it: one POST (a message to a model) and one GET (a router's catalogue of models), answered
/// with the status and the body whatever the status is. The desktop's is [`Ureq`]; the tests' is `testing::Fake`.
pub trait Net: Send + Sync {
    fn post(&self, request: &Request) -> Result<(u16, String), String>;
    fn get(&self, request: &Request) -> Result<(u16, String), String>;
}

/// The hosts the assistant talks to, and no others.
pub const HOSTS: [&str; 4] = ["api.anthropic.com", "api.openai.com", "generativelanguage.googleapis.com", "openrouter.ai"];

/// Whether a request to `url` is one the assistant makes: HTTPS, to one of [`HOSTS`] as named (no port, no credentials in front of it).
pub fn allowed(url: &str) -> bool {
    let Ok(uri) = url.parse::<Uri>() else { return false };
    let Some(host) = uri.host() else { return false };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|a| a.as_str().eq_ignore_ascii_case(host))
        && HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// `url` for a message: its host, never the path or the query.
fn host_of(url: &str) -> String {
    url.parse::<Uri>().ok().and_then(|u| u.host().map(str::to_string)).unwrap_or_else(|| "the address".into())
}

/// A reply to a message of a few kilobytes comes in seconds; one that thinks first can take minutes.
const WAIT: Duration = Duration::from_secs(5 * 60);

pub struct Ureq {
    agent: Agent,
    /// For a LiteLLM proxy on this machine only, which may listen on plain HTTP ([`crate::litellm::base_ok`]).
    plain: Agent,
    /// The LiteLLM proxy's address ([`crate::litellm::base`]), the one address besides [`HOSTS`] a request may go to.
    litellm: String,
    /// In a test, the one address a request may go to (a server on this machine); none: what [`allowed`] allows.
    only: Option<String>,
}

impl Default for Ureq {
    fn default() -> Self {
        Ureq::new()
    }
}

/// An agent that follows no redirect, gives up on a stalled connection and hands a 4xx or 5xx back as a reply to be read: the
/// provider's error says what is wrong with the key or the request.
fn agent(https_only: bool) -> Agent {
    Agent::config_builder()
        .https_only(https_only)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(WAIT))
        .user_agent(format!("BIMCraft/{} (+https://github.com/IPedrax/BIMCraft)", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

impl Ureq {
    pub fn new() -> Ureq {
        Ureq::with_litellm(&crate::litellm::base())
    }

    /// The four providers, and the LiteLLM proxy at `litellm` when [`crate::litellm::base_ok`] allows it.
    pub fn with_litellm(litellm: &str) -> Ureq {
        Ureq { agent: agent(true), plain: agent(false), litellm: litellm.to_string(), only: None }
    }

    /// For tests: talks plain HTTP to the server at `base` on this machine, and to nothing else.
    #[cfg(test)]
    pub(crate) fn loopback(base: &str) -> Ureq {
        Ureq { agent: agent(false), plain: agent(false), litellm: String::new(), only: Some(format!("{base}/")) }
    }

    fn allowed(&self, url: &str) -> bool {
        self.only.as_ref().map_or_else(|| allowed(url) || crate::litellm::serves(&self.litellm, url), |only| url.starts_with(only))
    }
}

impl Net for Ureq {
    fn post(&self, request: &Request) -> Result<(u16, String), String> {
        self.send(request, Some(request.body.as_bytes()))
    }

    fn get(&self, request: &Request) -> Result<(u16, String), String> {
        self.send(request, None)
    }
}

impl Ureq {
    /// One round trip: a POST carrying `body` (a message to a model), or a GET when it is none (a router's catalogue of models).
    fn send(&self, request: &Request, body: Option<&[u8]>) -> Result<(u16, String), String> {
        if !self.allowed(&request.url) {
            return Err(format!("won't send to {}", host_of(&request.url)));
        }
        let host = host_of(&request.url);
        // Plain HTTP only gets this far for a LiteLLM proxy on this machine; everything else is HTTPS-only.
        let agent = if request.url.starts_with("http://") { &self.plain } else { &self.agent };
        let response = match body {
            Some(bytes) => {
                let mut call = agent.post(&request.url).header("Content-Type", "application/json");
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.send(bytes)
            }
            None => {
                let mut call = agent.get(&request.url);
                for (name, value) in &request.headers {
                    call = call.header(name, value);
                }
                call.call()
            }
        }
        .map_err(|e| format!("{host}: {e}"))?;
        let status = response.status().as_u16();
        // ureq's limit fails the read after the last byte it allows, so one more than the cap: the cap itself is checked below.
        let mut body = Vec::new();
        response.into_body().into_with_config().limit(MAX_REPLY + 1).reader().read_to_end(&mut body).map_err(|e| format!("{host}: {e}"))?;
        if body.len() as u64 > MAX_REPLY {
            return Err(format!("{host} sent a reply larger than {} MB: not read", MAX_REPLY >> 20));
        }
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    }
}
