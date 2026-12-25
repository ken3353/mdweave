use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_kit::fonts::FontStore;
use typst_layout::PagedDocument;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExportFormat {
    Html,
    Pdf,
}

impl ExportFormat {
    pub(super) const ALL: &'static [ExportFormat] = &[ExportFormat::Html, ExportFormat::Pdf];

    #[must_use]
    pub(super) const fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
        }
    }

    #[must_use]
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Pdf => "PDF",
        }
    }
}

const HTML_STYLE: &str = "body{max-width:52rem;margin:2rem auto;padding:0 1rem;font:16px/1.6 -apple-system,'Segoe UI','Microsoft JhengHei','PingFang TC','Noto Sans CJK TC',sans-serif;color:#222}pre,code{font-family:Consolas,Menlo,'DejaVu Sans Mono',monospace;font-size:.92em}pre{padding:.8em 1em;overflow:auto;background:#f4f4f4;border-radius:4px}code{background:#f4f4f4;padding:.1em .3em;border-radius:3px}pre code{padding:0;background:none}blockquote{margin:0;padding:0 1em;border-left:4px solid #ccc;color:#555}table{border-collapse:collapse}th,td{border:1px solid #ccc;padding:.3em .7em}th{background:#f4f4f4}img{max-width:100%}a{color:#0a66c2}";

const TYPST_PREAMBLE: &str = "#set page(margin: 2cm)\n#set text(size: 11pt, font: (\"Segoe UI\", \"Helvetica Neue\", \"Arial\", \"Noto Sans\", \"DejaVu Sans\", \"Microsoft JhengHei\", \"PingFang TC\", \"Noto Sans CJK TC\"))\n#set par(justify: false)\n#show raw: set text(font: (\"Consolas\", \"Menlo\", \"DejaVu Sans Mono\", \"Courier New\"))\n#show link: set text(fill: rgb(\"#0a66c2\"))\n\n";

fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[must_use]
pub(super) fn to_html(markdown: &str, title: &str) -> String {
    let mut body = String::new();
    pulldown_cmark::html::push_html(&mut body, Parser::new_ext(markdown, options()));
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{HTML_STYLE}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        escape_html(title)
    )
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn alignment(align: Alignment) -> &'static str {
    match align {
        Alignment::Left => "left",
        Alignment::Center => "center",
        Alignment::Right => "right",
        Alignment::None => "auto",
    }
}

#[derive(Default)]
struct TypstWriter {
    stack: Vec<String>,
    lists: Vec<(Option<u64>, Vec<String>)>,
    images: Vec<bool>,
    cells: Vec<String>,
    aligns: Vec<Alignment>,
    header_len: usize,
    in_code_block: bool,
}

impl TypstWriter {
    fn emit(&mut self, text: &str) {
        if let Some(top) = self.stack.last_mut() {
            top.push_str(text);
        }
    }

