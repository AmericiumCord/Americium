use std::cell::RefCell;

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
   types::Place,
};

#[derive(Clone, Copy, americium_sdk::Choice)]
enum Engine {
   #[choice(value = "google", label = "Google")]
   Google,
   #[choice(value = "bing", label = "Bing")]
   Bing,
   #[choice(value = "yahoo", label = "Yahoo")]
   Yahoo,
   #[choice(value = "duckduckgo", label = "DuckDuckGo")]
   DuckDuckGo,
   #[choice(value = "baidu", label = "Baidu")]
   Baidu,
   #[choice(value = "yandex", label = "Yandex")]
   Yandex,
   #[choice(value = "ecosia", label = "Ecosia")]
   Ecosia,
   #[choice(value = "ask", label = "Ask")]
   Ask,
   #[choice(value = "aol", label = "AOL")]
   Aol,
   #[choice(value = "letmegooglethat", label = "Let Me Google That For You")]
   LetMeGoogleThatForYou,
}

impl Engine {
   fn url(self) -> &'static str {
      match self {
         Self::Google => "https://www.google.com/search?q=",
         Self::Bing => "https://www.bing.com/search?q=",
         Self::Yahoo => "https://search.yahoo.com/search?p=",
         Self::DuckDuckGo => "https://duckduckgo.com/?q=",
         Self::Baidu => "https://www.baidu.com/s?wd=",
         Self::Yandex => "https://yandex.com/search/?text=",
         Self::Ecosia => "https://www.ecosia.org/search?q=",
         Self::Ask => "https://www.ask.com/web?q=",
         Self::Aol => "https://search.aol.com/aol/search?q=",
         Self::LetMeGoogleThatForYou => "https://letmegooglethat.com/?q=",
      }
   }
}

#[derive(Clone, americium_sdk::Settings)]
struct Options {
   #[setting(
      key = "hyperlink",
      title = "Hyperlink the query",
      description = "The search link is labelled with what you searched for",
      default = false
   )]
   hyperlink: bool,
   #[setting(
      key = "embed",
      title = "Let the link embed",
      description = "Off wraps the link in angle brackets so Discord draws no preview",
      default = true
   )]
   embed:     bool,
   #[setting(
      key = "defaultEngine",
      title = "Search engine",
      default = Engine::Google
   )]
   engine:    Engine,
   #[setting(
      key = "customEngineURL",
      title = "Custom engine URL",
      description = "Used instead of the engine above while it is set",
      default = ""
   )]
   custom:    String,
}

/// `encodeURIComponent`, since the link goes in a message as typed.
fn percent(text: &str) -> String {
   let mut out = String::with_capacity(text.len());
   for byte in text.bytes() {
      if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')') {
         out.push(char::from(byte));
      } else {
         out.push_str(&format!("%{byte:02X}"));
      }
   }
   out
}

fn message(options: &Options, input: &str) -> String {
   let base = if options.custom.trim().is_empty() {
      options.engine.url()
   } else {
      options.custom.trim()
   };
   let link = format!("{base}{}", percent(input));
   if options.hyperlink && !options.embed {
      format!("[{input}](<{link}>)")
   } else if options.hyperlink {
      format!("[{input}]({link})")
   } else if options.embed {
      link
   } else {
      format!("<{link}>")
   }
}

#[derive(Clone, Copy, PartialEq, Eq, americium_sdk::Tag)]
enum Hook {
   Search,
}

thread_local! {
   static COMMAND: RefCell<Option<Command>> = const { RefCell::new(None) };
}

struct GoogleThat;

#[americium_sdk::plugin(
   tags: Hook,
   settings: Options,
   grants: [],
   description: "Adds /googlethat, which sends a search link for what you type",
   version: "0.1.1",
   author: "americium, based on Equicord's GoogleThat by Samwich and KrystalSkull",
)]
impl Plugin for GoogleThat {
   async fn init() -> Result<(), String> {
      let command = declare_command(
         Hook::Search.into(),
         "googlethat",
         "Sends a search engine link",
         None,
         &CommandShape::Options(vec![CommandOption {
            name:        "input".to_owned(),
            description: "What to search for".to_owned(),
            kind:        OptionKind::Text,
            required:    true,
            ..Default::default()
         }]),
      )
      .map_err(|err| format!("no /googlethat: {err:?}"))?;
      COMMAND.set(Some(command));
      Ok(())
   }

   async fn invoked(_tag: Hook, invocation: Invocation, _place: Place) -> Outcome {
      let input = invocation
         .arguments
         .iter()
         .find_map(|argument| match &argument.value {
            OptionValue::Text(text) => Some(text.clone()),
            _ => None,
         })
         .unwrap_or_default();
      if input.trim().is_empty() {
         return Outcome::Reply("Type what to search for after /googlethat".to_owned());
      }
      Outcome::Send(message(&Options::load(), &input))
   }
}
