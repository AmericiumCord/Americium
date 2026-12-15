use std::cell::RefCell;

use americium::plugin::{
   log::{
      Level,
      write,
   },
   tweaks::{
      Held,
      take,
   },
};
use americium_sdk::Tweak;

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct NativeTitlebar;

#[americium_sdk::plugin(
   platform: "linux",
   grants: [],
   description: "Uses your system's titlebar and window frame in place of Discord's window buttons (Linux, applies after a restart)",
   version: "0.1.1",
   author: "amaanq",
)]
impl Plugin for NativeTitlebar {
   async fn init() -> Result<(), String> {
      match take(Tweak::NativeTitlebar.name()) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            write(
               Level::Warn,
               &format!("Discord keeps its titlebar here: {}", err.name()),
            )
         },
      }
      Ok(())
   }
}
