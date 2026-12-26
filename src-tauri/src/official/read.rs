//! Reads the documents out of a list. What a site sends is untrusted: a list is read as a whole or not at all, and its texts are only
//! texts.

use std::collections::{HashMap, HashSet};

use dom_query::{Document, NodeRef};
use serde::Deserialize;
use url::Url;

use super::OfficialProblem;
use super::fits::years_in;
use super::lists::{Form, List, Page};
use crate::agent::{is_divided, words};
use crate::one_line;

/// The longest list has 126.
const MAX_ENTRIES: usize = 500;
/// Characters.
const MAX_TITLE: usize = 200;
const MAX_REMARK: usize = 400;
/// Longer ones never get into the store, see `is_address`.
pub(super) const MAX_ADDRESS: usize = 2_000;

/// One document of a list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    pub title: String,
    /// What the page says beside it: for whom it is and from when it counts.
    pub about: Vec<String>,
    pub address: Url,
    /// Other places than the title that say for which subjects it is.
    pub subjects: String,
    /// The types of schools, if the page names all of them.
    pub schools: Vec<String>,
    /// The first and the last year, if the page names them.
    pub years: Option<(u8, u8)>,
    /// A curriculum, and nothing that is only beside it.
    pub is_curriculum: bool,
    /// It is on a computer that the app does not ask.
    pub is_foreign: bool,
}

type Entries = Result<Vec<Entry>, OfficialProblem>;

fn changed<T>(why: &str) -> Result<T, OfficialProblem> {
    eprintln!("a list of curricula is not as the app knows it: {why}");
    Err(OfficialProblem::Changed)
}

/// One line without the signs for dividing words, and not too long.
fn clean(text: &str, most: usize) -> String {
    let seen = one_line(&text.replace('\u{ad}', ""));
    match seen.char_indices().nth(most) {
        Some((end, _)) => format!("{} …", seen[..end].trim_end()),
        None => seen,
    }
}

/// What stands in a part of a page. A line can end in the middle of a word: "Gesellschafts-<br>wissenschaften" (MV).
fn text_of(node: &NodeRef<'_>) -> String {
    let mut lines = vec![String::new()];
    for inner in node.descendants_it() {
        match lines.last_mut() {
            Some(line) if inner.is_text() => *line += &inner.text(),
            _ if inner.has_name("br") => lines.push(String::new()),
            _ => {}
        }
    }
    let mut text = String::new();
    for line in lines.iter().map(|line| one_line(line)) {
        if is_divided(&text, &line) {
            text.pop();
        } else {
            text.push(' ');
        }
        text += &line;
    }
    text
}

/// The title of a document without what a page writes behind it, for example its size.
fn title_of(link: &str) -> String {
    let title = clean(link, usize::MAX);
    let lower = title.to_lowercase();
    // Lengths can differ in small letters, but not before these signs in German texts.
    let end = ["(pdf/", ".pdf (", "öffnet sich in einem neuen fenster"]
        .into_iter()
        .filter_map(|sign| lower.find(sign))
        .min();
    let title = title.get(..end.unwrap_or(title.len())).unwrap_or(&title);
    clean(title, MAX_TITLE)
}

fn is_pdf(address: &str) -> bool {
    // It can also stand behind a question mark (SH).
    address
        .to_lowercase()
        .split(['?', '&', '#'])
        .any(|part| part.ends_with(".pdf"))
}

/// Where a relative address of this page leads from.
fn base_of(page: &Document, address: &Url) -> Url {
    let base = page.select("base[href]").attr("href");
    let base = base.and_then(|base| address.join(&base).ok());
    base.unwrap_or_else(|| address.clone())
}

struct Reader<'a> {
    list: &'a List,
    page: &'a Page,
    base: Url,
    entries: Vec<Entry>,
}

impl<'a> Reader<'a> {
    fn new(list: &'a List, page: &'a Page, base: Url) -> Self {
        Self {
            list,
            page,
            base,
            entries: Vec::new(),
        }
    }

    fn is_marked(&self, text: &str) -> bool {
        let marks = self.list.marks;
        marks.is_empty() || marks.iter().any(|mark| text.starts_with(mark))
    }

