//! Makes the text of a curriculum that a state has only as web pages. A part of it is an entry of the state's own table of contents and
//! begins with its headings, so the teacher finds the place on the page again. What a site sends is untrusted: the text is read as a
//! whole or not at all.

use std::collections::HashMap;

use dom_query::{Document, NodeId, NodeRef};

use super::OfficialProblem;
use super::read::{changed, clean, is_heading, text_of};

/// Characters. About one page of a book, as `PART` in `workspace/office/curriculum.py`.
const PART: usize = 3_000;
/// A plan has far fewer. The store takes no more, see `MAX_PAGES` in `src-tauri/src/agent/curricula.rs`.
const MAX_PARTS: usize = 1_000;
const MAX_HEADING: usize = 200;
/// Headings above each other. Six were seen.
const MAX_DEPTH: usize = 20;

const LEFT_OUT_NOTE: &str = "(References that the site only shows behind icons, for example to other subjects, are not in this text.)";
const NO_TEXT: &str = "(Hier steht auf der Seite kein Text.)";

/// Nothing in these is text of a curriculum. What a page is about is known already.
const NEVER: &[&str] = &[
    "h1", "button", "dialog", "form", "label", "nav", "noscript", "script", "style", "svg",
    "template",
];
const BLOCKS: &[&str] = &[
    "article",
    "blockquote",
    "br",
    "caption",
    "dd",
    "div",
    "dt",
    "figcaption",
    "figure",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ol",
    "p",
    "section",
    "table",
    "td",
    "th",
    "tr",
    "ul",
];

/// The text of a curriculum without pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub contents: String,
    pub parts: Vec<String>,
}

/// Where a page has its table of contents and its text.
pub(super) struct Layout {
    /// Links to places on the same page.
    pub contents: &'static str,
    pub text: &'static str,
    /// Classes of what is beside the text.
    pub left_out: &'static [&'static str],
}

/// One entry of the table of contents.
#[derive(Debug, Default)]
pub(super) struct Section {
    /// Its heading and those above it.
    path: Vec<String>,
    lines: Vec<String>,
    /// More than what stands beside its heading.
    has_text: bool,
}

struct Table {
    /// The headings of its columns.
    columns: Vec<String>,
    /// Of the row that is being read.
    cells: usize,
    next: usize,
}

#[derive(Default)]
struct Writer {
    lines: Vec<String>,
    line: String,
    /// Stands before the next text, if there is one.
    before: String,
    tables: Vec<Table>,
}

/// "(1)" and "1." stand in a field of their own before their sentence.
fn is_number(line: &str) -> bool {
    let mut words = line.split(' ');
    let last = words.next_back().unwrap_or_default();
    let inner = last
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| last.strip_suffix('.'));
    let is_short =
        |inner: &str| inner.len() <= 5 && inner.starts_with(|it: char| it.is_ascii_digit());
    words.count() <= 2 && inner.is_some_and(is_short)
}

impl Writer {
    fn write(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.line += &std::mem::take(&mut self.before);
        }
        self.line += text;
    }

    fn end_line(&mut self) {
        let line = clean(&std::mem::take(&mut self.line), usize::MAX);
        match self.lines.last_mut() {
            _ if line.is_empty() => {}
            Some(last) if is_number(last) => *last = format!("{last} {line}"),
            _ => self.lines.push(line),
        }
    }

    /// Whether the cells of this row are still to be read.
    fn begin_row(&mut self, row: &NodeRef<'_>) -> bool {
        let Some(table) = self.tables.last_mut() else {
            return true;
        };
        let cells = row.element_children();
        (table.cells, table.next) = (cells.len(), 0);
        let is_head = cells.iter().all(|cell| cell.has_name("th"))
            || row.has_class("bp_allg_content_item_table_niveau_bpx");
        if cells.len() < 2 || !is_head {
            return true;
        }
        let columns = cells.iter().map(|cell| clean(&text_of(cell), MAX_HEADING));
        table.columns = columns.collect();
        self.line = table.columns.join(" | ");
        self.end_line();
        false
    }

    fn begin_cell(&mut self) {
        let Some(table) = self.tables.last_mut() else {
            return;
        };
        let column = table.columns.get(table.next);
        table.next += 1;
        self.before = match column {
            Some(column) if table.cells == table.columns.len() && !column.is_empty() => {
                format!("{column}: ")
            }
            _ => String::new(),
        };
    }
}

/// An entry of a table of contents.
struct Mark {
    title: String,
    depth: usize,
}

struct Walk<'a> {
    left_out: &'a [&'a str],
    /// The table of contents.
    marks: Vec<Mark>,
    /// Which of the marks begins at the element with this id.
    places: HashMap<String, usize>,
    writer: Writer,
    sections: Vec<Section>,
    /// How many marks were found.
    found: usize,
    /// The headings above the text that is being read, with their depths.
    path: Vec<(usize, String)>,
    /// The element that has the heading of a section and more beside it.
    header: Option<NodeId>,
}

