use phoenix_runtime::CommandOutcome;
use plugin_harness::scenario;

scenario!(sends_a_search_link_for_the_query, |app| {
   assert_eq!(
      app.command("googlethat", "rust wasm plugins"),
      CommandOutcome::Send("https://www.google.com/search?q=rust%20wasm%20plugins".to_owned())
   );
});

scenario!(follows_the_settings_for_links_and_engine, |app| {
   app.setting("defaultEngine").pick("duckduckgo");
   app.setting("hyperlink").switch(true);

   assert_eq!(
      app.command("googlethat", "a&b"),
      CommandOutcome::Send("[a&b](https://duckduckgo.com/?q=a%26b)".to_owned())
   );
});

scenario!(uses_a_custom_engine_url_without_wrapping_the_link, |app| {
   app.setting("customEngineURL").text("https://search.example/?q=");
   app.setting("embed").switch(false);

   assert_eq!(
      app.command("googlethat", "hi"),
      CommandOutcome::Send("<https://search.example/?q=hi>".to_owned())
   );
});
