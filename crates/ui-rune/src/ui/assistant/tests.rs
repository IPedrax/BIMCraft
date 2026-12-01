//! The Assistant's panel driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view, a press at an element,
//! a paste into the box that has the focus, the fake network of the assistant crate, and the elements read back.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bimcraft_assistant::testing::Fake;
use rune::{Env, Runtime};
use serde_json::json;

use crate::app::App;
use crate::ui::view;

const KEY: &str = "sk-test-0123456789abcdef";

fn reply(content: serde_json::Value, stop: &str) -> String {
    json!({"type": "message", "role": "assistant", "content": content, "stop_reason": stop}).to_string()
}

/// A window with a fake network and no environment keys.
fn window(net: Fake) -> Runtime<App> {
    let mut app = App::sample();
    app.attach_assistant(Arc::new(net));
    app.assistant.env = |_| None;
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

/// The frames of a chat that is on its way, until it is through.
fn finish(rt: &mut Runtime<App>) {
    let start = Instant::now();
    while rt.state.assistant_busy() {
        rt.update(|s, _| {
            s.poll_assistant();
        });
        rt.frame(0.0);
        assert!(start.elapsed() < Duration::from_secs(20), "the chat did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.update(|s, _| {
        s.poll_assistant();
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
}

#[test]
fn the_panel_is_drawn_only_when_shown_and_says_so_in_a_window_with_no_network() {
    let mut app = App::sample();
    app.toggle_assistant();
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.find("assistant").is_some() && rt.find("assistant-offline").is_some(), "no network, and the panel says so");
    assert!(rt.find("assistant-composer").is_none());
    tap(&mut rt, "assistant-close");
    assert!(rt.find("assistant").is_none(), "Close hides it");

    let mut rt = window(Fake::default());
    assert!(rt.find("assistant").is_none(), "hidden until AI");
    rt.update(|s, _| {
        s.run_target(bimcraft_core::shortcuts::Target::Desktop("Assistant"));
    });
    rt.frame(0.0);
    assert!(
        rt.find("assistant").is_some() && rt.find("assistant-composer").is_some() && rt.find("assistant-offline").is_none(),
        "AI shows it"
    );
}

#[test]
fn a_message_is_written_sent_and_answered_in_the_thread_with_the_reasoning_folded_until_opened() {
    let content = json!([{"type": "thinking", "thinking": "Levels first.", "signature": "s"}, {"type": "text", "text": "Two levels."}]);
    let mut rt = window(Fake::default().reply(200, reply(content, "end_turn")));
    rt.update(|s, _| {
        s.assistant.key = rune::TextEdit::new(KEY);
        s.toggle_assistant();
    });
    rt.frame(0.0);
    assert!(rt.find("assistant-agreement").is_some(), "said before the first send");
    tap(&mut rt, "assistant-input");
    rt.paste("what is in it?");
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(rt.state.assistant.input.text, "what is in it?", "what is typed goes to the box");
    tap(&mut rt, "assistant-send");
    assert!(rt.state.assistant.agreed() && rt.state.assistant.input.text.is_empty(), "sent");
    finish(&mut rt);
    assert!(rt.find("assistant-agreement").is_none(), "said once");
    assert!(rt.find("assistant-thread-line-0").is_some() && rt.find("assistant-thread-line-2").is_some(), "the message and the answer");
    assert!(rt.find("assistant-thread-line-1-head").is_some(), "the reasoning, folded apart");
    assert!(!rt.state.assistant.folds.contains(&1));
    tap(&mut rt, "assistant-thread-line-1-head");
    assert!(rt.state.assistant.folds.contains(&1), "a press unfolds it");
    tap(&mut rt, "assistant-new");
    assert!(rt.state.assistant.log().is_empty() && rt.find("assistant-thread-line-0").is_none(), "New chat starts over");
}

#[test]
fn the_settings_page_holds_the_provider_the_model_and_the_key_and_never_shows_the_key_back() {
    let mut rt = window(Fake::default());
    rt.update(|s, _| s.toggle_assistant());
    rt.frame(0.0);
    tap(&mut rt, "assistant-settings");
    assert!(rt.state.assistant.settings && rt.find("assistant-page").is_some() && rt.find("assistant-composer").is_none());
    for key in ["assistant-provider", "assistant-model", "assistant-key", "assistant-remember", "assistant-reset-usage"] {
        assert!(rt.find(key).is_some() || rt.find(&format!("{key}-row")).is_some(), "{key}");
    }
    tap(&mut rt, "assistant-key");
    rt.paste(KEY);
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(rt.state.assistant.key.text, KEY);
    assert!(rt.elements().iter().all(|e| e.text.as_deref().is_none_or(|t| !t.contains(KEY))), "the key is dots, not words");
    tap(&mut rt, "assistant-remember");
    assert!(rt.state.assistant.remember && rt.state.assistant.sealed.is_some(), "kept, sealed");
    assert!(rt.find("assistant-protect").is_some(), "the passphrase is offered once Remember is on");
    tap(&mut rt, "assistant-protect");
    assert!(rt.find("assistant-seal").is_some() && rt.find("assistant-passphrase").is_some());
    tap(&mut rt, "assistant-settings");
    assert!(!rt.state.assistant.settings && rt.find("assistant-composer").is_some(), "back to the chat");
}

#[test]
fn a_file_dropped_on_the_panel_is_attached_to_the_message_and_one_dropped_elsewhere_is_not() {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-assistant-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "the walls are 200 thick").expect("a file");
    let mut rt = window(Fake::default());
    rt.update(|s, _| s.toggle_assistant());
    rt.frame(0.0);
    settle(&mut rt);
    let attached = |rt: &Runtime<App>| rt.state.assistant.chat.as_ref().map(|c| c.attached.len());
    let plan = rt.find("plan").expect("the plan");
    rt.drop_files(vec![file.clone()], Some(plan));
    rt.frame(0.0);
    assert_eq!(attached(&rt), Some(0), "a drop on the plan is not the message's");
    let panel = rt.find("assistant").expect("the panel");
    rt.drop_files(vec![file.clone(), dir.join("not-there.txt")], Some(panel));
    rt.frame(0.0);
    assert_eq!(attached(&rt), Some(1), "the file that can be read is attached");
    assert!(rt.state.assistant.log().iter().any(|l| matches!(l, bimcraft_assistant::Line::Note(_))), "and the one that cannot is said");
    assert!(rt.find("assistant-file-0").is_some(), "its chip is there to take it off");
    let _ = std::fs::remove_dir_all(&dir);
}
