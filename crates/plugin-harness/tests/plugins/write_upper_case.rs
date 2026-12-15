use plugin_harness::scenario;

scenario!(capitalizes_the_start_of_each_sentence, |app| {
   assert_eq!(
      app.send("hello there. how are you? fine! and you").as_deref(),
      Some("Hello there. How are you? Fine! And you")
   );
});

scenario!(leaves_a_sentence_starting_with_a_blocked_word, |app| {
   assert_eq!(app.send("ok then. http works").as_deref(), Some("ok then. http works"));
});

scenario!(honors_changed_blocked_words, |app| {
   app.setting("blockedWords").text("lol");

   assert_eq!(app.send("lol no. maybe yes").as_deref(), Some("lol no. Maybe yes"));
});

scenario!(starts_a_new_sentence_on_a_new_line, |app| {
   assert_eq!(app.send("first line\nsecond line").as_deref(), Some("First line\nSecond line"));
});
