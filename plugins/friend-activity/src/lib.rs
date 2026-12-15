use std::{
   cell::RefCell,
   collections::{
      BTreeMap,
      BTreeSet,
      HashMap,
   },
};

use americium::plugin::{
   discord::{
      RequestError,
      get,
   },
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      defer,
      sleep,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   storage,
   stores::{
      Cell,
      Rows,
      sql,
   },
   ui::toast,
};
use americium_sdk::Event;

/// The relationship type of a friend in Phoenix's cache.
const FRIEND: u64 = 1;
/// No gateway event carries mutual friends, so each friend's profile is asked
/// for instead.
const DEFAULT_INTERVAL_MIN: f64 = 15.0;
const MIN_INTERVAL_MIN: f64 = 5.0;
const MAX_INTERVAL_MIN: f64 = 120.0;
/// Host `sleep` takes at most an hour, and slicing a wait also notices an
/// interval changed in settings.
const SLEEP_SLICE_MS: u64 = 60_000;
const MAX_SLEEP_MS: u64 = 3_600_000;
const MAX_COOLDOWN_MS: u64 = 86_400_000;
const NOT_READY_RETRY_MS: u32 = 15_000;
/// Far under Discord's per-user profile bucket, and slow enough that a sweep
/// of a few hundred friends takes minutes rather than seconds.
const PROFILE_GAP_MS: u32 = 250;
/// How often the loop notices that mutual friends were switched on.
const OFF_CHECK_MS: u32 = 15_000;
/// A first start can read the cache before Discord has filled it, so an empty
/// friend list is looked at again before the full interval.
const EMPTY_RETRY_MS: u32 = 60_000;
const MUTUALS: &str = "mutuals:";

#[derive(americium_sdk::Settings)]
struct Options {
   #[setting(
      key = "voice",
      title = "When a friend joins a voice channel",
      description = "A toast when a friend joins or moves to a voice channel or a call",
      default = true
   )]
   voice:    bool,
   #[setting(
      key = "mutual",
      title = "When a friend gets a new mutual friend",
      description = "Asks Discord for each friend's profile every few minutes. Off stops the \
                     checks",
      default = true
   )]
   mutual:   bool,
   #[setting(
      key = "interval",
      title = "Check every (minutes)",
      description = "How often to look for new mutual friends, from 5 to 120",
      default = 15.0
   )]
   interval: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, americium_sdk::Tag)]
enum Hook {
   Poll,
   Voice,
   RelationshipAdd,
   RelationshipUpdate,
   RelationshipRemove,
   Supplemental,
}

#[derive(Default)]
struct State {
   hooks:   Vec<Subscription>,
   /// Friends by id, with the name to toast.
   friends: HashMap<u64, String>,
   /// The channel each friend was last in, so a mute change is no join.
   calls:   HashMap<u64, u64>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::default();
}

/// What each account's last check found, so a new one can name the change.
#[derive(Default, americium_sdk::FromJson, americium_sdk::ToJson)]
struct Known {
   /// Each friend's mutual friends as of their last check.
   #[json(default)]
   friends: BTreeMap<String, Vec<String>>,
}

#[derive(americium_sdk::FromJson)]
struct Profile {
   #[json(default)]
   mutual_friends: Vec<Person>,
}

#[derive(americium_sdk::FromJson)]
struct Person {
   id:          String,
   username:    Option<String>,
   global_name: Option<String>,
}

#[derive(americium_sdk::FromJson)]
struct RateLimit {
   retry_after: f64,
}

enum Swept {
   Done,
   NotReady,
   /// Discord's cooldown in milliseconds.
   Limited(u64),
}

/// The id in a cache key, which Discord writes as plain digits or after a
/// `user:` prefix depending on the table.
fn plain(id: &str) -> Option<u64> {
   id.split(':').next_back()?.parse().ok()
}

/// The id at `key`, which Discord sends as a string.
fn id(json: &Value, key: &str) -> Option<u64> {
   json.get(key)?.unsigned()
}

fn name_of(username: Option<&str>, display: Option<&str>, id: u64) -> String {
   match (display, username) {
      (Some(display), _) if !display.is_empty() => display.to_owned(),
      (_, Some(username)) if !username.is_empty() => username.to_owned(),
      _ => format!("user {id}"),
   }
}

