//! The tools a host serves, and what an agent is told of them at `initialize`.

use serde_json::{Value, json};

use super::{Answer, TOOLS, Tool, World};

/// The tools a host serves: the shared ones, and what it adds.
///
/// The shared registry is the 19 tools above, which no window is needed to
/// describe. A host with windows of its own (the native app) extends it with
/// [`Catalog::with`], and the paragraph of instructions an agent reads at
/// `initialize` grows with it, so a host never advertises a tool it cannot
/// perform.
#[derive(Clone)]
pub struct Catalog {
    sets: Vec<&'static [Tool]>,
    /// Paragraphs the host adds to [`INSTRUCTIONS`], before its closing one.
    paragraphs: Vec<&'static str>,
    /// Names of shared tools this host does not serve.
    hidden: &'static [&'static str],
}

/// The annotation discussion tools, which only a host with a discussion
/// store serves: the native app does, the classic app does not yet.
pub const DISCUSSION_TOOLS: &[&str] = &["comment", "reply", "ask", "propose", "wait_for_activity"];

impl Catalog {
    /// The shared tools alone.
    pub fn shared() -> Self {
        Self { sets: vec![TOOLS], paragraphs: Vec::new(), hidden: &[] }
    }

    /// The shared tools without the ones a host leaves out.
    pub fn without(mut self, names: &'static [&'static str]) -> Self {
        self.hidden = names;
        self
    }

    /// What the classic app serves: the shared tools but the annotation
    /// discussion, with no window or panel tool and so no paragraph about them.
    pub fn classic() -> Self {
        Self::shared().without(DISCUSSION_TOOLS)
    }

    /// This catalog and `tools`, whose use `paragraph` tells an agent.
    pub fn with(mut self, tools: &'static [Tool], paragraph: &'static str) -> Self {
        self.sets.push(tools);
        self.paragraphs.push(paragraph);
        self
    }

    /// The tool named `name`, when this catalog has one.
    pub fn tool(&self, name: &str) -> Option<&'static Tool> {
        self.sets
            .iter()
            .flat_map(|set| set.iter())
            .find(|tool| tool.name == name && !self.hidden.contains(&name))
    }

    /// Every tool as `tools/list` answers it.
    pub fn listed(&self) -> Vec<Value> {
        self.sets
            .iter()
            .flat_map(|set| set.iter())
            .filter(|tool| !self.hidden.contains(&tool.name))
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema(),
                })
            })
            .collect()
    }

    /// Run the tool `name` as `arguments` asks it.
    pub fn call(&self, world: &World, name: &str, arguments: &Value) -> Result<Answer, String> {
        self.tool(name)
            .ok_or_else(|| format!("Lattice has no tool named {name}."))?
            .call(world, arguments)
    }

    /// What `initialize` tells an agent about how to use Lattice.
    pub fn instructions(&self) -> String {
        let mut text = INSTRUCTIONS.to_string();
        for paragraph in &self.paragraphs {
            text.push_str("\n\n");
            text.push_str(paragraph);
        }
        text.push_str("\n\n");
        text.push_str(INSTRUCTIONS_CLOSING);
        text
    }
}

/// Run the shared tool `name`.
pub fn call(world: &World, name: &str, arguments: &Value) -> Result<Answer, String> {
    Catalog::shared().call(world, name, arguments)
}

/// Read by outside agents in `initialize`, whatever the host. Without it they
/// reach for their own slide tools or write .pptx (measured on Claude Code:
/// none used Open Slide). Each rule after the first paragraph answers a deck
/// that failed to load or to lay out in that test: images imported from
/// `figures/`, pages past 1080 px, an absolutely positioned footer over the
/// body, a figure wider than its column. The DesignSystem and KaTeX paragraph
/// covers what the model cannot know: with the hint but without it 0 of 3
/// decks used KaTeX or the Design panel, with it 3 of 3.
pub const INSTRUCTIONS: &str = "In a Lattice project, a presentation is a native Open Slide deck: write slides/<deck-id>/index.tsx whose default export is a non-empty Page[] (satisfies Page[]), keep notes index-aligned with the pages, and use the 1920×1080 canvas and var(--osd-*) tokens. Do not write .pptx: Lattice does not author PowerPoint files.\n\nPut images in slides/<deck-id>/assets/ and import them from there; a deck cannot load files from elsewhere in the project, such as figures/.\n\nExport the deck's design as a literal `export const design: DesignSystem = { palette: { bg, text, accent }, fonts: { display, body }, typeScale: { hero, body }, radius }` from '@open-slide/core' and style with var(--osd-bg), var(--osd-text), var(--osd-accent), var(--osd-font-display), var(--osd-font-body) and var(--osd-radius), so the user can tune it in Open Slide's Design panel. Open Slide does not typeset LaTeX: render formulas with the bundled KaTeX (import katex from 'katex' and 'katex/dist/katex.min.css', then dangerouslySetInnerHTML={{ __html: katex.renderToString(String.raw`...`, { displayMode: true, throwOnError: false }) }}).\n\nEach page is exactly 1920×1080 px, clipped and never scrolled, so nothing is shrunk or wrapped for you. Plan the height before writing: title, body and footer must add up to less than 1080 px, with a margin of at least 60 px on every side. If a page holds more than about six short lines of text plus one figure or table, split it across more pages rather than let it overflow.\n\nLay each page out as one flex or grid container in normal flow. Do not position text absolutely: a footer or conclusion line placed with position: absolute lands on top of the body text once the body runs long. Give every column an explicit width, and size every image with an explicit width or height that fits inside its column (for example max-width: 100% and max-height: 100% with object-fit: contain). An image taller or wider than its column is clipped at the page edge and covers the neighbouring column.\n\nBefore finishing, check that the last element of each page ends above y = 1020 px and that no two blocks overlap.";

/// The last paragraph of the instructions, after what a host adds.
pub const INSTRUCTIONS_CLOSING: &str = "Lattice's user documentation (including .overleafignore, plugins, Web UI, bibcite and shortcuts) lives at https://lattice-writer.github.io/lattice/guide/ (Chinese: https://lattice-writer.github.io/lattice/guide/zh-CN/).";

#[cfg(test)]
mod tests {
    use super::*;

    /// The classic app's scope, as the captain chose it: the 19 shared tools
    /// without the five annotation discussion tools.
    #[test]
    fn the_classic_catalog_lists_fourteen_tools_and_none_of_the_discussion() {
        let classic = Catalog::classic();
        let names: Vec<String> = classic
            .listed()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names.len(), 14, "{names:?}");
        for hidden in DISCUSSION_TOOLS {
            assert!(!names.iter().any(|name| name == hidden), "{hidden} is listed");
            assert!(classic.tool(hidden).is_none(), "{hidden} can be called");
        }
        assert!(
            names.iter().all(|name| !name.starts_with("interface_") && !name.starts_with("panel_"))
        );
        assert_eq!(Catalog::shared().listed().len(), 19);
        assert_eq!(classic.instructions(), Catalog::shared().instructions());
    }
}
