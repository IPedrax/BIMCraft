//! OpenRouter's Chat Completions API (`POST /api/v1/chat/completions`) with function tools. One router reaches the models of many
//! vendors (Anthropic, OpenAI, Google, and the rest) behind one OpenAI-shaped schema, so a model is named `vendor/model` and the
//! conversation is the Chat Completions one: `messages` of `user`, `assistant` (carrying its own `tool_calls` back as they came) and
//! `tool` (each naming the `tool_call_id` it answers), the tools as `function` objects, and the model's answer read from
//! `choices[0].message`. A reasoning model's own words come in that message's `reasoning` field, which is read but never sent back.
//! The catalogue of models the router offers is one `GET` away ([`catalog`]), which is what the palette's OpenRouter model list is
//! built from: the id the user picks is whatever the router is serving that day, not a list compiled in here.

use serde_json::{Value, json};

use crate::net::{Net, Request};
use crate::{Call, Msg, Reply, SYSTEM, Usage, api_error, clip, count, json_body, model_ok, tools, user_parts};

const URL: &str = "https://openrouter.ai/api/v1/chat/completions";
/// Where the router lists the models it is serving: a public `GET` that needs no key.
const MODELS_URL: &str = "https://openrouter.ai/api/v1/models";
/// Room for a model that thinks before it calls: an answer is a few lines, but a reply that runs out here is cut off.
const MAX_TOKENS: u32 = 16_000;

pub fn request(model: &str, key: &str, history: &[Msg]) -> Request {
    Request {
        url: URL.into(),
        headers: vec![
            ("Authorization".into(), format!("Bearer {key}")),
            // Identifies BIMCraft on the router's rankings; harmless to any model.
            ("X-OpenRouter-Title".into(), "BIMCraft".into()),
            ("HTTP-Referer".into(), "https://github.com/IPedrax/BIMCraft".into()),
        ],
        body: body(model, history).to_string(),
    }
}

/// The Chat Completions body for `history`: the system prompt, the conversation and the tools. A LiteLLM proxy takes the same shape.
pub(crate) fn body(model: &str, history: &[Msg]) -> Value {
    // The system prompt is one more message here, where the other clients carry it beside the conversation.
    let mut messages: Vec<Value> = vec![json!({"role": "system", "content": SYSTEM})];
    for m in history {
        match m {
            Msg::User(text, files) if files.is_empty() => messages.push(json!({"role": "user", "content": text})),
            Msg::User(text, files) => messages.push(json!({"role": "user", "content": user_parts(
                text,
                files,
                |t| json!({"type": "text", "text": t}),
                |mime, b64| json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{b64}")}}),
            )})),
            Msg::Assistant(reply) => messages.push(assistant_message(reply)),
            // Chat Completions answers each tool call with its own `tool` message, so a batch of results is several messages.
            Msg::Results(done) => messages.extend(done.iter().map(|d| json!({"role": "tool", "tool_call_id": d.id, "content": d.text}))),
        }
    }
    let tools: Vec<Value> = tools::all()
        .into_iter()
        .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.about, "parameters": t.schema}}))
        .collect();
    json!({"model": model, "max_tokens": MAX_TOKENS, "messages": messages, "tools": tools})
}

/// The model's own turn as Chat Completions takes it back: the message it sent, keeping only the fields the next request may carry
/// (`role`, `content`, `tool_calls`, `name`). A reasoning model's `reasoning` and its `reasoning_details` are its own record of what it
/// thought, not something to send again.
fn assistant_message(reply: &Reply) -> Value {
    let mut message = reply.raw.clone();
    match message.as_object_mut() {
        Some(map) => map.retain(|k, _| matches!(k.as_str(), "role" | "content" | "tool_calls" | "name")),
        None => message = json!({"role": "assistant"}),
    }
    if message.get("role").is_none() {
        message["role"] = json!("assistant");
    }
    message
}

pub fn parse(status: u16, body: &str) -> Result<Reply, String> {
    parse_as("OpenRouter", status, body)
}

/// A Chat Completions reply, from whichever service `who` names: the router, or a LiteLLM proxy.
pub(crate) fn parse_as(who: &str, status: u16, body: &str) -> Result<Reply, String> {
    if !(200..300).contains(&status) {
        return Err(api_error(who, status, body));
    }
    let v = json_body(who, body)?;
    let Some(choice) = v["choices"].as_array().and_then(|c| c.first()) else {
        return Err(format!("{who} sent a reply with no choices ({})", clip(body.trim(), 80)));
    };
    let message = &choice["message"];
    let mut text = message["content"].as_str().unwrap_or_default().to_string();
    // The router puts a reasoning model's own words in `reasoning`, LiteLLM in `reasoning_content`; the other clients carry them
    // beside the answer.
    let thinking = message["reasoning"].as_str().or_else(|| message["reasoning_content"].as_str()).unwrap_or_default().to_string();
    let mut calls = Vec::new();
    for call in message["tool_calls"].as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (call["id"].as_str(), call["function"]["name"].as_str()) else {
            return Err(format!("{who} sent a tool call with no id or name"));
        };
        // The arguments are JSON written as text, and a model may write it badly: what is not an object is answered as an error.
        let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
        let args = serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()));
        calls.push(Call { id: id.into(), name: name.into(), args });
    }
    match choice["finish_reason"].as_str() {
        Some("error") => {
            return Err(format!("{who} failed: {}", clip(choice["error"]["message"].as_str().unwrap_or("no reason given"), 300)));
        }
        Some("content_filter") => return Err(format!("{who} declined this request (content filter)")),
        // A cut-off call's input is a partial object that parses as a whole one: nothing of it runs.
        Some("length") if !calls.is_empty() => {
            return Err(format!("{who}'s reply was cut off at its length limit, in the middle of a tool call: ask for less at once"));
        }
        Some("length") => text.push_str("\n\n(cut off at the length limit)"),
        _ => {}
    }
    let mut raw = message.clone();
    if !raw.is_object() {
        raw = json!({"role": "assistant"});
    }
    let u = &v["usage"];
    // The router counts what went in as `prompt_tokens` (the cached part included) and what came out as `completion_tokens`.
    Ok(Reply { thinking, text, calls, raw, usage: Usage { input: count(&u["prompt_tokens"]), output: count(&u["completion_tokens"]) } })
}

/// The ids of the models the router is serving, read from its public catalogue (`GET /api/v1/models`) and sorted, so the palette's
/// list is stable between fetches. Ids that are not one a request could name are dropped.
pub fn catalog(net: &dyn Net) -> Result<Vec<String>, String> {
    let request = Request { url: MODELS_URL.into(), headers: Vec::new(), body: String::new() };
    let (status, body) = net.get(&request)?;
    const WHO: &str = "OpenRouter";
    if !(200..300).contains(&status) {
        return Err(api_error(WHO, status, &body));
    }
    let v = json_body(WHO, &body)?;
    let list = v["data"].as_array().ok_or_else(|| format!("{WHO} sent no model list ({})", clip(body.trim(), 80)))?;
    let mut ids: Vec<String> = list.iter().filter_map(|m| m["id"].as_str()).filter(|id| model_ok(id)).map(str::to_string).collect();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err(format!("{WHO} sent a model list with no usable ids"));
    }
    Ok(ids)
}
