use serde_json::{Value, json};

use super::*;

/// A fixed-seed generator, so a failing file can be replayed from its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 =
            self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }
}

const BRIDGE: &str =
    "/Users/someone/Library/Application Support/app.leo1oel.lattice/bin/lattice-mcp-bridge";

fn entry() -> Value {
    json!({ "command": BRIDGE, "args": [] })
}

/// What other programs' entries look like: strings with braces, commas and
/// escaped quotes in them, which a scanner that counts characters would
/// mistake for structure.
fn other_value(rng: &mut Rng, indent: &str, unit: &str) -> String {
    match rng.below(4) {
        0 => format!(
            "{{\n{indent}{unit}\"command\": \"npx\",\n{indent}{unit}\"args\": [\"-y\", \"a,}}{{b\", \"say \\\"hi\\\"\"]\n{indent}}}"
        ),
        1 => "{}".to_string(),
        2 => format!("{{ \"url\": \"https://example.com/mcp\", \"n\": {} }}", rng.below(100)),
        _ => "\"text, with } braces\"".to_string(),
    }
}

/// A config file that already holds the servers object, in one of the shapes
/// real files take: the indent a tool uses, entries before and after, other
/// top-level keys, comments, a trailing comma, a final newline or none, or
/// the whole object on one line. `comments` is off for the serde-comparable
/// files.
fn generated(seed: u64, servers: &str, comments: bool) -> String {
    let mut rng = Rng(seed);
    let unit = ["  ", "    ", "\t"][rng.below(3) as usize];
    let count = rng.below(4);
    if count > 0 && rng.chance(5) {
        let members: Vec<String> =
            (0..count).map(|n| format!("\"s{n}\": {{\"command\": \"x{n}\"}}")).collect();
        return format!("{{\"{servers}\": {{{}}}}}", members.join(", "));
    }
    let trailing_comma = comments && rng.chance(3);
    let mut text = String::from("{\n");
    if comments && rng.chance(2) {
        text += &format!("{unit}// a comment before everything\n");
    }
    if rng.chance(2) {
        text += &format!("{unit}\"theme\": \"One Dark\",\n");
    }
    if count == 0 {
        // An empty object in the shapes people leave one: tight, spaced, on
        // two lines, or holding only a comment.
        let empty = match if comments { rng.below(4) } else { 0 } {
            0 => "{}".to_string(),
            1 => "{ }".to_string(),
            2 => format!("{{\n{unit}}}"),
            _ => format!("{{ // none yet\n{unit}}}"),
        };
        text += &format!("{unit}\"{servers}\": {empty}");
    } else {
        text += &format!("{unit}\"{servers}\": {{\n");
        for n in 0..count {
            let inner = format!("{unit}{unit}");
            text += &format!("{inner}\"s{n}\": {}", other_value(&mut rng, &inner, unit));
            if n + 1 < count || trailing_comma {
                text += ",";
            }
            if comments && rng.chance(3) {
                text += " // note";
            }
            text += "\n";
        }
        text += &format!("{unit}}}");
    }
    if rng.chance(2) {
        text += &format!(",\n{unit}\"vim_mode\": true\n");
    } else {
        text += "\n";
    }
    text += "}";
    let text = if rng.chance(4) { text } else { text + "\n" };
    // A file written on Windows, or by a tool that does.
    if rng.chance(5) { text.replace('\n', "\r\n") } else { text }
}

/// Whether `after` is `before` with one run of bytes put in.
fn one_insertion(before: &str, after: &str) -> bool {
    let prefix = before.bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
    let limit = before.len() - prefix;
    let suffix = before
        .bytes()
        .rev()
        .zip(after.bytes().rev())
        .take(limit)
        .take_while(|(a, b)| a == b)
        .count();
    prefix + suffix >= before.len() && after.len() > before.len()
}

fn without_lattice(mut value: Value, servers: &str) -> Value {
    if let Some(object) = value.get_mut(servers).and_then(Value::as_object_mut) {
        object.remove("lattice");
    }
    value
}