    fn capture(&mut self) -> String {
        self.stack.pop().unwrap_or_default()
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.emit(&format!("#heading(level: {})[", level as usize));
            }
            Tag::BlockQuote(_) => self.emit("#quote(block: true)["),
            Tag::CodeBlock(kind) => {
                self.emit("#raw(block: true, ");
                if let CodeBlockKind::Fenced(info) = kind {
                    if let Some(lang) = info.split_whitespace().next() {
                        self.emit(&format!("lang: {}, ", quoted(lang)));
                    }
                }
                self.in_code_block = true;
                self.stack.push(String::new());
            }
            Tag::List(start) => self.lists.push((start, Vec::new())),
            Tag::Item | Tag::TableCell => self.stack.push(String::new()),
            Tag::Table(aligns) => {
                self.aligns = aligns;
                self.cells.clear();
                self.header_len = 0;
            }
            Tag::Emphasis => self.emit("#emph["),
            Tag::Strong => self.emit("#strong["),
            Tag::Strikethrough => self.emit("#strike["),
            Tag::Link { dest_url, .. } if dest_url.is_empty() => self.emit("#["),
            Tag::Link { dest_url, .. } => self.emit(&format!("#link({})[", quoted(&dest_url))),
            Tag::Image { dest_url, .. } => {
                let local = !dest_url.contains(':');
                if local {
                    self.emit(&format!("#image({})", quoted(&dest_url)));
                    self.stack.push(String::new());
                } else {
                    self.emit(&format!("#link({})[", quoted(&dest_url)));
                }
                self.images.push(local);
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => self.emit("\n\n"),
            TagEnd::Heading(_) | TagEnd::BlockQuote(_) => self.emit("]\n\n"),
            TagEnd::CodeBlock => {
                let code = self.capture();
                self.in_code_block = false;
                self.emit(&format!("{})\n\n", quoted(&code)));
            }
            TagEnd::Item => {
                let item = self.capture();
                if let Some((_, items)) = self.lists.last_mut() {
                    items.push(format!("[{}]", item.trim_end()));
                }
            }
            TagEnd::List(_) => {
                let (start, items) = self.lists.pop().unwrap_or_default();
                let body = items.join(", ");
                self.emit(&match start {
                    Some(n) => format!("#enum(start: {n}, {body})\n\n"),
                    None => format!("#list({body})\n\n"),
                });
            }
            TagEnd::TableHead => self.header_len = self.cells.len(),
            TagEnd::TableCell => {
                let cell = self.capture();
                self.cells.push(format!("[{}]", cell.trim()));
            }
            TagEnd::Table => self.end_table(),
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.emit("]");
            }
            TagEnd::Image => {
                if self.images.pop() == Some(true) {
                    self.stack.pop();
                } else {
                    self.emit("]");
                }
            }
            _ => {}
        }
    }

    fn end_table(&mut self) {
        let align = self
            .aligns
            .iter()
            .copied()
            .map(alignment)
            .collect::<Vec<_>>()
            .join(", ");
        let (head, body) = self.cells.split_at(self.header_len);
        let header = if head.is_empty() {
            String::new()
        } else {
            format!("table.header({}), ", head.join(", "))
        };
        let table = format!(
            "#table(columns: {}, align: ({align},), {header}{})\n\n",
            self.aligns.len(),
            body.join(", ")
        );
        self.emit(&table);
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) if self.in_code_block => self.emit(&text),
            Event::Text(text) | Event::Html(text) => self.emit(&format!("#{};", quoted(&text))),
            Event::Code(code) => self.emit(&format!("#raw({});", quoted(&code))),
            Event::SoftBreak => self.emit(" "),
            Event::HardBreak => self.emit("#linebreak();"),
            Event::Rule => self.emit("#line(length: 100%)\n\n"),
            Event::TaskListMarker(done) => {
                self.emit(if done { "#\"☑ \";" } else { "#\"☐ \";" });
            }
            _ => {}
        }
    }
}

#[must_use]
fn to_typst(markdown: &str) -> String {
    let mut writer = TypstWriter {
        stack: vec![String::from(TYPST_PREAMBLE)],
        ..TypstWriter::default()
    };
    let mut notes = HashMap::new();
    if markdown.contains("[^") {
        let mut events = Parser::new_ext(markdown, options());
        while let Some(event) = events.next() {
            if let Event::Start(Tag::FootnoteDefinition(label)) = event {
                writer.stack.push(String::new());
                for event in events
                    .by_ref()
                    .take_while(|e| !matches!(e, Event::End(TagEnd::FootnoteDefinition)))
                {
                    writer.event(event);
                }
                notes.insert(label, (notes.len(), Some(writer.capture())));
            }
        }
    }
    let mut in_note = false;
    for event in Parser::new_ext(markdown, options()) {
        match event {
            Event::Start(Tag::FootnoteDefinition(_)) => in_note = true,
            Event::End(TagEnd::FootnoteDefinition) => in_note = false,
            _ if in_note => {}
            Event::FootnoteReference(label) => {
                if let Some((id, body)) = notes.get_mut(&label) {
                    if let Some(body) = body.take() {
                        writer.emit(&format!("#footnote[{}]<note-{id}>", body.trim_end()));
                    } else {
                        writer.emit(&format!("#footnote(<note-{id}>)"));
                    }
                }
            }
            event => writer.event(event),
        }
    }
    writer.stack.concat()
}

struct ExportWorld {
    library: LazyHash<Library>,
    main: FileId,
    source: Source,
    root: PathBuf,
}

fn fonts() -> &'static FontStore {
    static FONTS: OnceLock<FontStore> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut store = FontStore::new();
        store.extend(typst_kit::fonts::system());
        store
    })
}

