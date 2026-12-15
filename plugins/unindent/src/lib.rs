use std::cell::RefCell;

use exports::americium::plugin::messages_handler::Verdict;
use americium::plugin::{
   messages::{
      SendHook,
      hook_send,
   },
   types::Place,
};

/// Removes the indentation every non-blank line shares, as Equicord's Unindent
/// does, with tabs counted as four spaces.
fn strip(text: &str) -> String {
   let text = text.replace('\t', "    ");
   let indent = |line: &str| line.len() - line.trim_start_matches(' ').len();
   let Some(min) = text
      .split('\n')
      .filter(|line| !line.trim_start_matches(' ').is_empty())
      .map(indent)
      .min()
   else {
      return text;
   };
   if min == 0 {
      return text;
   }
   let spaces = " ".repeat(min);
   text
      .split('\n')
      .map(|line| line.strip_prefix(&spaces).unwrap_or(line))
      .collect::<Vec<_>>()
      .join("\n")
}

/// One fenced block with its lines unindented. Inline code keeps its text.
fn fence(block: &str) -> String {
   let mut lines = block.split('\n').collect::<Vec<_>>();
   if lines.len() < 2 {
      return block.to_owned();
   }
   let suffix = if lines.last() == Some(&"```") {
      lines.pop();
      "```"
   } else {
      ""
   };
   let body = strip(&lines[1..].join("\n"));
   format!("{}\n{body}\n{suffix}", lines[0])
}

fn unindent(text: &str) -> String {
   let mut out = String::with_capacity(text.len());
   let mut rest = text;
   while let Some(open) = rest.find("```") {
      out.push_str(&rest[..open]);
      let after = &rest[open + 3..];
      let Some(close) = after.find("```") else {
         out.push_str(&rest[open..]);
         return out;
      };
      out.push_str(&fence(&rest[open..open + 3 + close + 3]));
      rest = &after[close + 3..];
   }
   out.push_str(rest);
   out
}

struct State {
   _send: SendHook,
}

thread_local! {
   static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct Unindent;

#[americium_sdk::plugin(
   grants: [messages],
   description: "Trims leading indentation from code blocks you send",
   version: "0.1.1",
   author: "americium, based on Vencord's Unindent by Ven",
)]
impl Plugin for Unindent {
   async fn init() -> Result<(), String> {
      STATE.set(Some(State { _send: hook_send(0) }));
      Ok(())
   }

   fn send(_tag: u32, text: String, _place: Place) -> Verdict {
      let out = unindent(&text);
      if out == text {
         Verdict::Keep
      } else {
         Verdict::Replace(out)
      }
   }
}