// Rule 1, from the plan's two rules: connecting changes nothing but the
// lattice entry. Over 600 generated files, the result is the file with one run
// of bytes put in, and (for files serde reads) every other key and entry is the
// same value.
#[test]
fn connecting_only_puts_the_lattice_entry_in() {
    for seed in 0..600 {
        let servers = if seed % 2 == 0 { "mcpServers" } else { "context_servers" };
        let before = generated(seed, servers, seed % 3 != 0);
        let after = json_set(&before, servers, "lattice", &entry()).unwrap();
        assert!(one_insertion(&before, &after), "seed {seed}:\n{before}\n---\n{after}");
        if let Ok(parsed_before) = serde_json::from_str::<Value>(&before) {
            let parsed: Value = serde_json::from_str(&after).unwrap_or_else(|error| {
                panic!("seed {seed}: {error}\n{after}");
            });
            assert_eq!(parsed[servers]["lattice"], entry(), "seed {seed}");
            assert_eq!(without_lattice(parsed, servers), parsed_before, "seed {seed}");
        }
        assert_eq!(
            json_command(&after, servers, "lattice").as_deref(),
            Some(BRIDGE),
            "seed {seed}"
        );
    }
}

// Rule 2: connecting twice is connecting once, and connecting then removing
// gives the file back byte for byte, comments, indent and final newline included.
#[test]
fn connecting_twice_is_once_and_removing_restores_the_file() {
    for seed in 0..600 {
        let servers = if seed % 2 == 0 { "mcpServers" } else { "context_servers" };
        let before = generated(seed, servers, seed % 3 != 0);
        let once = json_set(&before, servers, "lattice", &entry()).unwrap();
        let twice = json_set(&once, servers, "lattice", &entry()).unwrap();
        assert_eq!(twice, once, "seed {seed}");
        let restored = json_remove(&once, servers, "lattice").unwrap();
        assert_eq!(restored, before, "seed {seed}:\n{once}");
    }
}

// Removing takes the entry from wherever the writer or another tool left it
// (first, middle, last, with comments between), and only it.
#[test]
fn removing_an_entry_in_any_position_leaves_the_rest() {
    let others = [
        r#""a": {"command": "a"}"#,
        r#""b": {"command": "b", "args": ["x,y"]}"#,
        r#""c": {"command": "c"}"#,
    ];
    for position in 0..=3 {
        for trailing in [false, true] {
            for line in ["\n    ", " "] {
                let mut members: Vec<String> = others.iter().map(|m| m.to_string()).collect();
                members.insert(position, r#""lattice": {"command": "/old/path"}"#.to_string());
                let close = if line == " " { " " } else { "\n  " };
                let build = |comma: &str| {
                    format!(
                        "{{\"mcpServers\": {{{line}{}{comma}{close}}}, \"other\": [1, 2]}}\n",
                        members.join(&format!(",{line}"))
                    )
                };
                let text = build(if trailing { "," } else { "" });
                let removed = json_remove(&text, "mcpServers", "lattice").unwrap();
                // serde reads no trailing comma, so the comparison is made on
                // the file without it.
                let expected: Value = serde_json::from_str(&build("")).unwrap();
                let plain = removed.replacen(&format!(",{close}}}"), &format!("{close}}}"), 1);
                let got: Value = serde_json::from_str(&plain).unwrap_or_else(|error| {
                    panic!("{error}\n{text}\n--\n{removed}");
                });
                assert_eq!(got, without_lattice(expected, "mcpServers"), "{text}\n--\n{removed}");
                assert!(!removed.contains("lattice"), "{removed}");
                assert!(
                    text.len() - removed.len()
                        <= r#""lattice": {"command": "/old/path"},"#.len() + 6
                );
            }
        }
    }
}

// Shapes the generators cannot reach by chance: the only entry is ours and
// has a trailing comma, and a Goose file in Windows line endings.
#[test]
fn a_lone_entry_with_a_trailing_comma_leaves_an_empty_object() {
    for text in [
        "{\"mcpServers\": {\"lattice\": {\"command\": \"x\"},}}\n",
        "{\n  \"mcpServers\": {\n    \"lattice\": {\"command\": \"x\"},\n  }\n}\n",
    ] {
        let removed = json_remove(text, "mcpServers", "lattice").unwrap();
        let parsed: Value =
            serde_json::from_str(&removed).unwrap_or_else(|error| panic!("{error}\n{removed}"));
        assert_eq!(parsed, json!({ "mcpServers": {} }), "{removed}");
    }
}

#[test]
fn a_goose_file_in_windows_line_endings_stays_in_them() {
    let before = "extensions:\r\n  dev:\r\n    cmd: \"x\"\r\n";
    let once = yaml_set(before, "extensions", "lattice", BRIDGE).unwrap();
    assert!(!once.replace("\r\n", "").contains('\n'), "{once:?}");
    assert_eq!(yaml_remove(&once, "extensions", "lattice").unwrap(), before);
}

#[test]
fn a_codex_table_gets_the_variable_it_must_hand_on_once() {
    let text = "model = \"x\"\n[mcp_servers.lattice]\ncommand = \"/b\"\n";
    let once = toml_pass_env(text, "mcp_servers.lattice", "LATTICE_AGENT_PANEL");
    assert_eq!(
        once,
        "model = \"x\"\n[mcp_servers.lattice]\nenv_vars = [\"LATTICE_AGENT_PANEL\"]\ncommand = \"/b\"\n"
    );
    assert_eq!(toml_pass_env(&once, "mcp_servers.lattice", "LATTICE_AGENT_PANEL"), once);
    assert_eq!(toml_pass_env(text, "mcp_servers.none", "X"), text);
}

#[test]
fn a_comment_between_entries_is_kept_when_the_entry_after_it_goes() {
    let text = "{\n  \"mcpServers\": {\n    \"a\": {},\n    // mine\n    \"lattice\": {}\n  }\n}\n";
    let removed = json_remove(text, "mcpServers", "lattice").unwrap();
    assert!(removed.contains("// mine"), "{removed}");
    assert!(removed.contains("\"a\": {}"), "{removed}");
    assert!(!removed.contains("lattice"), "{removed}");
}

#[test]
fn a_file_with_no_servers_object_gets_one_and_a_missing_file_is_made() {
    let made = json_set("", "mcpServers", "lattice", &entry()).unwrap();
    let parsed: Value = serde_json::from_str(&made).unwrap();
    assert_eq!(parsed["mcpServers"]["lattice"], entry());
    let added = json_set("{\n  \"theme\": \"x\"\n}\n", "mcpServers", "lattice", &entry()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&added).unwrap(),
        json!({ "theme": "x", "mcpServers": { "lattice": entry() } })
    );
    assert!(added.starts_with("{\n  \"theme\": \"x\",\n  \"mcpServers\""), "{added}");
}