impl World for ExportWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        fonts().book()
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            Ok(self.source.clone())
        } else {
            Err(FileError::NotFound(id.vpath().get_with_slash().into()))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let path = id
            .vpath()
            .realize(&self.root)
            .map_err(|_| FileError::AccessDenied)?;
        std::fs::read(&path)
            .map(Bytes::new)
            .map_err(|err| FileError::from_io(err, &path))
    }

    fn font(&self, index: usize) -> Option<Font> {
        fonts().font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn describe(errors: &[SourceDiagnostic]) -> String {
    errors
        .iter()
        .map(|error| error.message.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn to_pdf(markdown: &str, document: Option<&Path>) -> Result<Vec<u8>, String> {
    let (root, vpath) = match document.and_then(|path| Some((path.ancestors().last()?, path))) {
        Some((root, path)) => (
            root.to_path_buf(),
            VirtualPath::virtualize(root, path)
                .map_err(|err| err.to_string())?
                .with_extension("typ"),
        ),
        None => (
            PathBuf::from("."),
            VirtualPath::new("/main.typ").map_err(|err| err.to_string())?,
        ),
    };
    let main = RootedPath::new(VirtualRoot::Project, vpath).intern();
    let world = ExportWorld {
        library: LazyHash::new(Library::default()),
        main,
        source: Source::new(main, to_typst(markdown)),
        root,
    };
    let document = typst::compile::<PagedDocument>(&world)
        .output
        .map_err(|errors| describe(&errors))?;
    typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default()).map_err(|errors| describe(&errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_keep_footnotes_and_repeated_references() {
        let md = "MID[^a] again[^a]\n\n[^a]: BETA";
        let html = to_html(md, "");
        assert!(html.contains("footnote-reference") && html.contains("footnote-definition"));
        let typst = to_typst(md);
        assert!(typst.contains("#footnote[#\"BETA\";]"));
        assert!(typst.contains("#footnote(<") && !typst.contains("#link(\"BETA\")"));
        to_pdf(md, None).unwrap();
    }

    #[test]
    fn pdf_keeps_literal_block_html() {
        let md = "<div>MID</div>\n\nTAIL";
        let typst = to_typst(md);
        assert!(typst.contains("<div>MID</div>") && typst.contains("TAIL"));
        to_pdf(md, None).unwrap();
    }

    #[test]
    fn local_image_stays_in_its_paragraph() {
        let md = "a ![MID](assets/icon.png) b";
        assert!(to_typst(md).contains("#image(\"assets/icon.png\")#\" b\";"));
        to_pdf(md, None).unwrap();
    }

    #[test]
    fn html_wraps_rendered_body() {
        let html = to_html("# Hi\n\nSome *text*", "A & B");
        assert!(html.contains("<title>A &amp; B</title>"));
        assert!(html.contains("<h1>Hi</h1>"));
        assert!(html.contains("<em>text</em>"));
    }

    #[test]
    fn typst_escapes_text_and_nests_inline_markup() {
        let typst = to_typst("# Title \"q\"\n\nplain **bold** and `code` [l](http://x)");
        assert!(typst.contains("#heading(level: 1)[#\"Title \\\"q\\\"\";]"));
        assert!(typst.contains("#strong[#\"bold\";]"));
        assert!(typst.contains("#raw(\"code\");"));
        assert!(typst.contains("#link(\"http://x\")[#\"l\";]"));
        assert!(to_typst("[t]()").contains("#[#\"t\";]"));
    }

    #[test]
    fn typst_renders_lists_code_blocks_and_tables() {
        let typst = to_typst(
            "- a\n- b\n\n1. x\n\n```rust\nfn main() {}\n```\n\n| h1 | h2 |\n|:--|--:|\n| c1 | c2 |\n",
        );
        assert!(typst.contains("#list([#\"a\";], [#\"b\";])"));
        assert!(typst.contains("#enum(start: 1, [#\"x\";])"));
        assert!(typst.contains("#raw(block: true, lang: \"rust\", \"fn main() {}\\n\")"));
        assert!(typst.contains(
            "#table(columns: 2, align: (left, right,), table.header([#\"h1\";], [#\"h2\";]), [#\"c1\";], [#\"c2\";])"
        ));
    }
}
