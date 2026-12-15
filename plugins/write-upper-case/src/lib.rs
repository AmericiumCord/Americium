use std::cell::RefCell;

use exports::americium::plugin::messages_handler::Verdict;
use americium::plugin::{
   messages::{
      SendHook,
      hook_send,
   },
   types::Place,
};

#[derive(Clone, americium_sdk::Settings)]
struct Options {
   #[setting(
      key = "blockedWords",
      title = "Words left alone",
      description = "Words a sentence may start with and keep as typed, separated by commas",
      default = "http, https, ok"
   )]
   blocked: String,
}

/// A sentence's first letter, unless the sentence starts with one of `blocked`.
/// A terminator followed by a closer and spaces starts the next one, as in
/// Equicord's WriteUpperCase.
fn capitalized(text: &str, blocked: &[String]) -> String {
   let chars = text.chars().collect::<Vec<_>>();
   let mut out = String::with_capacity(text.len());
   let mut at = 0;
   let mut start = true;
   while at < chars.len() {
      let ch = chars[at];
      if start && ch.is_alphabetic() {
         let word = chars[at..]
            .iter()
            .take_while(|ch| !ch.is_whitespace())
            .collect::<String>()
            .to_lowercase();
         if blocked
            .iter()
            .any(|blocked| !blocked.is_empty() && word.starts_with(blocked.as_str()))
         {
            out.push(ch);
         } else {
            out.extend(ch.to_uppercase());
         }
         start = false;
         at += 1;
         continue;
      }
      start = false;
      out.push(ch);
      at += 1;
      if ch == '\n' {
         start = true;
         continue;
      }
      if !matches!(ch, '.' | '!' | '?') {
         continue;
      }
      while at < chars.len() && matches!(chars[at], '\'' | '"' | ')' | ']') {
         out.push(chars[at]);
         at += 1;
      }
      if at < chars.len() && chars[at].is_whitespace() {
         while at < chars.len() && chars[at].is_whitespace() {
            out.push(chars[at]);
            at += 1;
         }
         start = true;
      }
   }
   out
}

fn words(text: &str) -> Vec<String> {
   text
      .split(',')
      .map(str::trim)
      .filter(|word| !word.is_empty())
      .map(str::to_lowercase)
      .collect()
}

struct State {
   blocked:  Vec<String>,
   _send:    SendHook,
}

thread_local! {
   static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct WriteUpperCase;

#[americium_sdk::plugin(
   settings: Options,
   grants: [messages],
   description: "Changes the first letter of each sentence in your messages to uppercase",
   version: "0.1.1",
   author: "americium, based on Equicord's WriteUpperCase by Samwich and KrystalSkull",
)]
impl Plugin for WriteUpperCase {
   async fn init() -> Result<(), String> {
      STATE.set(Some(State {
         blocked: words(&Options::load().blocked),
         _send:   hook_send(0),
      }));
      Ok(())
   }

   fn send(_tag: u32, text: String, _place: Place) -> Verdict {
      STATE.with_borrow(|state| {
         let state = state.as_ref()?;
         let out = capitalized(&text, &state.blocked);
         (out != text).then_some(Verdict::Replace(out))
      })
      .unwrap_or(Verdict::Keep)
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      let blocked = words(&options.blocked);
      STATE.with_borrow_mut(|state| {
         if let Some(state) = state {
            state.blocked = blocked;
         }
      });
   }
}
