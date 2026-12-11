//! The Assistant through the app, with no window and no network: the crate's fake answers, a message sent and its turns taken in the
//! frame, a wall made as one undo step, the files picked, the tokens counted, and the chat kept for each saved project.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bimcraft_assistant::testing::Fake;
use bimcraft_assistant::{Line, Provider, Status};
use rune::TextEdit;
use serde_json::{Value, json};

use crate::app::App;

const KEY: &str = "sk-test-0123456789abcdef";
const WALL: &str = r#"{"command":"wall","params":{"points":[[0,0],[4000,0]]}}"#;

fn anthropic(content: Value, stop: &str, input: u64, output: u64) -> String {
    json!({"type": "message", "role": "assistant", "content": content, "stop_reason": stop,
        "usage": {"input_tokens": input, "output_tokens": output}})
    .to_string()
}

/// A wall, then a word.
fn wall_then_done() -> Fake {
    let call =
        json!([{"type": "tool_use", "id": "t1", "name": "execute", "input": serde_json::from_str::<Value>(WALL).unwrap_or_default()}]);
    Fake::default()
        .reply(200, anthropic(call, "tool_use", 100, 20))
        .reply(200, anthropic(json!([{"type": "text", "text": "Drew the wall."}]), "end_turn", 150, 30))
}

/// A window with a fake network and no environment keys, and the key typed.
fn window(net: Fake) -> (App, Arc<Fake>) {
    let mut app = App::sample();
    let net = Arc::new(net);
    app.attach_assistant(net.clone());
    app.assistant.env = |_| None;
    app.assistant.key = TextEdit::new(KEY);
    (app, net)
}

fn say(app: &mut App, text: &str) -> bool {
    app.assistant.input = TextEdit::new(text);
    app.send_assistant()
}

