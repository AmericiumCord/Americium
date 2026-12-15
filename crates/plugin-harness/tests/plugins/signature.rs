use phoenix_runtime::CommandOutcome;
use plugin_harness::scenario;

const SUFFIX: &str = "\n> a chronic discord user";

scenario!(adds_the_signature_under_a_message, |app| {
   assert_eq!(
      app.send("hello").as_deref(),
      Some(format!("hello{SUFFIX}").as_str())
   );
});

scenario!(follows_the_settings, |app| {
   app.setting("signature").text("me");
   app.setting("header").text("");

   assert_eq!(app.send("hi").as_deref(), Some("hi\nme"));
});

scenario!(leaves_an_empty_message_alone, |app| {
   assert_eq!(app.send("").as_deref(), Some(""));
});

scenario!(turns_off_from_its_command, |app| {
   assert_eq!(app.command("signature", "false"), CommandOutcome::Nothing);
   assert_eq!(app.toasts(), ["Signature off"]);
   assert_eq!(app.send("hello").as_deref(), Some("hello"));
});

scenario!(turns_back_on_from_its_command, |app| {
   drop(app.command("signature", "off"));
   drop(app.command("signature", "on"));

   assert_eq!(
      app.send("hello").as_deref(),
      Some(format!("hello{SUFFIX}").as_str())
   );
});
