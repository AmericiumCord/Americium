use std::cell::RefCell;

use exports::americium::plugin::messages_handler::Verdict;
use americium::plugin::{
   commands::{
      Command,
      CommandOption,
      CommandShape,
      Invocation,
      OptionKind,
      OptionValue,
      Outcome,
      declare_command,
   },
   messages::{
      SendHook,
      hook_send,
   },
   types::Place,
};

#[derive(Clone, americium_sdk::Settings)]
struct Options {
   #[setting(
      key = "signature",
      title = "Signature",
      description = "The line added under each message you send",
      default = "a chronic discord user"
   )]
   signature: String,
   #[setting(
      key = "header",
      title = "Header",
      description = "What the signature starts with, such as > for a quote. Empty adds the text alone",
      default = ">"
   )]
   header:    String,
   #[setting(
      key = "enabled",
      title = "Add it",
      description = "Off sends messages as typed, which /signature also toggles",
      default = true
   )]
   enabled:   bool,
}

/// The signature as it is appended: a blank line, then the header and the name.
fn suffix(options: &Options) -> Option<String> {
   let name = options.signature.trim();
   if name.is_empty() {
      return None;
   }
   let header = options.header.trim();
   Some(if header.is_empty() {
      format!("\n{name}")
   } else {
      format!("\n{header} {name}")
   })
}

struct State {
   suffix:   Option<String>,
   enabled:  bool,
   _send:    SendHook,
   _command: Option<Command>,
}

thread_local! {
   static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, americium_sdk::Tag)]
enum Hook {
   Toggle,
}

struct Signature;

#[americium_sdk::plugin(
   tags: Hook,
   settings: Options,
   grants: [messages],
   description: "Adds a line of your own under each message you send",
   version: "0.1.1",
   author: "americium, based on Equicord's Signature by Ven, Rini and ImBanana",
)]
impl Plugin for Signature {
   async fn init() -> Result<(), String> {
      let options = Options::load();
      let command = declare_command(
         Hook::Toggle.into(),
         "signature",
         "Turns your signature on or off, or sets it on or off",
         None,
         &CommandShape::Options(vec![CommandOption {
            name:        "on".to_owned(),
            description: "On, or left out to flip it".to_owned(),
            kind:        OptionKind::Boolean,
            ..Default::default()
         }]),
      )
      .map_err(|err| format!("no /signature: {err:?}"))?;
      STATE.set(Some(State {
         suffix: suffix(&options),
         enabled: options.enabled,
         _send: hook_send(0),
         _command: Some(command),
      }));
      Ok(())
   }

   fn send(_tag: Hook, text: String, _place: Place) -> Verdict {
      STATE
         .with_borrow_mut(|state| {
            let state = state.as_mut()?;
            let suffix = state.suffix.as_ref()?;
            if !state.enabled || text.is_empty() || text.ends_with(suffix.as_str()) {
               return None;
            }
            Some(Verdict::Replace(format!("{text}{suffix}")))
         })
         .unwrap_or(Verdict::Keep)
   }

   async fn invoked(_tag: Hook, invocation: Invocation, _place: Place) -> Outcome {
      let asked = invocation.arguments.iter().find_map(|argument| match argument.value {
         OptionValue::Boolean(on) => Some(on),
         _ => None,
      });
      STATE.with_borrow_mut(|state| {
         let Some(state) = state.as_mut() else {
            return Outcome::Reply("The signature is not ready".to_owned());
         };
         let on = asked.unwrap_or(!state.enabled);
         state.enabled = on;
         Outcome::Reply(if on {
            "Signature on".to_owned()
         } else {
            "Signature off".to_owned()
         })
      })
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      STATE.with_borrow_mut(|state| {
         if let Some(state) = state.as_mut() {
            state.suffix = suffix(&options);
            state.enabled = options.enabled;
         }
      });
   }
}
