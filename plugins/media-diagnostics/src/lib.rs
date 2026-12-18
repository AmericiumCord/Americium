//! Records voice, call, stream and soundboard gateway events on this device
//! for troubleshooting screen shares and audio. The report holds event names,
//! counts, presence and boolean flags only: no IDs, names, message text or
//! tokens. It also lets a tester hold the stream codec, stream quality and app
//! sound volume tweaks one at a time to see whether any of them changes the
//! problem.

use std::{
   cell::{
      Cell,
      RefCell,
   },
   collections::BTreeMap,
   fmt::Write as _,
};

use americium::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      americium_version,
      current_user,
      now,
      running_on,
   },
   json::{
      Kind,
      Value,
   },
   log::{
      Level,
      write as log_write,
   },
   settings::{
      self,
      Kind as SettingKind,
      Spec,
      SwitchSpec,
      Value as SettingValue,
   },
   tweaks::{
      Held,
      take,
   },
   types::{
      Place,
      Platform,
   },
   ui::{
      Align,
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      copy,
      open_page,
      toast,
   },
};
use americium_sdk::Tweak;
use exports::americium::plugin::ui_handler::Event as UiEvent;

const FORCE_H264: &str = "forceH264";
const UNLOCK_QUALITY: &str = "unlockQuality";
const SOUND_HOOK: &str = "soundHook";
const DISCORD_BUILD: &str = "discordBuild";
const OPEN_REPORT: &str = "openReport";
const RESET_LOG: &str = "resetLog";

const MAX_ENTRIES: usize = 80;

/// Gateway events relevant to voice, calls, streams and Discord's own sounds.
/// A name a build lacks is kept in the report as a failed subscription.
const EVENTS: &[&str] = &[
   "READY",
   "READY_SUPPLEMENTAL",
   "USER_SETTINGS_PROTO_UPDATE",
   "VOICE_STATE_UPDATE",
   "VOICE_STATE_UPDATE_BATCH",
   "VOICE_SERVER_UPDATE",
   "VOICE_CHANNEL_START_TIME_UPDATE",
   "VOICE_CHANNEL_STATUS_UPDATE",
   "VOICE_CHANNEL_EFFECT_SEND",
   "CALL_CREATE",
   "CALL_UPDATE",
   "CALL_DELETE",
   "STREAM_CREATE",
   "STREAM_UPDATE",
   "STREAM_DELETE",
   "STREAM_SERVER_UPDATE",
   "GUILD_SOUNDBOARD_SOUND_CREATE",
   "GUILD_SOUNDBOARD_SOUND_UPDATE",
   "GUILD_SOUNDBOARD_SOUND_DELETE",
   "GUILD_SOUNDBOARD_SOUNDS_UPDATE",
   "SOUNDBOARD_SOUNDS",
];

/// Fixed Discord schema field names that are safe to show by name. Anything
/// else (for example a key that happens to be an ID) is only counted.
const SAFE_KEYS: &[&str] = &[
   "animation_id",
   "animation_type",
   "api_code_version",
   "application",
   "auth_session_id_hash",
   "author",
   "available",
   "call",
   "channel_id",
   "country_code",
   "created_at",
   "deaf",
   "description",
   "discoverable",
   "emoji",
   "emoji_id",
   "emoji_name",
   "ended",
   "ended_timestamp",
   "endpoint",
   "game_relationships",
   "geo_ordered_rtc_regions",
   "guild",
   "guild_experiments",
   "guild_id",
   "guild_join_requests",
   "guild_sounds",
   "guilds",
   "id",
   "member",
   "members",
   "merged_members",
   "message_id",
   "mute",
   "name",
   "partial",
   "paused",
   "preview",
   "preview_url",
   "presences",
   "private_channels",
   "read_state",
   "region",
   "relationships",
   "request_to_speak_timestamp",
   "resume_gateway_url",
   "ringing",
   "rtc_region",
   "self_deaf",
   "self_mute",
   "self_stream",
   "self_video",
   "server_id",
   "session_id",
   "sessions",
   "settings",
   "shard",
   "sound",
   "sound_id",
   "soundboard_sounds",
   "state",
   "stream",
   "stream_id",
   "stream_key",
   "streamer_id",
   "streams",
   "suppress",
   "thumbnail",
   "thumbnail_url",
   "title",
   "token",
   "topic",
   "type",
   "updated_at",
   "url",
   "user",
   "user_id",
   "user_settings",
   "v",
   "viewer_count",
   "voice_states",
   "volume",
];

