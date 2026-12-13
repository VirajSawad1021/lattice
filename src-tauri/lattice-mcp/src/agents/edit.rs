//! Edits of the config files agents keep their MCP servers in, made on the
//! text itself.
//!
//! These files are the writer's and the agent's own: a JSON file with
//! comments (Zed's settings), a YAML file (Goose), a file the agent rewrites
//! while it runs. Parsing one and writing it back would reformat it, drop its
//! comments and reorder it, so the edits here find the one entry named
//! `lattice` by position and insert or delete only that. Two rules hold for
//! every file these functions accept, and the tests below check them over
//! generated files:
//!
//! 1. Connecting only inserts the entry (or replaces its own value when it is
//!    already there) and removing only deletes it: every other byte stays.
//! 2. Connecting twice is connecting once, and removing right after
//!    connecting gives the file back, for a file that already holds the
//!    servers object (a file without it gets one, which removing leaves
//!    empty).
//!
//! A file that is not valid JSON (comments and trailing commas allowed) or
//! not shaped as expected is refused untouched, so a caller can show the
//! writer a snippet to paste instead.

use serde_json::Value;

/// One member of a JSON object, as byte offsets into the text.
#[derive(Debug, Clone)]
struct Member {
    key: String,
    /// Where the key's opening quote is.
    start: usize,
    /// Where the value starts, and where it ends (exclusive).
    value_start: usize,
    end: usize,
    /// The comma that follows this member, if any.
    comma: Option<usize>,
}

#[derive(Debug, Clone)]
struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

struct Parser<'a> {
    text: &'a str,
}

impl Parser<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    /// Past whitespace and `//` and `/* */` comments.
    fn skip(&self, mut at: usize) -> Result<usize, String> {
        loop {
            match self.byte(at) {
                Some(b' ' | b'\t' | b'\n' | b'\r') => at += 1,
                Some(b'/') if self.byte(at + 1) == Some(b'/') => {
                    while self.byte(at).is_some_and(|byte| byte != b'\n') {
                        at += 1;
                    }
                }
                Some(b'/') if self.byte(at + 1) == Some(b'*') => {
                    let rest = &self.text[at + 2..];
                    let close = rest.find("*/").ok_or("A comment is never closed.")?;
                    at += 2 + close + 2;
                }
                _ => return Ok(at),
            }
        }
    }

    /// A string starting at `at`: its decoded text and the offset after it.
    fn string(&self, at: usize) -> Result<(String, usize), String> {
        let mut index = at + 1;
        let mut out = Vec::new();
        loop {
            match self.byte(index) {
                None => return Err("A string is never closed.".into()),
                Some(b'"') => break,
                Some(b'\\') => {
                    let next = self.byte(index + 1).ok_or("A string is never closed.")?;
                    out.push(b'\\');
                    out.push(next);
                    index += 2;
                }
                Some(byte) => {
                    out.push(byte);
                    index += 1;
                }
            }
        }
        let raw = String::from_utf8_lossy(&out);
        let decoded = serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or_default();
        Ok((decoded, index + 1))
    }

    /// The end of the value starting at `at`.
    fn value_end(&self, at: usize) -> Result<usize, String> {
        match self.byte(at) {
            Some(b'{') => Ok(self.object(at)?.close + 1),
            Some(b'[') => {
                let mut index = self.skip(at + 1)?;
                loop {
                    match self.byte(index) {
                        Some(b']') => return Ok(index + 1),
                        Some(b',') => index = self.skip(index + 1)?,
                        Some(_) => index = self.skip(self.value_end(index)?)?,
                        None => return Err("An array is never closed.".into()),
                    }
                }
            }
            Some(b'"') => Ok(self.string(at)?.1),
            Some(_) => {
                let mut index = at;
                while self.byte(index).is_some_and(|byte| {
                    !matches!(byte, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r' | b'/')
                }) {
                    index += 1;
                }
                if index == at { Err("A value is missing.".into()) } else { Ok(index) }
            }
            None => Err("The file ends inside a value.".into()),
        }
    }

    fn object(&self, at: usize) -> Result<Object, String> {
        if self.byte(at) != Some(b'{') {
            return Err("Expected an object.".into());
        }
        let mut members: Vec<Member> = Vec::new();
        let mut index = self.skip(at + 1)?;
        loop {
            match self.byte(index) {
                Some(b'}') => {
                    return Ok(Object { open: at, close: index, members });
                }
                Some(b'"') => {
                    let (key, after) = self.string(index)?;
                    let colon = self.skip(after)?;
                    if self.byte(colon) != Some(b':') {
                        return Err("A key has no value.".into());
                    }
                    let value_start = self.skip(colon + 1)?;
                    let end = self.value_end(value_start)?;
                    members.push(Member { key, start: index, value_start, end, comma: None });
                    index = self.skip(end)?;
                    match self.byte(index) {
                        Some(b',') => {
                            if let Some(last) = members.last_mut() {
                                last.comma = Some(index);
                            }
                            index = self.skip(index + 1)?;
                        }
                        Some(b'}') => {}
                        _ => return Err("Expected a comma or the end of an object.".into()),
                    }
                }
                _ => return Err("Expected a key or the end of an object.".into()),
            }
        }
    }

    /// The text's top-level object, with nothing but comments after it.
    fn root(&self) -> Result<Object, String> {
        let start = self.skip(0)?;
        let root = self.object(start)?;
        if self.skip(root.close + 1)? != self.text.len() {
            return Err("There is more after the top-level object.".into());
        }
        Ok(root)
    }
}

