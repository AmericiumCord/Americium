use plugin_harness::scenario;

scenario!(unindents_a_code_block, |app| {
   assert_eq!(
      app.send("```rust\n    let x = 1;\n    if x > 0 {\n        x\n    }\n```")
         .as_deref(),
      Some("```rust\nlet x = 1;\nif x > 0 {\n    x\n}\n```")
   );
});

scenario!(leaves_inline_code_and_text_alone, |app| {
   assert_eq!(
      app.send("    keep this and `    that`").as_deref(),
      Some("    keep this and `    that`")
   );
});

scenario!(counts_tabs_as_four_spaces, |app| {
   assert_eq!(
      app.send("```\n\tlet x = 1;\n\tlet y = 2;\n```").as_deref(),
      Some("```\nlet x = 1;\nlet y = 2;\n```")
   );
});