const FLAG_KEYS: &[&str] = &[
   "available",
   "deaf",
   "discoverable",
   "mute",
   "partial",
   "paused",
   "self_deaf",
   "self_mute",
   "self_stream",
   "self_video",
   "streams",
   "suppress",
];

#[derive(Clone, Copy, PartialEq, Eq, americium_sdk::Tag)]
enum Hook {
   Root,
   Copy,
   Refresh,
   Reset,
   Events,
}

struct Entry {
   elapsed_ms: u64,
   event:      String,
   detail:     String,
}

#[derive(Default)]
struct State {
   counts:  BTreeMap<String, u64>,
   entries: Vec<Entry>,
}

struct HoldSlot {
   _held:  Option<Held>,
   status: String,
}

impl Default for HoldSlot {
   fn default() -> Self {
      Self {
         _held:  None,
         status: "off".to_owned(),
      }
   }
}

#[derive(Default)]
struct Holds {
   codecs: HoldSlot,
   unlock: HoldSlot,
   sound:  HoldSlot,
}

struct Page {
   _mounted: Mounted,
   report:   Node,
}

thread_local! {
   static STARTED: Cell<u64> = const { Cell::new(0) };
   static STATE: RefCell<State> = RefCell::new(State::default());
   static HOLDS: RefCell<Holds> = RefCell::new(Holds::default());
   static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
   static SUBSCRIPTIONS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
   static SUBSCRIPTION_STATUS: RefCell<Vec<(&'static str, String)>> =
      const { RefCell::new(Vec::new()) };
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack {
      gap,
      align,
      wrap: false,
   }
}

fn text_node(value: &str, style: TextStyle, tag: u32) -> Result<Node, String> {
   Node::create(
      tag,
      &Component::Text(Text {
         value: value.to_owned(),
         style,
         color: None,
      }),
   )
   .map_err(|err| err.name().to_owned())
}

fn button(label: &str, tag: Hook) -> Result<Node, String> {
   Node::create(
      u32::from(tag),
      &Component::Button(Button {
         label:    label.to_owned(),
         icon:     None,
         style:    ButtonStyle::Secondary,
         active:   false,
         disabled: false,
      }),
   )
   .map_err(|err| err.name().to_owned())
}

fn switch_on(key: &str) -> bool {
   matches!(settings::get(key), SettingValue::Switch(true))
}

fn update_slot(slot: &mut HoldSlot, name: Option<&str>) {
   let Some(name) = name else {
      slot._held = None;
      slot.status = "off".to_owned();
      return;
   };
   match take(name) {
      Ok(held) => {
         slot._held = Some(held);
         slot.status = "holding".to_owned();
      },
      Err(err) => {
         let why = err.name().to_owned();
         log_write(
            Level::Warn,
            &format!("media-diagnostics: could not hold {name}: {why}"),
         );
         slot._held = None;
         slot.status = format!("failed: {why}");
      },
   }
}

fn apply_holds() {
   let codecs =
      switch_on(FORCE_H264).then(|| americium_sdk::stream_codecs("H264", "H264", "opus", true));
   let unlock = switch_on(UNLOCK_QUALITY).then(|| Tweak::UnlockStreamQuality.name().to_owned());
   let sound = switch_on(SOUND_HOOK).then(|| americium_sdk::sound_volume(100));
   HOLDS.with_borrow_mut(|holds| {
      update_slot(&mut holds.codecs, codecs.as_deref());
      update_slot(&mut holds.unlock, unlock.as_deref());
      update_slot(&mut holds.sound, sound.as_deref());
   });
}

fn subscribe_all() {
   let mut subscriptions = Vec::new();
   let mut statuses = Vec::new();
   for event in EVENTS {
      let filter = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      match subscribe(u32::from(Hook::Events), event, filter) {
         Ok(subscription) => {
            subscriptions.push(subscription);
            statuses.push((*event, "ok".to_owned()));
         },
         Err(err) => {
            let why = err.name().to_owned();
            log_write(
               Level::Warn,
               &format!("media-diagnostics: could not subscribe to {event}: {why}"),
            );
            statuses.push((*event, why));
         },
      }
   }
   SUBSCRIPTIONS.set(subscriptions);
   SUBSCRIPTION_STATUS.set(statuses);
}

fn voice_states_summary(states: &Value) -> String {
   let items = states.items();
   let mut streams = 0;
   let mut videos = 0;
   let mut muted = 0;
   let mut deafened = 0;
   let mut in_channel = 0;
   for item in &items {
      let on = |key: &str| item.get(key).and_then(|value| value.boolean()) == Some(true);
      if on("self_stream") {
         streams += 1;
      }
      if on("self_video") {
         videos += 1;
      }
      if on("self_mute") {
         muted += 1;
      }
      if on("self_deaf") {
         deafened += 1;
      }
      if item
         .get("channel_id")
         .and_then(|value| value.unsigned())
         .is_some()
      {
         in_channel += 1;
      }
   }
   format!(
      "voice_states={} streams={streams} videos={videos} muted={muted} deaf={deafened} \
       in_channel={in_channel}",
      items.len()
   )
}

/// A privacy-safe description of an event payload: shape, known schema field
/// names, boolean flags and counts. Values other than booleans are never read
/// into the output.
fn describe(json: &Value) -> String {
   let mut parts = Vec::new();
   match json.kind() {
      Kind::Object => {
         let entries = json.entries();
         let mut known = Vec::new();
         let mut flags = Vec::new();
         for (key, value) in &entries {
            if SAFE_KEYS.contains(&key.as_str()) {
               known.push(key.as_str());
            }
            if FLAG_KEYS.contains(&key.as_str())
               && let Some(on) = value.boolean()
            {
               flags.push(format!("{key}={on}"));
            }
         }
         parts.push(format!("kind=object fields={}", entries.len()));
         if !known.is_empty() {
            parts.push(format!("keys={}", known.join(",")));
         }
         if !flags.is_empty() {
            parts.push(format!("flags={}", flags.join(",")));
         }
         if let Some(states) = json.get("voice_states") {
            parts.push(voice_states_summary(&states));
         }
      },
      Kind::Array => {
         let items = json.items();
         let mut streams = 0;
         let mut videos = 0;
         let mut muted = 0;
         for item in &items {
            let on = |key: &str| item.get(key).and_then(|value| value.boolean()) == Some(true);
            if on("self_stream") {
               streams += 1;
            }
            if on("self_video") {
               videos += 1;
            }
            if on("self_mute") {
               muted += 1;
            }
         }
         let mut text = format!("kind=array items={}", items.len());
         if items.iter().any(|item| item.kind() == Kind::Object) {
            let _ = write!(text, " streams={streams} videos={videos} muted={muted}");
         }
         parts.push(text);
      },
      Kind::Text => parts.push("kind=text".to_owned()),
      Kind::Number => parts.push("kind=number".to_owned()),
      Kind::Boolean => parts.push("kind=boolean".to_owned()),
      Kind::Null => parts.push("kind=null".to_owned()),
   }
   parts.join(" ")
}

fn clean_build(text: &str) -> String {
   text
      .chars()
      .filter(|character| !character.is_control())
      .take(64)
      .collect::<String>()
      .trim()
      .to_owned()
}

fn build_report() -> String {
   let elapsed = now().saturating_sub(STARTED.get());
   let platform = match running_on() {
      Platform::Windows => "windows",
      Platform::Linux => "linux",
      Platform::Macos => "macos",
      Platform::Android => "android",
      Platform::Ios => "ios",
   };
   let signed_in = if current_user().is_some() {
      "yes"
   } else {
      "no"
   };
   let build = match settings::get(DISCORD_BUILD) {
      SettingValue::Text(text) if !clean_build(&text).is_empty() => clean_build(&text),
      _ => "(not entered)".to_owned(),
   };
   let mut out = String::new();
   let _ = writeln!(out, "AmericiumCord media diagnostics 0.1.0");
   let _ = writeln!(out, "Runtime: Americium {}", americium_version());
   let _ = writeln!(out, "Platform: {platform}");
   let _ = writeln!(out, "Signed in: {signed_in}");
   let _ = writeln!(out, "Uptime: {:.1}s", elapsed as f64 / 1000.0);
   let _ = writeln!(out, "Discord build (entered): {build}");
   let _ = writeln!(out, "Tweak holds:");
   HOLDS.with_borrow(|holds| {
      let _ = writeln!(
         out,
         "  forceH264 ({}): {}",
         americium_sdk::stream_codecs("H264", "H264", "opus", true),
         holds.codecs.status
      );
      let _ = writeln!(
         out,
         "  unlockQuality ({}): {}",
         Tweak::UnlockStreamQuality.name(),
         holds.unlock.status
      );
      let _ = writeln!(
         out,
         "  soundHook ({}): {}",
         americium_sdk::sound_volume(100),
         holds.sound.status
      );
   });
   SUBSCRIPTION_STATUS.with_borrow(|statuses| {
      let ok = statuses
         .iter()
         .filter(|(_, outcome)| outcome == "ok")
         .map(|(event, _)| *event)
         .collect::<Vec<_>>();
      let ok_text = if ok.is_empty() {
         "(none)".to_owned()
      } else {
         ok.join(", ")
      };
      let _ = writeln!(out, "Subscriptions ok ({}): {ok_text}", ok.len());
      let failed = statuses
         .iter()
         .filter(|(_, outcome)| outcome != "ok")
         .collect::<Vec<_>>();
      if !failed.is_empty() {
         let _ = writeln!(out, "Subscriptions failed:");
         for (event, outcome) in failed {
            let _ = writeln!(out, "  {event}: {outcome}");
         }
      }
   });
   STATE.with_borrow(|state| {
      let _ = writeln!(out, "Event counts:");
      if state.counts.is_empty() {
         let _ = writeln!(out, "  (none)");
      } else {
         for (event, count) in &state.counts {
            let _ = writeln!(out, "  {event}: {count}");
         }
      }
      let _ = writeln!(out, "Recent events (oldest first, max {MAX_ENTRIES}):");
      if state.entries.is_empty() {
         let _ = writeln!(out, "  (none)");
      } else {
         for entry in &state.entries {
            let _ = writeln!(
               out,
               "  +{:.1}s {} {}",
               entry.elapsed_ms as f64 / 1000.0,
               entry.event,
               entry.detail
            );
         }
      }
   });
   out
}

fn clear_log() {
   STATE.with_borrow_mut(|state| {
      state.counts.clear();
      state.entries.clear();
   });
}

fn refresh_page() {
   let report = build_report();
   PAGE.with_borrow(|page| {
      if let Some(page) = page.as_ref() {
         let _ = page.report.update(&Component::Text(Text {
            value: report,
            style: TextStyle::Code,
            color: None,
         }));
      }
   });
}

fn show_page() -> Result<(), String> {
   if PAGE.with_borrow(Option::is_some) {
      refresh_page();
      return Ok(());
   }
   let root = Node::create(
      u32::from(Hook::Root),
      &Component::Column(stack(Space::Md, Align::Stretch)),
   )
   .map_err(|err| err.name().to_owned())?;
   root.insert(
      &text_node(
         "Share this report only with someone helping debug. It contains no IDs, names, message \
          text or tokens.",
         TextStyle::Muted,
         101,
      )?,
      None,
   );
   let actions = Node::create(102, &Component::Row(stack(Space::Sm, Align::Center)))
      .map_err(|err| err.name().to_owned())?;
   actions.insert(&button("Copy report", Hook::Copy)?, None);
   actions.insert(&button("Refresh", Hook::Refresh)?, None);
   actions.insert(&button("Reset log", Hook::Reset)?, None);
   root.insert(&actions, None);
   let scroll = Node::create(
      0,
      &Component::Scroll(Scroll {
         max_height: None,
         columns:    1,
      }),
   )
   .map_err(|err| err.name().to_owned())?;
   let report = text_node(&build_report(), TextStyle::Code, 103)?;
   scroll.insert(&report, None);
   root.insert(&scroll, None);
   let mounted = open_page("Media Diagnostics", &root).map_err(|err| err.name().to_owned())?;
   PAGE.set(Some(Page {
      _mounted: mounted,
      report,
   }));
   Ok(())
}

fn define_settings() {
   settings::define(&[
      Spec {
         key:         FORCE_H264.to_owned(),
         title:       "Force H.264 / Opus stream codecs".to_owned(),
         description: Some(
            "Holds stream-codecs:H264:H264:opus:true while on. Test whether codec selection \
             changes screen-share or video-audio problems."
               .to_owned(),
         ),
         kind:        SettingKind::Switch(SwitchSpec {
            default: false,
            holds:   None,
         }),
      },
      Spec {
         key:         UNLOCK_QUALITY.to_owned(),
         title:       "Unlock stream quality".to_owned(),
         description: Some(
            "Holds unlock-stream-quality while on. Test whether this hook changes screen sharing."
               .to_owned(),
         ),
         kind:        SettingKind::Switch(SwitchSpec {
            default: false,
            holds:   None,
         }),
      },
      Spec {
         key:         SOUND_HOOK.to_owned(),
         title:       "Test app sound volume hook (100%)".to_owned(),
         description: Some(
            "Holds sound-volume-100 while on. If Discord's sounds disappear only with this on, \
             the volume hook is involved."
               .to_owned(),
         ),
         kind:        SettingKind::Switch(SwitchSpec {
            default: false,
            holds:   None,
         }),
      },
      Spec {
         key:         DISCORD_BUILD.to_owned(),
         title:       "Discord build version".to_owned(),
         description: Some(
            "Optional: type your installed Discord build (for example 2.0.101321). It is only \
             included in the report."
               .to_owned(),
         ),
         kind:        SettingKind::Text(String::new()),
      },
      Spec {
         key:         OPEN_REPORT.to_owned(),
         title:       "Open diagnostics report".to_owned(),
         description: Some(
            "Shows recent media, voice and stream events. The report contains no IDs, names, \
             message text or tokens."
               .to_owned(),
         ),
         kind:        SettingKind::Button(None),
      },
      Spec {
         key:         RESET_LOG.to_owned(),
         title:       "Reset diagnostic log".to_owned(),
         description: Some("Clears the event counts and recent events kept in memory.".to_owned()),
         kind:        SettingKind::Button(None),
      },
   ]);
}

struct MediaDiagnostics;

#[americium_sdk::plugin(
   tags: Hook,
   platform: "desktop",
   grants: [gateway],
   description: "Records media, voice and stream events locally to troubleshoot screen sharing and audio",
   version: "0.1.0",
   author: "HackVogel",
   unlisted: true,
   enabled: false,
)]
impl Plugin for MediaDiagnostics {
   async fn init() -> Result<(), String> {
      STARTED.set(now());
      define_settings();
      subscribe_all();
      apply_holds();
      Ok(())
   }