/// The whitespace that starts the line `at` is on.
fn line_indent(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let width = text[start..].bytes().take_while(|byte| matches!(byte, b' ' | b'\t')).count();
    &text[start..start + width]
}

/// Whether `at` is the first thing on its line.
fn starts_line(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    text[start..at].bytes().all(|byte| matches!(byte, b' ' | b'\t'))
}

/// One indent step: the first indented line's whitespace, or two spaces.
fn indent_unit(text: &str) -> String {
    text.lines()
        .find_map(|line| {
            let width = line.bytes().take_while(|byte| matches!(byte, b' ' | b'\t')).count();
            (width > 0 && width < line.len()).then(|| line[..width].to_string())
        })
        .unwrap_or_else(|| "  ".to_string())
}

/// `value` pretty-printed for a line indented by `indent`, one step being
/// `unit`.
fn render(value: &Value, indent: &str, unit: &str) -> String {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
    let lines: Vec<String> = pretty
        .lines()
        .enumerate()
        .map(|(number, line)| {
            let spaces = line.len() - line.trim_start().len();
            let stepped = unit.repeat(spaces / 2);
            let line = format!("{stepped}{}", line.trim_start());
            if number == 0 { line } else { format!("{indent}{line}") }
        })
        .collect();
    lines.join("\n")
}