    /// Keeps a document. A curriculum whose address cannot be used makes the whole list doubtful.
    fn add(
        &mut self,
        href: &str,
        title: String,
        is_curriculum: bool,
    ) -> Result<Option<&mut Entry>, OfficialProblem> {
        let address = self.base.join(href.trim()).ok();
        let hosts = self.list.hosts;
        let is_foreign = |address: &Url| {
            let host = address.host_str();
            host.is_some_and(|host| !hosts.contains(&host))
        };
        let is_missed = is_curriculum && !address.as_ref().is_some_and(is_foreign);
        let is_usable =
            |it: &Url| super::is_address(it) && (is_foreign(it) || super::is_own(it, hosts));
        let Some(address) = address.filter(is_usable) else {
            return match is_missed {
                true => changed("the address of a curriculum cannot be used"),
                false => Ok(None),
            };
        };
        if self.entries.iter().any(|one| one.address == address) {
            return Ok(None);
        }
        if self.entries.len() == MAX_ENTRIES {
            return changed("it is far too long");
        }
        let about = Some(self.page.about).filter(|about| !about.is_empty());
        self.entries.push(Entry {
            years: years_in(&title),
            about: about.map(str::to_owned).into_iter().collect(),
            is_foreign: is_foreign(&address),
            address,
            title,
            subjects: String::new(),
            schools: Vec::new(),
            is_curriculum,
        });
        Ok(self.entries.last_mut())
    }

    fn finish(self) -> Entries {
        let count = self.entries.iter().filter(|one| one.is_curriculum).count();
        match count >= self.page.least {
            true => Ok(self.entries),
            false => changed(&format!("it has only {count} curricula")),
        }
    }
}

/// The documents of a page that has all of them.
pub(super) fn read(list: &List, page: &Page, address: &Url, html: &str) -> Entries {
    let document = Document::from(html);
    let mut reader = Reader::new(list, page, base_of(&document, address));
    match list.form {
        Form::Links | Form::LinksBelowSubjects => read_links(&mut reader, &document)?,
        Form::Entries => read_entries(&mut reader, &document)?,
        Form::Results => read_results(&mut reader, &document)?,
        Form::SubjectsWithTables | Form::SubjectsWithLinks => {
            return changed("it has no documents itself");
        }
    }
    reader.finish()
}

/// The subjects of a state with a page for each of them.
pub(super) fn read_subjects(
    page: &Page,
    address: &Url,
    html: &str,
) -> Result<Vec<(String, Url)>, OfficialProblem> {
    let document = Document::from(html);
    let base = base_of(&document, address);
    // Its pages are below it: ".../faecher/" has ".../faecher/physik/", and ".../faecher.html" has ".../faecher/physik.html".
    let below = address
        .path()
        .trim_end_matches(".html")
        .trim_end_matches('/');
    let below = format!("{below}/");
    let mut subjects = Vec::<(String, Url)>::new();
    for link in document.select("a[href]").nodes() {
        let Some(address) = link.attr("href").and_then(|href| base.join(&href).ok()) else {
            continue;
        };
        let name = clean(&text_of(link), MAX_TITLE);
        let is_page = address.query().is_none()
            && address.fragment().is_none()
            && address.host_str() == base.host_str()
            && address
                .path()
                .strip_prefix(&below)
                .is_some_and(|rest| !rest.is_empty());
        if is_page && !name.is_empty() && subjects.iter().all(|(_, known)| *known != address) {
            subjects.push((name, address));
        }
    }
    match subjects.len() >= page.least {
        true => Ok(subjects),
        false => changed(&format!("it has only {} subjects", subjects.len())),
    }
}

/// The documents of the page of one subject.
pub(super) fn read_subject(list: &List, address: &Url, html: &str) -> Entries {
    let page = Page {
        address: "",
        about: "",
        least: 1,
    };
    let document = Document::from(html);
    let mut reader = Reader::new(list, &page, base_of(&document, address));
    match list.form {
        Form::SubjectsWithTables => read_tables(&mut reader, &document)?,
        _ => read_links(&mut reader, &document)?,
    }
    reader.finish()
}

fn read_links(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
    let is_heading = |node: &NodeRef<'_>| {
        ["h1", "h2", "h3", "h4", "h5"]
            .iter()
            .any(|name| node.has_name(name))
    };
    let (mut heading, mut sentence) = (String::new(), String::new());
    for node in document.root().descendants_it() {
        if is_heading(&node) {
            heading = clean(&text_of(&node), MAX_TITLE);
            sentence.clear();
        } else if node.has_name("p") {
            let text = clean(&text_of(&node), MAX_REMARK);
            if !text.is_empty() && !node.descendants_it().any(|inner| inner.has_name("a")) {
                sentence = text;
            }
        }
        let href = node
            .attr("href")
            .filter(|href| node.has_name("a") && is_pdf(href));
        let Some(href) = href else { continue };
        let mut title = title_of(&text_of(&node));
        // A picture that is a link as well.
        if title.is_empty() {
            continue;
        }
        let is_curriculum = reader.is_marked(&title);
        let is_below = matches!(reader.list.form, Form::LinksBelowSubjects);
        if is_below || title == "Download" {
            title = format!("{heading}: {title}");
        }
        let has_sentences = matches!(reader.list.form, Form::SubjectsWithLinks);
        if let Some(entry) = reader.add(&href, title, is_curriculum)? {
            entry.subjects = heading.clone();
            // The heading of a subject can say more, for example from when a new one counts (NW).
            if !has_sentences && is_about(&heading, &entry.title) {
                entry.about.push(heading.clone());
            }
            if has_sentences && !sentence.is_empty() {
                entry.about.push(sentence.clone());
            }
            entry.schools = schools_in_brackets(&entry.title);
        }
    }
    Ok(())
}

