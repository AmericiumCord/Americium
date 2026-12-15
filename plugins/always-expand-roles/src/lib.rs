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

// Like Vencord's AlwaysExpandRoles. A profile popout draws its roles collapsed under a
// "View All Roles" toggle, and the tweak draws every role with no toggle.

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct AlwaysExpandRoles;

#[americium_sdk::plugin(
   platform: "desktop",
   grants: [],
   description: "Always expands the role list in profile popouts (Desktop)",
   version: "1.0.1",
   author: "michei69",
)]
impl Plugin for AlwaysExpandRoles {
   async fn init() -> Result<(), String> {
      match take(Tweak::ExpandProfileRoles.name()) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            write(
               Level::Warn,
               &format!(
                  "profile popouts cannot expand their roles on this build of Phoenix: {}",
                  err.name()
               ),
            )
         },
      }
      Ok(())
   }
}