fn cell_opt(rows: &Rows, column: &str, row: usize) -> Option<String> {
   let index = rows.columns.iter().position(|name| name == column)?;
   match rows.rows.get(row)?.get(index)? {
      Cell::Text(text) => Some(text.clone()),
      Cell::Integer(value) => Some(value.to_string()),
      Cell::Real(value) => Some(value.to_string()),
      Cell::Blob(bytes) => String::from_utf8(bytes.clone()).ok(),
      _ => None,
   }
}

async fn read_friends() -> Result<HashMap<u64, String>, String> {
   let users = sql(
      "SELECT k, json_extract(CAST(v AS TEXT), '$.username') AS username, json_extract(CAST(v AS \
       TEXT), '$.global_name') AS global_name FROM users"
         .to_owned(),
      Vec::new(),
   )
   .await?;
   let mut names: HashMap<u64, String> = HashMap::new();
   for row in 0..users.rows.len() {
      let Some(user) = cell_opt(&users, "k", row).and_then(|key| plain(&key)) else {
         continue;
      };
      let username = cell_opt(&users, "username", row);
      let display = cell_opt(&users, "global_name", row);
      names.insert(user, name_of(username.as_deref(), display.as_deref(), user));
   }

   let rows = sql(
      "SELECT k, json_extract(CAST(v AS TEXT), '$.user_id') AS user_id, json_extract(CAST(v AS \
       TEXT), '$.id') AS id, json_extract(CAST(v AS TEXT), '$.type') AS type FROM relationships"
         .to_owned(),
      Vec::new(),
   )
   .await?;
   let mut friends = HashMap::new();
   for row in 0..rows.rows.len() {
      if cell_opt(&rows, "type", row).as_deref() != Some("1") {
         continue;
      }
      let Some(friend) = cell_opt(&rows, "user_id", row)
         .or_else(|| cell_opt(&rows, "id", row))
         .or_else(|| cell_opt(&rows, "k", row))
         .and_then(|text| plain(&text))
      else {
         continue;
      };
      let name = names
         .get(&friend)
         .cloned()
         .unwrap_or_else(|| format!("user {friend}"));
      friends.insert(friend, name);
   }
   Ok(friends)
}

async fn refresh() -> Result<(), String> {
   let friends = read_friends().await?;
   STATE.with_borrow_mut(|state| state.friends = friends);
   Ok(())
}

async fn cached(query: &str, arg: String) -> Option<String> {
   let rows = sql(query.to_owned(), vec![arg]).await.ok()?;
   cell_opt(&rows, "name", 0).filter(|name| !name.is_empty())
}

/// Where a voice state put its user, as far as the cache names it.
async fn place(guild: Option<u64>, channel: u64) -> String {
   let Some(guild) = guild else {
      return "a call".to_owned();
   };
   let channel = cached(
      "SELECT json_extract(CAST(v AS TEXT), '$.name') AS name FROM channels WHERE k LIKE ? LIMIT 1",
      format!("%:{channel:020}"),
   )
   .await;
   let guild = cached(
      "SELECT json_extract(CAST(v AS TEXT), '$.properties.name') AS name FROM guilds WHERE k = ? \
       LIMIT 1",
      format!("{guild:020}"),
   )
   .await;
   match (channel, guild) {
      (Some(channel), Some(guild)) => format!("#{channel} in {guild}"),
      (Some(channel), None) => format!("#{channel}"),
      (None, Some(guild)) => format!("a voice channel in {guild}"),
      (None, None) => "a voice channel".to_owned(),
   }
}

async fn joined(json: &Value) {
   let Some(user) = id(json, "user_id") else {
      return;
   };
   if current_user() == Some(user) {
      return;
   }
   let Some(name) = STATE.with_borrow(|state| state.friends.get(&user).cloned()) else {
      return;
   };
   let Some(channel) = id(json, "channel_id") else {
      STATE.with_borrow_mut(|state| {
         state.calls.remove(&user);
      });
      return;
   };
   let entered = STATE.with_borrow_mut(|state| state.calls.insert(user, channel) != Some(channel));
   if !entered || !Options::load().voice {
      return;
   }
   let place = place(id(json, "guild_id"), channel).await;
   toast(&format!("{name} joined {place}"));
}

#[expect(
   clippy::cast_possible_truncation,
   clippy::cast_sign_loss,
   reason = "clamped to 5 to 120 minutes"
)]
fn interval_ms(minutes: f64) -> u64 {
   let clamped = if minutes.is_finite() {
      minutes.clamp(MIN_INTERVAL_MIN, MAX_INTERVAL_MIN)
   } else {
      DEFAULT_INTERVAL_MIN
   };
   (clamped * 60_000.0) as u64
}