   async fn setting_changed(key: String, _value: SettingValue) {
      if matches!(key.as_str(), FORCE_H264 | UNLOCK_QUALITY | SOUND_HOOK) {
         apply_holds();
      }
      refresh_page();
   }

   async fn setting_pressed(key: String) {
      match key.as_str() {
         OPEN_REPORT => {
            if let Err(err) = show_page() {
               log_write(
                  Level::Warn,
                  &format!("media-diagnostics: could not open report: {err}"),
               );
               toast("Could not open the diagnostics report");
            }
         },
         RESET_LOG => {
            clear_log();
            refresh_page();
            toast("Cleared diagnostic log");
         },
         _ => {},
      }
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      let event = payload.event();
      let detail = describe(&payload.json());
      let elapsed = now().saturating_sub(STARTED.get());
      STATE.with_borrow_mut(|state| {
         *state.counts.entry(event.clone()).or_insert(0) += 1;
         if state.entries.len() >= MAX_ENTRIES {
            state.entries.remove(0);
         }
         state.entries.push(Entry {
            elapsed_ms: elapsed,
            event,
            detail,
         });
      });
      refresh_page();
   }

   async fn ui_event(tag: Hook, event: UiEvent, _place: Place) {
      if matches!(event, UiEvent::Dismissed) && tag == Hook::Root {
         PAGE.set(None);
         return;
      }
      if !matches!(event, UiEvent::Press) {
         return;
      }
      match tag {
         Hook::Copy => {
            let report = build_report();
            copy(&report);
            toast("Copied diagnostics report");
         },
         Hook::Refresh => {
            refresh_page();
            toast("Refreshed diagnostics report");
         },
         Hook::Reset => {
            clear_log();
            refresh_page();
            toast("Cleared diagnostic log");
         },
         Hook::Root | Hook::Events => {},
      }
   }
}