enum Step<'a> {
    Open(NodeRef<'a>),
    Close(NodeRef<'a>),
}

impl<'a> Walk<'a> {
    /// What stands before the first mark gets these headings.
    fn new(left_out: &'a [&'a str], path: Vec<String>) -> Self {
        Self {
            left_out,
            marks: Vec::new(),
            places: HashMap::new(),
            writer: Writer::default(),
            sections: vec![Section {
                path,
                ..Section::default()
            }],
            found: 0,
            path: Vec::new(),
            header: None,
        }
    }

    /// Reads everything below this place. Not by calling itself: a page decides how deep it is.
    fn read(&mut self, root: NodeRef<'_>) -> Result<(), OfficialProblem> {
        let mut steps = vec![Step::Open(root)];
        while let Some(step) = steps.pop() {
            match step {
                Step::Open(node) if node.is_text() => self.writer.write(&node.text()),
                Step::Open(node) => {
                    if self.open(&node)? {
                        steps.push(Step::Close(node));
                        steps.extend(node.children_it(true).map(Step::Open));
                    }
                }
                Step::Close(node) => self.close(&node),
            }
        }
        self.end_section();
        Ok(())
    }

    /// Whether what is in it is read too.
    fn open(&mut self, node: &NodeRef<'_>) -> Result<bool, OfficialProblem> {
        let Some(name) = node.node_name() else {
            return Ok(true);
        };
        let name: &str = &name;
        let place = node
            .attr("id")
            .and_then(|id| self.places.get(&*id).copied());
        if let Some(place) = place {
            self.begin_section(place, node)?;
            if is_heading(node) {
                return Ok(false);
            }
            self.header = Some(node.id);
        }
        let is_known_heading = self.header.is_some() && is_heading(node);
        let is_left_out = |class: &&str| node.has_class(class);
        if NEVER.contains(&name) || is_known_heading || self.left_out.iter().any(is_left_out) {
            return Ok(false);
        }
        if BLOCKS.contains(&name) {
            self.end_line();
        }
        let writer = &mut self.writer;
        match name {
            "li" => writer.before = "- ".into(),
            "sup" => writer.write("^"),
            "sub" => writer.write("_"),
            "img" => {
                let shows = clean(&node.attr("alt").unwrap_or_default(), MAX_HEADING);
                writer.write(&match shows.is_empty() {
                    true => " (Bild) ".into(),
                    false => format!(" (Bild: {shows}) "),
                });
            }
            "table" => writer.tables.push(Table {
                columns: Vec::new(),
                cells: 0,
                next: 0,
            }),
            "tr" => return Ok(writer.begin_row(node)),
            "td" | "th" => writer.begin_cell(),
            _ => {}
        }
        Ok(true)
    }

    fn close(&mut self, node: &NodeRef<'_>) {
        if BLOCKS.iter().any(|name| node.has_name(name)) {
            self.end_line();
            self.writer.before.clear();
        }
        if node.has_name("table") {
            self.writer.tables.pop();
        }
        if self.header == Some(node.id) {
            // What stands beside a heading, for example the hours, is no text of its own.
            self.keep_lines();
            self.header = None;
        }
    }

    fn end_line(&mut self) {
        self.writer.end_line();
        if let Some(section) = self.sections.last_mut()
            && self.header.is_none()
        {
            section.has_text |= !self.writer.lines.is_empty();
        }
    }

    fn end_section(&mut self) {
        self.end_line();
        self.keep_lines();
    }

    fn keep_lines(&mut self) {
        let lines = std::mem::take(&mut self.writer.lines);
        if let Some(section) = self.sections.last_mut() {
            section.lines.extend(lines);
        }
    }

    fn begin_section(&mut self, place: usize, node: &NodeRef<'_>) -> Result<(), OfficialProblem> {
        self.end_section();
        if place != self.found {
            return changed("its text has another order than its table of contents");
        }
        self.found += 1;
        let Mark { title, depth } = &self.marks[place];
        let mut title = title.clone();
        if title.is_empty() {
            let heading = node.descendants_it().find(is_heading);
            title = heading.map_or_else(String::new, |it| clean(&text_of(&it), MAX_HEADING));
        }
        if title.is_empty() {
            return changed("a heading of its text is missing");
        }
        self.path.retain(|(above, _)| above < depth);
        self.path.push((*depth, title));
        self.sections.push(Section {
            path: self.path.iter().map(|(_, title)| title.clone()).collect(),
            ..Section::default()
        });
        Ok(())
    }
}