#[expect(
   clippy::cast_possible_truncation,
   clippy::cast_sign_loss,
   reason = "clamped to 0..=MAX_COOLDOWN_MS"
)]
fn cooldown_ms(retry_after: f64) -> u64 {
   if !retry_after.is_finite() || retry_after <= 0.0 {
      return 0;
   }
   (retry_after * 1000.0).ceil().min(MAX_COOLDOWN_MS as f64) as u64
}

async fn sleep_chunks(mut remaining: u64, slice: u64) {
   while remaining > 0 {
      let step = remaining.min(slice);
      #[expect(clippy::cast_possible_truncation, reason = "a slice fits in u32")]
      sleep(step as u32).await;
      remaining -= step;
   }
}

async fn wait_interval() {
   let mut elapsed = 0u64;
   loop {
      let target = interval_ms(Options::load().interval);
      let Some(remaining) = target.checked_sub(elapsed).filter(|&left| left > 0) else {
         break;
      };
      let step = remaining.min(SLEEP_SLICE_MS);
      sleep(step as u32).await;
      elapsed += step;
   }
}

async fn sweep() -> Swept {
   let Some(me) = current_user() else {
      return Swept::NotReady;
   };
   let friends = match read_friends().await {
      Ok(friends) => friends,
      Err(err) => {
         write(
            Level::Warn,
            &format!("friend-activity: reading the cache: {err}"),
         );
         return Swept::Done;
      },
   };
   STATE.with_borrow_mut(|state| state.friends = friends.clone());
   let key = format!("{MUTUALS}{me}");
   let mut known = storage::get(&key)
      .and_then(|text| Known::parse(&text))
      .unwrap_or_default();
   // A removed friend's set would be stale if they were added back, so only
   // friends still on the list keep theirs.
   let current = friends
      .keys()
      .map(ToString::to_string)
      .collect::<BTreeSet<_>>();
   known.friends.retain(|friend, _| current.contains(friend));
   // A friend new to the list is friends with everyone already on it, so this
   // sweep only records them rather than toasting once for each such friend.
   let grew = friends
      .keys()
      .any(|friend| !known.friends.contains_key(&friend.to_string()));
   let mut ids = friends.keys().copied().collect::<Vec<_>>();
   ids.sort_unstable();
   for (index, friend) in ids.into_iter().enumerate() {
      if index > 0 {
         sleep(PROFILE_GAP_MS).await;
      }
      let name = friends
         .get(&friend)
         .cloned()
         .unwrap_or_else(|| format!("user {friend}"));
      let path =
         format!("/users/{friend}/profile?with_mutual_friends=true&with_mutual_guilds=false");
      let response = match get(path).await {
         Ok(response) => response,
         Err(RequestError::NoSessionYet) => return Swept::NotReady,
         Err(err) => {
            write(
               Level::Warn,
               &format!("friend-activity: asking for a profile: {err:?}"),
            );
            continue;
         },
      };
      if response.status == 429 {
         let cooldown =
            RateLimit::parse(&response.body).map_or(0, |limit| cooldown_ms(limit.retry_after));
         write(Level::Warn, "friend-activity: rate limited");
         return Swept::Limited(cooldown);
      }
      if response.status != 200 {
         write(
            Level::Warn,
            &format!(
               "friend-activity: a profile answered HTTP {}",
               response.status
            ),
         );
         continue;
      }
      let Some(profile) = Profile::parse(&response.body) else {
         write(Level::Warn, "friend-activity: unexpected profile body");
         continue;
      };
      // An account switch during the request leaves a reply for the last one.
      if current_user() != Some(me) {
         return Swept::NotReady;
      }
      let friend_key = friend.to_string();
      let previous = known.friends.get(&friend_key);
      let mut current = BTreeSet::new();
      for person in &profile.mutual_friends {
         let Some(mutual) = plain(&person.id) else {
            continue;
         };
         let mutual_key = mutual.to_string();
         if !grew
            && previous.is_some_and(|previous| !previous.iter().any(|known| known == &mutual_key))
         {
            let other = name_of(
               person.username.as_deref(),
               person.global_name.as_deref(),
               mutual,
            );
            toast(&format!("{name} and {other} are now friends"));
         }
         current.insert(mutual_key);
      }
      known
         .friends
         .insert(friend_key, current.into_iter().collect());
      if let Err(err) = storage::set(&key, &known.to_json()) {
         write(Level::Warn, &format!("friend-activity: saving: {err:?}"));
      }
   }
   Swept::Done
}

