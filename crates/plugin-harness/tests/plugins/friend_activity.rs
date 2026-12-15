use plugin_harness::{
   Change,
   scenario,
};

/// The channel a friend joins in these tests.
const CHANNEL: u64 = 900;

scenario!(toasts_when_a_friend_joins_a_call, |app| {
   let friend = app.user();
   friend.befriend();
   app.restart();

   app.change(Change::Voice {
      user:    friend.id(),
      channel: Some(CHANNEL),
   });

   assert_eq!(app.toasts(), [format!(
      "{} joined a call",
      friend.username()
   )]);
});

scenario!(says_nothing_when_a_friend_leaves_or_mutes, |app| {
   let friend = app.user();
   friend.befriend();
   app.restart();

   app.change(Change::Voice {
      user:    friend.id(),
      channel: Some(CHANNEL),
   });
   app.change(Change::VoiceMuted {
      user:    friend.id(),
      channel: CHANNEL,
   });
   assert_eq!(app.toasts().len(), 1);

   app.change(Change::Voice {
      user:    friend.id(),
      channel: None,
   });
   assert_eq!(app.toasts().len(), 1);

   app.change(Change::Voice {
      user:    friend.id(),
      channel: Some(CHANNEL + 1),
   });
   assert_eq!(app.toasts().len(), 2);
});

scenario!(names_a_friend_by_their_display_name, |app| {
   let friend = app.user();
   friend.display_name("Ann");
   friend.befriend();
   app.restart();

   app.change(Change::Voice {
      user:    friend.id(),
      channel: Some(CHANNEL),
   });

   assert_eq!(app.toasts(), ["Ann joined a call"]);
});

scenario!(says_nothing_for_someone_who_is_no_friend, |app| {
   let stranger = app.user();

   app.change(Change::Voice {
      user:    stranger.id(),
      channel: Some(CHANNEL),
   });

   assert!(app.toasts().is_empty());
});

scenario!(says_nothing_when_voice_turns_are_off, |app| {
   let friend = app.user();
   friend.befriend();
   app.setting("voice").switch(false);
   app.restart();

   app.change(Change::Voice {
      user:    friend.id(),
      channel: Some(CHANNEL),
   });

   assert!(app.toasts().is_empty());
});

scenario!(records_the_first_sweep_without_toasting, |app| {
   let friend = app.user();
   friend.befriend();
   let known = app.user();
   app.mutual_friends(friend.id(), &[known.id()]);

   app.restart();

   assert!(app.toasts().is_empty());
});

scenario!(names_a_new_mutual_friend_once, |app| {
   let friend = app.user();
   friend.befriend();
   let known = app.user();
   app.mutual_friends(friend.id(), &[known.id()]);
   app.restart();

   let fresh = app.user();
   app.mutual_friends(friend.id(), &[known.id(), fresh.id()]);
   app.restart();

   assert_eq!(app.toasts(), [format!(
      "{} and {} are now friends",
      friend.username(),
      fresh.username()
   )]);

   app.restart();
   assert_eq!(app.toasts().len(), 1);
});

scenario!(says_nothing_when_a_mutual_friend_goes, |app| {
   let friend = app.user();
   friend.befriend();
   let (known, gone) = (app.user(), app.user());
   app.mutual_friends(friend.id(), &[known.id(), gone.id()]);
   app.restart();

   app.mutual_friends(friend.id(), &[known.id()]);
   app.restart();

   assert!(app.toasts().is_empty());
});

scenario!(asks_for_no_profiles_while_mutual_friends_are_off, |app| {
   let friend = app.user();
   friend.befriend();
   app.setting("mutual").switch(false);
   app.restart();

   assert!(app.requests().is_empty());
});

scenario!(
   records_from_scratch_when_mutual_friends_come_back_on,
   |app| {
      let friend = app.user();
      friend.befriend();
      let known = app.user();
      app.mutual_friends(friend.id(), &[known.id()]);
      app.restart();

      app.setting("mutual").switch(false);
      let fresh = app.user();
      app.mutual_friends(friend.id(), &[known.id(), fresh.id()]);
      app.setting("mutual").switch(true);
      app.restart();

      assert!(app.toasts().is_empty());
   }
);