/// The line ending the file uses: what its first line ends with.
fn newline(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// `text` (made with `\n` ends) in the file's own line ending.
fn in_style(text: &str, put: String) -> String {
    match newline(text) {
        "\n" => put,
        crlf => put.replace('\n', crlf),
    }
}

fn quoted(name: &str) -> String {
    serde_json::to_string(name).unwrap_or_default()
}

/// Insert `member` (a rendered `"key": value`) into `object`, as the last
/// one. Returns the byte offset and the text to put there.
fn insertion(text: &str, object: &Object, member: &str, unit: &str) -> (usize, String) {
    let parent = line_indent(text, object.open);
    match object.members.last() {
        None => (object.open + 1, format!("\n{parent}{unit}{member}\n{parent}")),
        Some(last) if starts_line(text, last.start) => {
            let indent = line_indent(text, last.start);
            match last.comma {
                Some(comma) => (comma + 1, format!("\n{indent}{member},")),
                None => (last.end, format!(",\n{indent}{member}")),
            }
        }
        Some(last) => match last.comma {
            Some(comma) => (comma + 1, format!(" {member},")),
            None => (last.end, format!(", {member}")),
        },
    }
}

fn splice(text: &str, ranges: &[(usize, usize, &str)]) -> String {
    let mut sorted: Vec<_> = ranges.to_vec();
    sorted.sort_by_key(|(start, ..)| std::cmp::Reverse(*start));
    let mut out = text.to_string();
    for (start, end, with) in sorted {
        out.replace_range(start..end, with);
    }
    out
}

/// The JSON file's text with `entry` stored as `servers.<name>`, creating the
/// `servers` object (and the file's top-level object) when they are missing.
pub fn json_set(text: &str, servers: &str, name: &str, entry: &Value) -> Result<String, String> {
    if text.trim().is_empty() {
        let entry = render(entry, "    ", "  ");
        return Ok(format!(
            "{{\n  {}: {{\n    {}: {entry}\n  }}\n}}\n",
            quoted(servers),
            quoted(name)
        ));
    }
    let parser = Parser { text };
    let root = parser.root()?;
    let unit = indent_unit(text);
    let Some(container) = root.members.iter().find(|member| member.key == servers) else {
        let indent = format!("{}{unit}", line_indent(text, root.open));
        let inner = render(entry, &format!("{indent}{unit}"), &unit);
        let value = format!("{{\n{indent}{unit}{}: {inner}\n{indent}}}", quoted(name));
        let member = format!("{}: {value}", quoted(servers));
        let (at, put) = insertion(text, &root, &member, &unit);
        return Ok(splice(text, &[(at, at, &in_style(text, put))]));
    };
    let object = parser
        .object(container.value_start)
        .map_err(|_| format!("`{servers}` is not an object."))?;
    if let Some(existing) = object.members.iter().find(|member| member.key == name) {
        let indent =
            if starts_line(text, existing.start) { line_indent(text, existing.start) } else { "" };
        let value = in_style(text, render(entry, indent, &unit));
        return Ok(splice(text, &[(existing.value_start, existing.end, &value)]));
    }
    let indent = if object.members.is_empty() {
        format!("{}{unit}", line_indent(text, object.open))
    } else {
        object
            .members
            .last()
            .filter(|last| starts_line(text, last.start))
            .map_or(String::new(), |last| line_indent(text, last.start).to_string())
    };
    let member = format!("{}: {}", quoted(name), render(entry, &indent, &unit));
    let (at, put) = insertion(text, &object, &member, &unit);
    Ok(splice(text, &[(at, at, &in_style(text, put))]))
}

/// The JSON file's text without `servers.<name>`; unchanged when it is not there.
pub fn json_remove(text: &str, servers: &str, name: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(text.to_string());
    }
    let parser = Parser { text };
    let root = parser.root()?;
    let Some(container) = root.members.iter().find(|member| member.key == servers) else {
        return Ok(text.to_string());
    };
    let object = parser
        .object(container.value_start)
        .map_err(|_| format!("`{servers}` is not an object."))?;
    let Some(at) = object.members.iter().position(|member| member.key == name) else {
        return Ok(text.to_string());
    };
    let member = &object.members[at];
    let only_whitespace = |from: usize, to: usize| text[from..to].trim().is_empty();
    if object.members.len() == 1 {
        let end = member.comma.map_or(member.end, |comma| comma + 1);
        let (before, after) = (&text[object.open + 1..member.start], &text[end..object.close]);
        // What `json_set` puts into an empty object: a line break and the
        // member's indent before it, a line break and the object's own indent
        // after it, and whatever the object held stays after that. Taking
        // exactly that out gives the object back as it was.
        let lead = format!("{}{}", newline(text), line_indent(text, object.open));
        if let Some(indent) = before.strip_prefix(&lead)
            && !indent.is_empty()
            && indent.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
            && after.starts_with(&lead)
        {
            return Ok(splice(text, &[(object.open + 1, end + lead.len(), "")]));
        }
        if only_whitespace(object.open + 1, member.start) && only_whitespace(end, object.close) {
            return Ok(splice(text, &[(object.open + 1, object.close, "")]));
        }
        return Ok(splice(text, &[(member.start, end, "")]));
    }
    if at > 0 {
        // The comma before it goes with it, and the whitespace up to it when
        // that is all that lies between; a comment in between stays.
        let previous = &object.members[at - 1];
        let comma = previous.comma.unwrap_or(previous.end);
        if only_whitespace(comma + 1, member.start) {
            return Ok(splice(text, &[(comma, member.end, "")]));
        }
        return Ok(splice(text, &[(comma, comma + 1, ""), (member.start, member.end, "")]));
    }
    let next = &object.members[1];
    if only_whitespace(member.end, next.start) || member.comma.is_some() {
        let comma_end = member.comma.map_or(member.end, |comma| comma + 1);
        if only_whitespace(comma_end, next.start) {
            return Ok(splice(text, &[(member.start, next.start, "")]));
        }
        return Ok(splice(text, &[(member.start, comma_end, "")]));
    }
    Ok(splice(text, &[(member.start, member.end, "")]))
}