/// Polls until the chat is through (its turn is on a thread), within a bound.
fn finish(app: &mut App) {
    let start = Instant::now();
    while app.assistant_busy() {
        app.poll_assistant();
        assert!(start.elapsed() < Duration::from_secs(20), "the chat did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.poll_assistant();
}

fn walls(app: &App) -> usize {
    app.session.model.elements.iter().filter(|(_, e)| e.category() == "wall").count()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-assistant-app-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

#[test]
fn a_window_with_no_network_says_so_and_sends_nothing() {
    let mut app = App::sample();
    assert!(app.assistant.chat.is_none() && app.assistant.unready().is_some_and(|w| w.contains("network")));
    assert!(!say(&mut app, "a wall") && !app.assistant_busy());
    assert!(!app.poll_assistant());
    app.toggle_assistant();
    assert!(app.assistant.shown);
    app.toggle_assistant();
    assert!(!app.assistant.shown);
}

#[test]
fn a_message_that_makes_a_wall_is_one_undo_step_the_agreement_is_its_first_send_and_the_tokens_are_counted() {
    let (mut app, net) = window(wall_then_done());
    let (before, steps) = (walls(&app), app.session.history().len());
    assert!(!app.assistant.agreed(), "nothing is sent before the user sends a message");
    assert!(say(&mut app, "a wall"));
    assert!(app.assistant.agreed(), "sending is the agreement");
    assert!(app.assistant.input.text.is_empty(), "the box is emptied once the message went");
    finish(&mut app);
    assert_eq!(walls(&app), before + 1);
    assert_eq!(app.session.history().len(), steps + 1, "the turn is one undo step");
    assert!(app.session.history().last().is_some_and(|name| name.starts_with("Assistant")), "{:?}", app.session.history());
    assert_eq!(net.seen().len(), 2);
    let log = app.assistant.log();
    assert!(
        matches!(log.first(), Some(Line::You(t)) if t == "a wall")
            && log.iter().any(|l| matches!(l, Line::Says(t) if t == "Drew the wall."))
    );
    assert_eq!((app.assistant.usage_of().input, app.assistant.usage_of().output), (250, 50), "what each reply reported");
    assert!(app.undo() && walls(&app) == before, "one undo takes the wall back");
}

#[test]
fn a_send_with_no_key_or_a_bad_model_is_refused_with_a_note_and_the_message_stays() {
    let (mut app, net) = window(wall_then_done());
    app.assistant.key = TextEdit::new("");
    assert!(!say(&mut app, "a wall"));
    assert_eq!(app.assistant.input.text, "a wall", "still there to send");
    assert!(app.assistant.log().iter().any(|l| matches!(l, Line::Note(t) if t.contains("API key"))), "{:?}", app.assistant.log());
    app.assistant.key = TextEdit::new(KEY);
    app.assistant.model = TextEdit::new("not a model");
    assert!(!say(&mut app, "a wall"));
    assert!(app.assistant.log().iter().any(|l| matches!(l, Line::Note(t) if t.contains("model id"))));
    assert!(net.seen().is_empty() && !app.assistant_busy() && !app.assistant.agreed(), "nothing went out");
    assert!(!say(&mut app, "   "), "an empty message is no message");
    app.assistant.env = |name| (name == "ANTHROPIC_API_KEY").then(|| KEY.to_string());
    app.assistant.key = TextEdit::new("");
    app.assistant.model = TextEdit::new(Provider::Anthropic.default_model());
    assert!(say(&mut app, "a wall"), "the environment's key is used when none is typed");
    finish(&mut app);
}

#[test]
fn the_models_reasoning_and_its_checklist_are_kept_apart_from_what_it_said_and_did() {
    let list = json!({"todos": [
        {"content": "Draw the walls", "status": "completed"},
        {"content": "Place the doors", "status": "in_progress"},
        {"content": "Name the rooms", "status": "pending"},
    ]});
    let net = Fake::default()
        .reply(200, anthropic(json!([{"type": "tool_use", "id": "t1", "name": "todo_write", "input": list}]), "tool_use", 1, 1))
        .reply(
            200,
            anthropic(
                json!([{"type": "thinking", "thinking": "Levels first.", "signature": "s"}, {"type": "text", "text": "On it."}]),
                "end_turn",
                1,
                1,
            ),
        );
    let (mut app, net) = window(net);
    assert!(say(&mut app, "a house"));
    finish(&mut app);
    let todos = &app.assistant.chat.as_ref().map(|c| c.todos.clone()).unwrap_or_default();
    assert_eq!(todos.iter().map(|t| t.status).collect::<Vec<_>>(), [Status::Completed, Status::InProgress, Status::Pending]);
    assert!(!app.assistant.log().iter().any(|l| matches!(l, Line::Used { .. })), "the list is not a line of the log");
    assert!(app.assistant.log().iter().any(|l| matches!(l, Line::Thinks(t) if t == "Levels first.")));
    let body: Value = serde_json::from_str(&net.seen()[0].body).unwrap_or_default();
    assert_eq!(body["thinking"]["display"], "summarized");
    app.assistant_fold(1);
    assert!(app.assistant.folds.contains(&1));
    app.assistant_fold(1);
    assert!(app.assistant.folds.is_empty());
    app.new_assistant_chat();
    assert!(app.assistant.log().is_empty() && app.assistant.chat.as_ref().is_some_and(|c| c.todos.is_empty()));
}

#[test]
fn a_file_picked_goes_with_the_message_and_can_be_taken_off_it() {
    let dir = folder("attach");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "the walls are 200 thick").expect("a file");
    let (mut app, net) = window(Fake::default().reply(200, anthropic(json!([{"type": "text", "text": "Read."}]), "end_turn", 1, 1)));
    app.attach_assistant_file(&file);
    assert_eq!(app.assistant.chat.as_ref().map(|c| c.attached.len()), Some(1));
    app.detach_assistant_file(0);
    app.detach_assistant_file(9);
    assert_eq!(app.assistant.chat.as_ref().map(|c| c.attached.len()), Some(0));
    app.attach_assistant_file(&file);
    assert!(say(&mut app, "read it"));
    finish(&mut app);
    assert!(net.seen()[0].body.contains("notes.txt") && net.seen()[0].body.contains("200 thick"), "the file went with the message");
    assert_eq!(app.assistant.chat.as_ref().map(|c| c.attached.len()), Some(0), "and is not sent again");
    app.attach_assistant_file(&dir.join("not-there.txt"));
    assert!(app.assistant.log().iter().any(|l| matches!(l, Line::Note(_))), "a file that can't be read is said");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_project_replaced_ends_the_conversation_and_a_reply_on_its_way_does_not_act_on_the_new_one() {
    let (mut app, _net) = window(wall_then_done());
    assert!(say(&mut app, "a wall"));
    assert!(app.assistant_busy());
    app.start_new();
    assert!(!app.assistant_busy(), "the reply on its way is let go");
    let before = walls(&app);
    app.poll_assistant();
    assert_eq!(walls(&app), before, "nothing it asked for was done to the new project");
    assert!(app.assistant.log().is_empty());
}

#[test]
fn a_chat_is_kept_for_each_saved_project_and_comes_back_with_it() {
    let dir = folder("chats");
    let (settings, project) = (dir.join("settings.json"), dir.join("house.bimc"));
    let (mut one, _net) = window(Fake::default().reply(200, anthropic(json!([{"type": "text", "text": "Hello."}]), "end_turn", 1, 1)));
    one.prefs.path = Some(settings.clone());
    assert!(one.save_as(project.clone()), "{:?}", one.message);
    // The first look at the project, before there is a conversation: what is said after it is what is to be kept.
    one.poll_assistant();
    assert!(say(&mut one, "hello"));
    finish(&mut one);
    one.poll_assistant();
    let chats = one.assistant_chats_dir().expect("a folder for chats");
    assert!(std::fs::read_dir(&chats).is_ok_and(|d| d.count() == 1), "a file for the project");

    let (mut two, _net) = window(Fake::default());
    two.prefs.path = Some(settings);
    assert!(two.open_path(project));
    two.poll_assistant();
    assert!(two.assistant.log().iter().any(|l| matches!(l, Line::Says(t) if t == "Hello.")), "{:?}", two.assistant.log());

    two.assistant_delete_chats();
    assert!(!chats.exists());
    two.new_assistant_chat();
    two.poll_assistant();
    assert!(!chats.exists() || std::fs::read_dir(&chats).is_ok_and(|d| d.count() == 0), "an emptied chat leaves no file");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_providers_the_models_and_a_sealed_key_are_kept_in_settings_json_and_never_the_key_as_typed() {
    let dir = folder("kept");
    let settings = dir.join("settings.json");
    let mut app = App::sample();
    app.prefs.path = Some(settings.clone());
    app.assistant.env = |_| None;
    app.assistant_choose_provider(Provider::OpenAi);
    app.assistant_choose_model("gpt-5.5");
    app.assistant.key = TextEdit::new(KEY);
    app.assistant_remember(true);
    app.assistant_key_edited();
    let text = std::fs::read_to_string(&settings).expect("the file");
    assert!(!text.contains(KEY), "never as typed");
    let file: Value = serde_json::from_str(&text).expect("json");
    assert_eq!((file["assistant"]["provider"].as_str(), file["assistant"]["model"].as_str()), (Some("openai"), Some("gpt-5.5")));
    assert!(file["assistant"]["key_sealed"].is_string());

    let mut next = App::sample();
    next.prefs.path = Some(settings.clone());
    next.use_assistant_settings();
    assert_eq!((next.assistant.provider, next.assistant.model_id()), (Provider::OpenAi, "gpt-5.5"));
    assert!(next.assistant.remember, "the key came back");
    next.assistant.env = |_| None;
    assert_eq!(next.assistant.key(), KEY);
    next.assistant_remember(false);
    assert!(std::fs::read_to_string(&settings).is_ok_and(|t| t.contains("\"key_sealed\": null")), "forgotten when Remember is off");
    next.assistant_usage_filter("/a.bimc");
    assert_eq!(next.assistant.usage_filter.as_deref(), Some("/a.bimc"));
    next.assistant_usage_filter("");
    assert!(next.assistant.usage_filter.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