async fn poll() {
   loop {
      if !Options::load().mutual {
         sleep(OFF_CHECK_MS).await;
         continue;
      }
      match sweep().await {
         Swept::Done => {
            let empty = STATE.with_borrow(|state| state.friends.is_empty());
            if empty {
               sleep(EMPTY_RETRY_MS).await;
            } else {
               wait_interval().await;
            }
         },
         Swept::NotReady => sleep(NOT_READY_RETRY_MS).await,
         Swept::Limited(cooldown) => {
            let wait = cooldown.max(interval_ms(Options::load().interval));
            sleep_chunks(wait, MAX_SLEEP_MS).await;
         },
      }
   }
}

fn removed(user: u64) {
   STATE.with_borrow_mut(|state| {
      state.friends.remove(&user);
      state.calls.remove(&user);
   });
}

struct FriendActivity;

#[americium_sdk::plugin(
   tags: Hook,
   settings: Options,
   grants: [gateway, discord_read],
   description: "Toasts when a friend joins a voice channel, and when a friend gets a new mutual \
                 friend",
   version: "0.1.1",
   author: "americium",
)]
impl Plugin for FriendActivity {
   async fn init() -> Result<(), String> {
      let all = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      let mut hooks = vec![subscribe(
         Hook::Voice.into(),
         Event::VoiceStateUpdate.name(),
         all,
      )?];
      // The rest only keep the friend list current, and some builds lack them.
      for (hook, event) in [
         (Hook::RelationshipAdd, Event::RelationshipAdd.name()),
         (Hook::RelationshipUpdate, Event::RelationshipUpdate.name()),
         (Hook::RelationshipRemove, Event::RelationshipRemove.name()),
         (Hook::Supplemental, Event::ReadySupplemental.name()),
      ] {
         match subscribe(hook.into(), event, all) {
            Ok(subscription) => hooks.push(subscription),
            Err(err) => {
               write(
                  Level::Warn,
                  &format!("friend-activity: {event} is not tracked: {err:?}"),
               )
            },
         }
      }
      if let Err(err) = refresh().await {
         write(
            Level::Warn,
            &format!("friend-activity: reading the cache: {err}"),
         );
      }
      STATE.with_borrow_mut(|state| state.hooks = hooks);
      defer(Hook::Poll.into(), 0);
      Ok(())
   }

   async fn deferred(_tag: Hook, _id: u64) {
      poll().await;
   }

   async fn gateway_event(tag: Hook, payload: &Payload) {
      let json = payload.json();
      match tag {
         Hook::Voice => joined(&json).await,
         Hook::RelationshipAdd | Hook::RelationshipUpdate => {
            let Some(user) = id(&json, "id") else {
               return;
            };
            match id(&json, "type") {
               Some(FRIEND) => {
                  let name = json
                     .get("user")
                     .map(|object| {
                        name_of(
                           object
                              .get("username")
                              .and_then(|value| value.text())
                              .as_deref(),
                           object
                              .get("global_name")
                              .and_then(|value| value.text())
                              .as_deref(),
                           user,
                        )
                     })
                     .or_else(|| STATE.with_borrow(|state| state.friends.get(&user).cloned()))
                     .unwrap_or_else(|| format!("user {user}"));
                  STATE.with_borrow_mut(|state| {
                     state.friends.insert(user, name);
                  });
               },
               // An update without a type leaves the friend as they were.
               Some(_) => removed(user),
               None => {},
            }
         },
         Hook::RelationshipRemove => {
            if let Some(user) = id(&json, "id") {
               removed(user);
            }
         },
         Hook::Supplemental => {
            if let Err(err) = refresh().await {
               write(
                  Level::Warn,
                  &format!("friend-activity: reading the cache: {err}"),
               );
            }
         },
         Hook::Poll => {},
      }
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Mutual)
         && options.mutual
         && let Some(me) = current_user()
      {
         // While the switch was off the stored sets went stale, so the next
         // sweep records everything again rather than toasting all at once.
         let _ = storage::set(&format!("{MUTUALS}{me}"), "{}");
      }
   }

   async fn account_switched(_user: u64) {
      STATE.with_borrow_mut(|state| {
         state.friends.clear();
         state.calls.clear();
      });
      if let Err(err) = refresh().await {
         write(
            Level::Warn,
            &format!("friend-activity: reading the cache: {err}"),
         );
      }
   }
}