#[test]
fn a_file_that_is_not_json_is_refused_untouched() {
    for bad in
        ["not json", "{ \"mcpServers\": ", "[1, 2]", "{\"a\": 1} trailing", "{\"mcpServers\": []}"]
    {
        assert!(json_set(bad, "mcpServers", "lattice", &entry()).is_err(), "{bad}");
    }
}

#[test]
fn the_command_a_json_entry_runs_reads_back() {
    let text = r#"{"mcp": {"lattice": {"type": "local", "command": ["/b/bridge", "x"]}}}"#;
    assert_eq!(json_command(text, "mcp", "lattice").as_deref(), Some("/b/bridge"));
    assert_eq!(json_command(text, "mcp", "other"), None);
}

#[test]
fn a_codex_table_reads_back() {
    let text = "model = \"x\"\n\n[mcp_servers.other]\ncommand = \"o\"\n\n[mcp_servers.lattice]\ncommand = \"/b/bridge\"\nargs = []\n";
    assert_eq!(toml_command(text, "mcp_servers.lattice").as_deref(), Some("/b/bridge"));
    assert_eq!(toml_command(text, "mcp_servers.none"), None);
}

fn goose(seed: u64) -> String {
    let mut rng = Rng(seed);
    let mut text = String::new();
    if rng.chance(2) {
        text += "GOOSE_PROVIDER: openai\n# a comment\n";
    }
    text += "extensions:\n";
    for n in 0..rng.below(4) {
        text += &format!("  dev{n}:\n    enabled: true\n    cmd: \"x{n}\"\n");
        if rng.chance(3) {
            text += "\n";
        }
    }
    if rng.chance(2) {
        text += "GOOSE_MODE: auto\n";
    }
    if rng.chance(4) {
        text.truncate(text.trim_end().len());
    }
    text
}

// The same two rules for Goose's YAML file.
#[test]
fn goose_entries_follow_the_same_rules() {
    for seed in 0..300 {
        let before = goose(seed);
        let once = yaml_set(&before, "extensions", "lattice", BRIDGE).unwrap();
        assert!(one_insertion(&before, &once), "seed {seed}:\n{before}\n--\n{once}");
        assert_eq!(yaml_command(&once, "extensions", "lattice").as_deref(), Some(BRIDGE));
        assert_eq!(yaml_set(&once, "extensions", "lattice", BRIDGE).unwrap(), once, "seed {seed}");
        let restored = yaml_remove(&once, "extensions", "lattice").unwrap();
        assert_eq!(restored, before, "seed {seed}:\n{once}");
    }
}

#[test]
fn a_goose_file_without_extensions_gets_the_block_at_its_end() {
    let added = yaml_set("GOOSE_PROVIDER: x", "extensions", "lattice", BRIDGE).unwrap();
    assert!(added.starts_with("GOOSE_PROVIDER: x\nextensions:\n  lattice:\n"), "{added}");
}