/// The text of a page that has a whole plan. What stands before the first entry gets the title of the plan.
pub(super) fn read_plan(
    document: &Document,
    title: &str,
    layout: &Layout,
) -> Result<Vec<Section>, OfficialProblem> {
    let links = document.select(layout.contents);
    let mut marks = Vec::new();
    let mut places = HashMap::new();
    for link in links.nodes() {
        let href = link.attr("href").unwrap_or_default();
        let Some(id) = href.strip_prefix('#').filter(|id| !id.is_empty()) else {
            continue;
        };
        if places.insert(id.to_owned(), marks.len()).is_some() {
            return changed("its table of contents names a place twice");
        }
        let is_list = |node: &NodeRef<'_>| node.has_name("ol") || node.has_name("ul");
        let depth = link.ancestors_it(None).filter(is_list).count();
        // Every entry keeps all headings above it.
        if marks.len() == MAX_PARTS || depth > MAX_DEPTH {
            return changed("its table of contents is far too long or too deep");
        }
        let title = clean(&text_of(link), MAX_HEADING);
        marks.push(Mark { title, depth });
    }
    let texts = document.select(layout.text);
    let Some(root) = texts.nodes().first().filter(|_| !marks.is_empty()) else {
        return changed("its table of contents or its text is missing");
    };
    let mut walk = Walk {
        marks,
        places,
        ..Walk::new(layout.left_out, vec![title.into()])
    };
    walk.read(*root)?;
    if walk.found != walk.marks.len() {
        return changed("its text does not have everything that is in its table of contents");
    }
    if !walk.sections[0].has_text {
        walk.sections.remove(0);
    }
    Ok(walk.sections)
}

/// The text of a page that is only one entry of a plan, with these headings above it.
pub(super) fn read_section(
    root: NodeRef<'_>,
    path: Vec<String>,
    left_out: &[&str],
) -> Result<Section, OfficialProblem> {
    let title = path.last().cloned();
    let mut walk = Walk::new(left_out, path);
    walk.read(root)?;
    let mut section = walk.sections.remove(0);
    // The page repeats its own heading.
    if section.lines.first() == title.as_ref() {
        section.lines.remove(0);
        section.has_text = !section.lines.is_empty();
    }
    Ok(section)
}

/// Pieces of a text that end where a line ends, unless it is too long for one.
fn pieces(lines: &[String]) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut length = 0;
    for line in lines {
        let signs: Vec<char> = line.chars().collect();
        for line in signs.chunks(PART) {
            if length > 0 && length + line.len() > PART {
                pieces.push(String::new());
                length = 0;
            }
            let piece = pieces.last_mut().expect("there is always one");
            if length > 0 {
                piece.push('\n');
            }
            piece.extend(line);
            length += line.len() + 1;
        }
    }
    pieces
}

/// Puts a plan together. Without the text of half of its entries it is not the plan that the app knows.
pub(super) fn put_together(sections: &[Section]) -> Result<Text, OfficialProblem> {
    let mut contents = vec![LEFT_OUT_NOTE.to_owned()];
    let mut parts: Vec<String> = Vec::new();
    let (mut lowest, mut with_text) = (0, 0);
    let mut shown: &[String] = &[];
    for (place, section) in sections.iter().enumerate() {
        let path = &section.path[..];
        let next = sections.get(place + 1);
        let is_lowest = next.is_none_or(|next| !next.path.starts_with(path));
        lowest += usize::from(is_lowest);
        with_text += usize::from(is_lowest && section.has_text);
        let same = shown.iter().zip(path).take_while(|(a, b)| a == b).count();
        shown = path;
        // The headings above it that have no entry of their own.
        for (depth, title) in path.iter().enumerate().skip(same) {
            contents.push(format!("{}{title}", "  ".repeat(depth)));
        }
        if section.lines.is_empty() && !is_lowest {
            continue;
        }
        let mut lines = section.lines.clone();
        if !section.has_text && is_lowest {
            lines.push(NO_TEXT.into());
        }
        let first = parts.len() + 1;
        for (number, piece) in pieces(&lines).into_iter().enumerate() {
            let more = if number > 0 { " (Fortsetzung)" } else { "" };
            parts.push(format!("{}{more}\n{piece}", path.join(" > ")));
        }
        let own = contents.last_mut().expect("its heading is there");
        *own += &match parts.len() {
            last if last == first => format!(": part {first}"),
            last => format!(": parts {first} to {last}"),
        };
    }
    if with_text == 0 || with_text * 2 < lowest {
        return changed(&format!("only {with_text} of {lowest} entries have a text"));
    }
    if parts.len() > MAX_PARTS {
        return changed("it is far too long");
    }
    Ok(Text {
        contents: contents.join("\n"),
        parts,
    })
}