/// The program `servers.<name>` runs: its `command` (or `cmd`), or the first
/// word of one given as an array. `None` when there is no such entry.
pub fn json_command(text: &str, servers: &str, name: &str) -> Option<String> {
    let parser = Parser { text };
    let root = parser.root().ok()?;
    let container = root.members.iter().find(|member| member.key == servers)?;
    let object = parser.object(container.value_start).ok()?;
    let entry = object.members.iter().find(|member| member.key == name)?;
    let fields = parser.object(entry.value_start).ok()?;
    let command =
        fields.members.iter().find(|member| matches!(member.key.as_str(), "command" | "cmd"));
    let Some(command) = command else {
        return Some(String::new());
    };
    let value = &text[command.value_start..command.end];
    let value: Value = serde_json::from_str(value).ok()?;
    Some(match value {
        Value::String(text) => text,
        Value::Array(items) => {
            items.first().and_then(Value::as_str).unwrap_or_default().to_string()
        }
        _ => String::new(),
    })
}

/// The program of `[<table>]` in a TOML file, as the line `command = "…"`
/// under that header gives it. Codex writes the entry itself; this only
/// reads it.
pub fn toml_command(text: &str, table: &str) -> Option<String> {
    let header = format!("[{table}]");
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == header;
        } else if inside && let Some(rest) = line.strip_prefix("command") {
            let value = rest.trim_start().strip_prefix('=')?.trim();
            return serde_json::from_str::<String>(value)
                .ok()
                .or_else(|| value.strip_prefix('\'')?.strip_suffix('\'').map(str::to_string));
        }
    }
    inside_exists(text, &header).then(String::new)
}

/// `[<table>]` with `env_vars = ["<var>"]` on the line after its header, so
/// the agent hands that variable on to the server it starts (Codex starts
/// stdio servers with a cleared environment otherwise). A table that is not
/// there, or already passes it, comes back unchanged.
pub fn toml_pass_env(text: &str, table: &str, var: &str) -> String {
    let header = format!("[{table}]");
    let mut at = 0;
    let mut inside = false;
    let mut insert = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == header;
            if inside {
                insert = Some(at + line.len());
            }
        } else if inside
            && trimmed.starts_with("env_vars")
            && trimmed.contains(&format!("\"{var}\""))
        {
            return text.to_string();
        }
        at += line.len();
    }
    let Some(at) = insert else {
        return text.to_string();
    };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = text.to_string();
    if !text[..at].ends_with('\n') {
        out.insert_str(at, newline);
        out.insert_str(at + newline.len(), &format!("env_vars = [\"{var}\"]"));
    } else {
        out.insert_str(at, &format!("env_vars = [\"{var}\"]{newline}"));
    }
    out
}

fn inside_exists(text: &str, header: &str) -> bool {
    text.lines().any(|line| line.trim() == header)
}

/// The lines of a YAML file as byte ranges, each with its terminator.
fn lines_of(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            out.push((start, at + 1));
            start = at + 1;
        }
    }
    if start < text.len() {
        out.push((start, text.len()));
    }
    out
}

fn blank_or_comment(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#')
}