/// Whether a heading is about this document and says something that its title does not say.
fn is_about(heading: &str, title: &str) -> bool {
    let (heading, title) = (words(heading), words(title));
    let mut common = heading.iter().filter(|word| title.contains(word));
    let is_new = heading.iter().any(|word| !title.contains(word));
    // Shorter ones, for example "und", say nothing.
    is_new && common.any(|word| word.chars().count() > 3)
}

/// "Kerncurriculum Physik - Sekundarstufe I (Gymnasium)" (HE)
fn schools_in_brackets(title: &str) -> Vec<String> {
    let inner = title
        .trim_end()
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('));
    let school = inner.map(|(_, school)| school.trim());
    let known = ["Hauptschule", "Realschule", "Gymnasium"];
    let school = school.filter(|school| known.contains(school));
    school.map(str::to_owned).into_iter().collect()
}

#[derive(Deserialize)]
struct Given {
    name: String,
    extension: String,
    link: String,
    categories: Vec<u32>,
}

#[derive(Deserialize)]
struct Categories {
    title: String,
    /// The names by their numbers.
    items: HashMap<u32, String>,
}

fn read_entries(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
    fn parse<T: for<'de> Deserialize<'de>>(document: &Document, name: &str) -> Option<T> {
        let given = document.select(&format!("[{name}]")).attr(name)?;
        serde_json::from_str(&given).ok()
    }
    let given: Option<Vec<Given>> = parse(document, "data-files");
    let categories: Option<Vec<Categories>> = parse(document, "data-categories");
    let (Some(given), Some(categories)) = (given, categories) else {
        return changed("its entries cannot be read");
    };
    let count = document.select("[id^='amount-']").text();
    if count.trim().parse() != Ok(given.len()) {
        return changed("it says another number of entries");
    }
    let named = |title: &str| categories.iter().find(|one| one.title == title);
    let (Some(subjects), Some(schools)) = (named("Fach"), named("Schulart")) else {
        return changed("its subjects or types of schools are missing");
    };
    let names = |of: &Categories, numbers: &[u32]| {
        let names = numbers.iter().filter_map(|number| of.items.get(number));
        names.map(|name| clean(name, MAX_TITLE)).collect::<Vec<_>>()
    };
    for one in given {
        if one.extension.to_lowercase() != "pdf" {
            continue;
        }
        let title = clean(&one.name, MAX_TITLE);
        if let Some(entry) = reader.add(&one.link, title, true)? {
            entry.subjects = names(subjects, &one.categories).join(", ");
            entry.schools = names(schools, &one.categories);
            if !entry.schools.is_empty() {
                entry.about.push(entry.schools.join(", "));
            }
        }
    }
    Ok(())
}

/// The texts of the lines in a cell.
fn lines(cell: &NodeRef<'_>) -> Vec<String> {
    let lines = cell.children_it(false).filter(NodeRef::is_element);
    let lines = lines.map(|line| clean(&text_of(&line), MAX_REMARK));
    lines.filter(|line| !line.is_empty()).collect()
}

/// The cells of a table, row by row.
fn cells<'a>(table: &NodeRef<'a>) -> Vec<Vec<NodeRef<'a>>> {
    let rows = table.descendants_it().filter(|node| node.has_name("tr"));
    let cells = |row: NodeRef<'a>| {
        let cells = row.element_children().into_iter();
        let cells = cells.filter(|cell| cell.has_name("td") || cell.has_name("th"));
        cells.collect::<Vec<_>>()
    };
    rows.map(cells).filter(|cells| !cells.is_empty()).collect()
}

/// The texts in the first row of a table.
fn headings(table: &NodeRef<'_>) -> Vec<String> {
    let first = cells(table).into_iter().next().unwrap_or_default();
    let texts = first.iter().map(|cell| clean(&text_of(cell), MAX_TITLE));
    texts.collect()
}

