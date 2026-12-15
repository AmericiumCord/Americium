use std::cell::RefCell;

use americium::plugin::ui::{
   Action,
   Choice,
   Icon,
   MenuAction,
   MenuTarget,
   add_menu_action,
   copy,
};

/// An at sign in a ring, drawn by hand rather than scaled from someone else's icon set.
const MENTION: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#000" d="M12 2a10 10 0 1 0 5.7 18.2l-1.1-1.6A8 8 0 1 1 20 12v1.1c0 .8-.6 1.4-1.4 1.4s-1.4-.6-1.4-1.4V12a5.2 5.2 0 1 0-2 4.1 3.6 3.6 0 0 0 6.6-1v-1.1A10 10 0 0 0 12 2Zm0 4.8a5.2 5.2 0 1 1 0 10.4 5.2 5.2 0 0 1 0-10.4Z"/></svg>"##;

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, americium_sdk::Tag)]
enum Hook {
   Menu,
}

struct CopyUserMention;

#[americium_sdk::plugin(
   tags: Hook,
   grants: [],
   description: "Adds a row to the menu on a person that copies their mention",
   version: "0.1.1",
   author: "americium, based on Equicord's CopyUserMention by Cortex and castdrian",
)]
impl Plugin for CopyUserMention {
   async fn init() -> Result<(), String> {
      let row = MenuAction {
         row:         Choice {
            label:  "Copy mention".to_owned(),
            icon:   Some(Icon::Svg(MENTION.to_owned())),
            danger: false,
         },
         priority:    0,
         conditional: false,
         children:    Vec::new(),
      };
      let action = add_menu_action(Hook::Menu.into(), MenuTarget::User, &row)
         .map_err(|err| format!("no menu row on people: {}", err.name()))?;
      ROW.set(Some(action));
      Ok(())
   }

   async fn menu_action(tag: Hook, _child: Option<u32>, target: MenuTarget, id: u64) {
      if tag == Hook::Menu && target == MenuTarget::User {
         copy(&format!("<@{id}>"));
      }
   }
}
