use plugin_harness::scenario;

scenario!(copies_the_mention_of_the_person_the_menu_is_on, |app| {
   let user = app.user();
   let row = app.user_action();
   assert_eq!(row.label(), "Copy mention");

   row.press(user);

   assert_eq!(app.copied(), [format!("<@{}>", user.id())]);
});