/// The rows below the headings. Each has a cell for every heading.
fn rows<'a, const COUNT: usize>(
    table: &NodeRef<'a>,
) -> Result<Vec<[NodeRef<'a>; COUNT]>, OfficialProblem> {
    let rows = cells(table).into_iter().skip(1);
    let rows: Result<Vec<_>, _> = rows.map(<[NodeRef<'a>; COUNT]>::try_from).collect();
    rows.or_else(|_| changed("a row of its table has other cells"))
}

fn read_results(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
    const HEADINGS: [&str; 9] = [
        "Titel",
        "Dokumentenart",
        "Schulform",
        "Fach",
        "Hinweis",
        "Link",
        "gültig",
        "Download",
        "",
    ];
    let tables = document.select("table");
    let table = tables
        .nodes()
        .iter()
        .find(|table| headings(table) == HEADINGS);
    let Some(table) = table else {
        return changed("its table is missing");
    };
    let rows = rows::<{ HEADINGS.len() }>(table)?;
    let count = document.select(".alert-success").text();
    let count = clean(&count, MAX_TITLE);
    let said = count
        .split_once(" Ergebnisse")
        .and_then(|(count, _)| count.parse().ok());
    if said != Some(rows.len()) {
        return changed("it says another number of results");
    }
    for row in rows {
        let title = clean(&text_of(&row[0]), MAX_TITLE);
        let is_curriculum = reader.is_marked(&clean(&text_of(&row[1]), MAX_TITLE));
        let schools = lines(&row[2]);
        // "ab 2015-08-01 01.08.2015": the first one is only there to sort by.
        let since = clean(&text_of(&row[6]), MAX_REMARK);
        let since = since.split(' ').filter(|word| word.split('-').count() != 3);
        let since = since.collect::<Vec<_>>().join(" ");
        let links: Vec<_> = row[7]
            .descendants_it()
            .filter(|node| node.has_name("a"))
            .collect();
        for link in &links {
            let (Some(href), Some(name)) = (link.attr("href"), link.attr("title")) else {
                continue;
            };
            if !is_pdf(&name) {
                continue;
            }
            let Some(entry) = reader.add(&href, title.clone(), is_curriculum)? else {
                continue;
            };
            entry.about.push(schools.join(", "));
            entry.about.extend(lines(&row[4]));
            if !since.is_empty() {
                entry.about.push(format!("gültig {since}"));
            }
            if links.len() > 1 {
                entry.about.push(clean(&name, MAX_TITLE));
            }
            entry
                .about
                .retain(|text| !text.is_empty() && !text.contains("://"));
            entry.subjects = lines(&row[3]).join(", ");
            // "und 3 weitere."
            let is_whole = schools.last().is_none_or(|last| !last.contains(" weitere"));
            entry.schools = if is_whole {
                schools.clone()
            } else {
                Vec::new()
            };
        }
    }
    Ok(())
}

fn read_tables(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
    let is_known = |table: &&NodeRef<'_>| {
        let headings = headings(table);
        let headings: Vec<_> = headings.iter().map(String::as_str).collect();
        matches!(
            headings[..],
            ["Bezeichnung", "Schulart", "Jahrgangsstufe" | "Klassenstufe"]
        )
    };
    let tables = document.select("table");
    for table in tables.nodes().iter().filter(is_known) {
        for row in rows::<3>(table)? {
            let name = clean(&text_of(&row[0]), MAX_REMARK);
            let schools = clean(&text_of(&row[1]), MAX_REMARK);
            let years = clean(&text_of(&row[2]), MAX_TITLE);
            for link in row[0].descendants_it().filter(|node| node.has_name("a")) {
                let Some(href) = link.attr("href").filter(|href| is_pdf(href)) else {
                    continue;
                };
                let title = title_of(&text_of(&link));
                if title.is_empty() {
                    continue;
                }
                let remark = name.strip_prefix(&title).unwrap_or_default().trim();
                // Everything in this table is a curriculum, also with a slip in its name.
                if let Some(entry) = reader.add(&href, title.clone(), true)? {
                    if !schools.is_empty() {
                        entry.about.push(schools.clone());
                    }
                    if !years.is_empty() {
                        entry.about.push(format!("Jahrgangsstufe {years}"));
                    }
                    if !remark.is_empty() {
                        entry.about.push(remark.into());
                    }
                    entry.years = years_in(&format!("Jahrgangsstufe {years}"));
                    let schools = schools.split(',').map(str::trim);
                    entry.schools = schools
                        .filter(|it| !it.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
            }
        }
    }
    Ok(())
}

/// Documents with the same title also show the name of their file: sometimes only that says which one is newer (BB).
pub(super) fn tell_apart(entries: &mut [Entry]) {
    let mut seen = HashSet::new();
    let titles = entries
        .iter()
        .map(|one| (one.title.clone(), one.about.clone()));
    let twice: HashSet<_> = titles.filter(|one| !seen.insert(one.clone())).collect();
    for entry in entries {
        if !twice.contains(&(entry.title.clone(), entry.about.clone())) {
            continue;
        }
        let name = entry
            .address
            .path_segments()
            .and_then(|mut parts| parts.next_back());
        // What stands in it is only shown.
        let name = name
            .map(|name| clean(name, MAX_TITLE))
            .filter(|name| is_pdf(name));
        entry.about.extend(name);
    }
}