fn width(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Where `<servers>:`'s block is: its header's line number, the line after
/// its last content, and the indent of its children.
struct Block {
    header: usize,
    end: usize,
    child: String,
}

fn yaml_block(text: &str, lines: &[(usize, usize)], servers: &str) -> Option<Block> {
    let header = lines.iter().position(|&(from, to)| {
        let line = text[from..to].trim_end();
        line == format!("{servers}:") || line.starts_with(&format!("{servers}: #"))
    })?;
    let mut last_content = header + 1;
    for (number, &(from, to)) in lines.iter().enumerate().skip(header + 1) {
        let line = &text[from..to];
        if blank_or_comment(line) {
            continue;
        }
        if width(line) == 0 {
            break;
        }
        last_content = number + 1;
    }
    let child = lines[header + 1..last_content]
        .iter()
        .map(|&(from, to)| &text[from..to])
        .find(|line| !blank_or_comment(line))
        .map_or("  ".to_string(), |line| line[..width(line)].to_string());
    Some(Block { header, end: last_content, child })
}

/// The line range of child `name` in a block: its key's line to the line
/// after its last deeper line.
fn yaml_child(
    text: &str, lines: &[(usize, usize)], block: &Block, name: &str,
) -> Option<(usize, usize)> {
    let key = format!("{}{name}:", block.child);
    let first = (block.header + 1..block.end).find(|&number| {
        let (from, to) = lines[number];
        let line = text[from..to].trim_end();
        line == key || line.starts_with(&format!("{key} "))
    })?;
    let mut last = first + 1;
    for (number, &(from, to)) in lines.iter().enumerate().take(block.end).skip(first + 1) {
        let line = &text[from..to];
        if blank_or_comment(line) {
            continue;
        }
        if width(line) <= block.child.len() {
            break;
        }
        last = number + 1;
    }
    Some((first, last))
}

pub fn yaml_entry(indent: &str, name: &str, command: &str) -> String {
    let command = quoted(command);
    format!(
        "{indent}{name}:\n{indent}  enabled: true\n{indent}  type: stdio\n{indent}  name: {name}\n{indent}  cmd: {command}\n{indent}  args: []\n{indent}  envs: {{}}\n{indent}  timeout: 300\n"
    )
}

/// The YAML file's text with `<servers>.<name>` a stdio extension running
/// `command`, in Goose's shape.
pub fn yaml_set(text: &str, servers: &str, name: &str, command: &str) -> Result<String, String> {
    let lines = lines_of(text);
    let Some(block) = yaml_block(text, &lines, servers) else {
        let lead = if text.is_empty() || text.ends_with('\n') { "" } else { newline(text) };
        let put = format!("{lead}{servers}:\n{}", yaml_entry("  ", name, command));
        return Ok(splice(text, &[(text.len(), text.len(), &in_style(text, put))]));
    };
    let entry = in_style(text, yaml_entry(&block.child, name, command));
    if let Some((first, last)) = yaml_child(text, &lines, &block, name) {
        let (from, to) = (lines[first].0, lines[last - 1].1);
        // The last line of a file may have no newline, and replacing it must
        // not give it one.
        let entry = if text[..to].ends_with('\n') {
            entry
        } else {
            entry.trim_end_matches(['\r', '\n']).to_string()
        };
        return Ok(splice(text, &[(from, to, &entry)]));
    }
    let after = lines[block.end - 1].1;
    let last = &text[lines[block.end - 1].0..after];
    let put = if last.ends_with('\n') {
        entry
    } else {
        format!("{}{}", newline(text), entry.trim_end_matches(['\r', '\n']))
    };
    Ok(splice(text, &[(after, after, &put)]))
}

/// The YAML file's text without `<servers>.<name>`.
pub fn yaml_remove(text: &str, servers: &str, name: &str) -> Result<String, String> {
    let lines = lines_of(text);
    let Some(block) = yaml_block(text, &lines, servers) else {
        return Ok(text.to_string());
    };
    let Some((first, last)) = yaml_child(text, &lines, &block, name) else {
        return Ok(text.to_string());
    };
    let (mut from, to) = (lines[first].0, lines[last - 1].1);
    // An entry that ends the file without a line break took the break before
    // it from the line above; that goes with it.
    if to == text.len() && !text.ends_with('\n') && from > 0 {
        from -= if text[..from].ends_with("\r\n") { 2 } else { 1 };
    }
    Ok(splice(text, &[(from, to, "")]))
}

/// The `cmd` of `<servers>.<name>` in a YAML file.
pub fn yaml_command(text: &str, servers: &str, name: &str) -> Option<String> {
    let lines = lines_of(text);
    let block = yaml_block(text, &lines, servers)?;
    let (first, last) = yaml_child(text, &lines, &block, name)?;
    for &(from, to) in &lines[first + 1..last] {
        if let Some(rest) = text[from..to].trim().strip_prefix("cmd:") {
            let value = rest.trim();
            return Some(
                serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_string()),
            );
        }
    }
    Some(String::new())
}

#[cfg(test)]
#[path = "edit/tests.rs"]
mod tests;
