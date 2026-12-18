use phoenix_runtime::{
   Tweak,
   codecs::{
      Codec,
      select,
   },
};
use plugin_harness::{
   App,
   Change,
   scenario,
};

const USER: u64 = 111_111_111_111_111_111;
const SERVER: u64 = 222_222_222_222_222_222;
const CHANNEL: u64 = 333_333_333_333_333_333;

const OFFER: [Codec<'static>; 3] = [
   Codec {
      name:     "H264",
      kind:     "video",
      encode:   None,
      decode:   None,
      priority: 1,
   },
   Codec {
      name:     "VP9",
      kind:     "video",
      encode:   None,
      decode:   None,
      priority: 2,
   },
   Codec {
      name:     "opus",
      kind:     "audio",
      encode:   None,
      decode:   None,
      priority: 3,
   },
];

fn report(app: &App) -> String {
   let page = app.page();
   let texts = page.texts();
   texts
      .iter()
      .copied()
      .find(|text| text.starts_with("AmericiumCord media diagnostics"))
      .unwrap_or_else(|| panic!("no report text in {texts:?}"))
      .to_owned()
}

fn streaming() -> Change {
   Change::Streaming {
      user:    USER,
      server:  Some(SERVER),
      channel: CHANNEL,
   }
}

scenario!(opens_a_report_and_copies_it_without_identifiers, |app| {
   app.change(streaming());
   app.setting("discordBuild").text("2.0.101321");
   app.setting("openReport").press();

   let page = app.page();
   assert_eq!(page.title(), "Media Diagnostics");
   assert_eq!(page.buttons(), ["Copy report", "Refresh", "Reset log"]);
   let report = report(app);
   assert!(report.contains("AmericiumCord media diagnostics 0.1.0"));
   assert!(report.contains("Platform: "));
   assert!(report.contains("Discord build (entered): 2.0.101321"));
   assert!(report.contains("VOICE_STATE_UPDATE: 1"));
   assert!(report.contains("self_stream=true"));
   for secret in [USER.to_string(), SERVER.to_string(), CHANNEL.to_string()] {
      assert!(
         !report.contains(&secret),
         "report leaked {secret}:\n{report}"
      );
   }

   page.press(0);
   assert_eq!(app.toasts(), ["Copied diagnostics report"]);
   let copied = app.copied();
   assert_eq!(copied.len(), 1);
   assert!(copied[0].contains("VOICE_STATE_UPDATE: 1"));
   assert!(!copied[0].contains(&USER.to_string()));
});

scenario!(refreshes_and_resets_the_log_from_the_page, |app| {
   app.change(streaming());
   app.setting("openReport").press();
   assert!(report(app).contains("VOICE_STATE_UPDATE: 1"));

   app.page().press(1);
   assert_eq!(app.toasts(), ["Refreshed diagnostics report"]);
   assert!(report(app).contains("VOICE_STATE_UPDATE: 1"));

   app.page().press(2);
   assert_eq!(app.toasts(), [
      "Refreshed diagnostics report",
      "Cleared diagnostic log"
   ]);
   let cleared = report(app);
   assert!(cleared.contains("Event counts:\n  (none)"));
   assert!(cleared.contains("Recent events (oldest first, max 80):\n  (none)"));
   assert!(!cleared.contains("VOICE_STATE_UPDATE: 1"));

   app.setting("resetLog").press();
   assert_eq!(*app.toasts().last().unwrap(), "Cleared diagnostic log");
});

scenario!(refreshes_an_open_report_as_events_arrive, |app| {
   app.setting("openReport").press();
   assert!(!report(app).contains("READY:"));

   app.change(Change::SignedIn);
   let updated = report(app);
   assert!(updated.contains("READY: 1"));
   assert!(updated.contains("+"));
   assert!(updated.contains("READY"));
});

scenario!(holds_and_releases_each_diagnostic_tweak, |app| {
   assert!(app.tweaks().is_empty());
   assert!(select(&OFFER).is_none());

   app.setting("forceH264").switch(true);
   assert!(select(&OFFER).is_some());
   assert!(
      app.tweaks()
         .iter()
         .any(|tweak| matches!(tweak, Tweak::StreamCodecs(_)))
   );

   app.setting("unlockQuality").switch(true);
   assert!(app.tweaks().contains(&Tweak::UnlockStreamQuality));

   app.setting("soundHook").switch(true);
   assert!(app.tweaks().contains(&Tweak::SoundVolume(100)));

   app.setting("forceH264").switch(false);
   assert!(select(&OFFER).is_none());
   assert!(
      !app
         .tweaks()
         .iter()
         .any(|tweak| matches!(tweak, Tweak::StreamCodecs(_)))
   );

   app.setting("unlockQuality").switch(false);
   app.setting("soundHook").switch(false);
   assert!(app.tweaks().is_empty());
});

scenario!(takes_held_tweaks_again_after_a_restart, |app| {
   app.setting("unlockQuality").switch(true);
   app.setting("soundHook").switch(true);

   app.restart();

   assert!(app.tweaks().contains(&Tweak::UnlockStreamQuality));
   assert!(app.tweaks().contains(&Tweak::SoundVolume(100)));
});
