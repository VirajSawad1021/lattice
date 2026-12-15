# Citations and papers

## Cite and reference while you type

- `⌘⇧K` **Insert citation**: search your bibliography by key, title or author, then press Return.
  Lattice inserts `\cite{key}` at the cursor, or the command you chose in **Settings › Editor & builds › Citation command**: `\parencite`, `\textcite`, `\citep`, `\citet`, `~\cite`, or **Custom…** with a template of your own such as `\autocite[p.~5]{key}`, where `{key}` marks the key.
  To use another command for one citation, press Tab in the search (Shift+Tab goes back) or click a command under the list; the next citation starts on your chosen command again.
- `⌘⇧L` **Insert reference**: search the labels in your project (`eq:`, `fig:`, `tab:` and so on) and insert `\ref{…}`.
- Hover a `\cite` key to see the reference it points to, or press `⌘⌥K` with the cursor on it.

![The Insert citation search, filtered to papers about attention](images/en-cite.webp)

## The Papers library

The **Papers** panel (`⌘⌥2`) holds the papers this project cites, with how many times each is cited. Open one to read it beside your draft, or drag it into the editor to cite it. **Filter papers** narrows the list, and **Sort and group** chooses its order and grouping.

To add papers, click **+** in the **Search or add papers** box (or the Add papers button in the panel's toolbar), or just paste into that box. Paste anything you have: DOIs, arXiv IDs, links, titles or whole BibTeX entries, one per line. Then choose **Add papers** (it reads **Add 3 papers** once Lattice has found them). Lattice looks each one up and writes it into your `.bib` file.

![Add papers, with a paste box and Enter manually, Linked library and Zotero options](images/en-add-papers.webp)

Other ways in, from the same sheet:

- **Enter manually**: type the fields yourself.
- **Linked library…**: link a `.bib` exported from Zotero, Paperpile or another manager, and take in its later changes after you review them.
- **A PDF on your computer**: choose **From PDF file…** in Add papers, drag PDFs in from Finder or your file manager (onto the Papers panel or Add papers), or paste a path such as `/Users/me/paper.pdf`, `~/paper.pdf`, `C:\Users\me\paper.pdf`, `\\server\share\paper.pdf` or `file:///…/paper.pdf`. Lattice looks for the citation in four steps and stops at the first hit: an arXiv number or DOI printed in the PDF (the official record), a GitHub repository named on the first page (the entry its `CITATION.cff` or README gives for the same title), a title search on alphaXiv, arXiv and Crossref, and last the PDF's own title and authors. Each card says which step found it. Nothing is written until you click Add papers. The PDF is kept with the paper, and a citation never contains a local path. A paper with no public record is marked **Local only · no public record**, and details the PDF does not state are left blank. A scanned PDF with no text is kept, but only as the PDF.
- **A PDF on GitHub**: paste its link (a file page, its raw link, or a release attachment). Lattice downloads the PDF, keeps it with the paper, and uses the citation its repository gives (`CITATION.cff` or a BibTeX block in the README), written as the authors wrote it. A repository with no citation for it gets an entry written from the PDF itself. Private repositories are not supported.
- **Zotero…**: see [below](#zotero).
- **Also save full text (Markdown)**: keep a readable copy of each paper in the project.

**Discover literature**, beside Add papers, searches literature services for papers to add.

## How `bibcite` works

Under the hood, Lattice resolves, formats, verifies and upgrades every bibliography entry through **bibcite** — an app-managed citation tool run automatically through `uv` (no manual Python setup required). Both the Papers panel and the Agent use the exact same `bibcite` pipeline, so citations are always checked against authoritative records rather than guessed or fabricated.

![How bibcite resolves, verifies, and upgrades citations](images/diagram-bibcite.svg)

### Resolution pipeline

When you paste a DOI, arXiv ID, title, URL, GitHub PDF link or local PDF into **Add papers**, `bibcite` resolves it in four prioritized steps and stops at the first authoritative hit:

1. **Direct identifier (arXiv ID or DOI)** — fetches the official publisher or preprint record.
2. **GitHub repository metadata** — if the link or first page points to a GitHub repository, reads its `CITATION.cff` or README BibTeX block verbatim.
3. **Title lookup across literature indexes** — searches alphaXiv, arXiv, Crossref and OpenAlex to match the paper's exact title and authors.
4. **Local PDF metadata fallback** — if no public record exists, writes an entry from the PDF's own title and authors, leaves unknown fields blank and marks the card **Local only · no public record** (local file paths are never written into `.bib`).

A preprint's published version is merged into the entry only when its title and author list match the record that was found.
When they differ, even only in how an author's name is written (a proceedings record listing "Dan Fu" where arXiv lists "Daniel Y. Fu"), the paper is still added as the record that was found, and **Check references** shows the published version beside it for you to compare.

> [!NOTE]
> Resolved DOIs are cached locally for 24 hours so re-citing the same paper is instant. OpenAlex and Crossref queries can fall back through Lattice's shared literature service (which receives only the query/ID, never your project files or personal API keys). For higher throughput on Semantic Scholar, add your own key in **Settings › Literature services**.

## Check references

**Check references** (in the Papers panel and the command palette) audits every `.bib` entry and inline `\bibitem` list against published records in three stages:

1. **Local scan** — checks syntax, duplicate keys, missing required fields and malformed entries.
2. **Semantic Scholar fast batch** — checks up to 20 exact-ID entries in one pass.
3. **Per-entry `bibcite` verification** — checks remaining entries against Crossref, OpenAlex and DBLP, and detects arXiv preprints that have since been published at a conference or journal.

Choose **Check all**, or tick specific references and choose **Check selected**. The report groups findings by what each asks of you:

- **Fixes to apply** — missing fields filled in or arXiv preprints upgraded to their published venue record.
- **Candidates to review** — potential matches or field disagreements for you to inspect.
- **Unfinished checks** — entries that could not be reached (for example while offline).
- **Verified** — entries that match their published record.

**Apply** writes one fix into your `.bib`; **Apply all** takes every safe fix that only fills in missing metadata or upgrades a preprint, while leaving disputed values to you. The report is saved with the project so you can pick up where you left off.

> [!TIP]
> The Agent can also run `upgrade_bibliography` and `cite` through the same verified `bibcite` pipeline, so asking the Agent to "cite Attention Is All You Need" or "upgrade my arXiv preprints" produces real, checked BibTeX entries.

## Zotero

You don't need to change anything in Zotero, and it can be open or closed.

1. In **Add papers**, choose **Zotero…**.
2. Open **My Library** or a folder; turn on **Include subfolders** to see everything below it.
3. Tick the papers you want, or **Select all**, and choose **Add N papers**. Papers already in the library show **In Papers**; you can still tick one to bring in what it lacks, and the button then reads **Add PDF**, **Add annotations** or **Add PDF and annotations**.

Annotations you made on a paper's PDF in Zotero come along into its note (`notes/<key>.md`), each with a link to its page. Lattice only reads from Zotero; it never writes back. If Lattice can't find your library, choose its folder with **Choose Zotero folder…**. More detail, including connecting Zotero to the Agent, is in [Zotero, Heptabase and the Agent panel](https://github.com/lattice-writer/lattice/blob/main/docs/zotero-and-notes.md).
