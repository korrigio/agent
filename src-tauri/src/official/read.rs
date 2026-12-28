//! Reads the documents out of a list, and what the page of a single plan has. What a site sends is untrusted: a list is read as a
//! whole or not at all, and its texts are only texts.

use std::collections::{HashMap, HashSet};

use dom_query::{Document, NodeRef};
use serde::Deserialize;
use url::Url;

use super::OfficialProblem;
use super::fits::years_in;
use super::lists::{Form, List, Page};
use super::text::{Layout, Section, Text, put_together, read_plan, read_section};
use crate::agent::{is_divided, words};
use crate::one_line;

/// The longest list has 310.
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
    /// The app does not load it: it is on another computer, or the site does not want programs there.
    pub is_out_of_reach: bool,
}

type Entries = Result<Vec<Entry>, OfficialProblem>;

pub(super) fn changed<T>(why: &str) -> Result<T, OfficialProblem> {
    eprintln!("a list or a plan is not as the app knows it: {why}");
    Err(OfficialProblem::Changed)
}

/// One line without the signs for dividing words, and not too long.
pub(super) fn clean(text: &str, most: usize) -> String {
    let seen = one_line(&text.replace('\u{ad}', ""));
    match seen.char_indices().nth(most) {
        Some((end, _)) => format!("{} …", seen[..end].trim_end()),
        None => seen,
    }
}

/// What stands in a part of a page. A line can end in the middle of a word: "Gesellschafts-<br>wissenschaften" (MV).
pub(super) fn text_of(node: &NodeRef<'_>) -> String {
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
        let is_out_of_reach = is_foreign(&address);
        let entry = self.keep(address, title, is_curriculum, is_out_of_reach)?;
        Ok(Some(entry))
    }

    /// The same without a look at its address.
    fn keep(
        &mut self,
        address: Url,
        title: String,
        is_curriculum: bool,
        is_out_of_reach: bool,
    ) -> Result<&mut Entry, OfficialProblem> {
        if self.entries.len() == MAX_ENTRIES {
            return changed("it is far too long");
        }
        let about = Some(self.page.about).filter(|about| !about.is_empty());
        self.entries.push(Entry {
            years: years_in(&title),
            about: about.map(str::to_owned).into_iter().collect(),
            is_out_of_reach,
            address,
            title,
            subjects: String::new(),
            schools: Vec::new(),
            is_curriculum,
        });
        Ok(self.entries.last_mut().expect("it was just put there"))
    }

    fn finish(self) -> Entries {
        // With other addresses than the app knows, all plans of BW would be out of reach.
        let has_plans = matches!(self.list.form, Form::Plans);
        let is_there = |one: &&Entry| one.is_curriculum && !(has_plans && one.is_out_of_reach);
        let count = self.entries.iter().filter(is_there).count();
        match count >= self.page.least {
            true => Ok(self.entries),
            false => changed(&format!("it has only {count} curricula")),
        }
    }
}

/// The documents of a page that has all of them.
pub(super) fn read(list: &List, page: &Page, address: &Url, html: &str) -> Entries {
    // A sitemap is no page: it only has addresses.
    let document = Document::from(if matches!(list.form, Form::Sitemap) {
        ""
    } else {
        html
    });
    let mut reader = Reader::new(list, page, base_of(&document, address));
    match list.form {
        Form::Links | Form::LinksBelowSubjects => read_links(&mut reader, &document)?,
        Form::Entries => read_entries(&mut reader, &document)?,
        Form::Results => read_results(&mut reader, &document)?,
        Form::Plans => read_plans(&mut reader, &document)?,
        Form::Sitemap => read_sitemap(&mut reader, html)?,
        Form::SubjectsWithTables | Form::SubjectsWithLinks | Form::Answers => {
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

pub(super) fn is_heading(node: &NodeRef<'_>) -> bool {
    ["h1", "h2", "h3", "h4", "h5", "h6"]
        .iter()
        .any(|name| node.has_name(name))
}

fn read_links(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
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

/// The plans of BW.
fn read_plans(reader: &mut Reader<'_>, document: &Document) -> Result<(), OfficialProblem> {
    const HEADINGS: [&str; 4] = [
        "Kürzel",
        "Version",
        "Fachbezeichnung mit Fassung",
        "Datum (Fassung)",
    ];
    let tables = document.select("table");
    let mut tables = tables.nodes().iter();
    let Some(table) = tables.find(|table| headings(table) == HEADINGS) else {
        return changed("its table is missing");
    };
    for row in rows::<{ HEADINGS.len() }>(table)? {
        let [_, version, name, since] = row.map(|cell| (clean(&text_of(&cell), MAX_TITLE), cell));
        // Some rows are empty.
        if name.0.is_empty() {
            continue;
        }
        let link = name.1.descendants_it().find(|node| node.has_name("a"));
        let Some(href) = link.and_then(|link| link.attr("href")) else {
            return changed("a plan has no address");
        };
        let (version, since) = (version.0, since.0);
        // The first version does not say so.
        let title = match name.0.contains("(V") {
            true => name.0,
            false => format!("{} ({version})", name.0),
        };
        let begins = [
            "/,Lde/BP2016BW_ALLG_",
            "/,Lde/DE_BW_BILDUNGSPLAENE_GEN2X_BPBW_ALLG_",
        ];
        let address = reader.base.join(href.trim()).ok();
        let is_plan = |it: &Url| begins.iter().any(|begin| it.path().starts_with(begin));
        if let Some(address) = address.filter(|it| super::is_address(it) && !is_plan(it)) {
            // Several of them lead to the same page, which only has PDFs.
            let (is_curriculum, is_out_of_reach) = (true, true);
            reader.keep(address, title, is_curriculum, is_out_of_reach)?;
        } else if let Some(entry) = reader.add(&href, title, true)? {
            entry.about.push(format!("Fassung {version} vom {since}"));
        }
    }
    Ok(())
}

/// The names of subjects in BY that its addresses only have in short.
const SHORT_NAMES: &[(&str, &str)] = &[
    ("ar", "Archäologie"),
    ("biolog-chem-praktikum", "Biologisch-chemisches Praktikum"),
    ("buchfuehrung", "Buchführung"),
    (
        "bwl-rechnungswesen",
        "Betriebswirtschaftslehre / Rechnungswesen",
    ),
    ("chi", "Chinesisch"),
    ("daz", "Deutsch als Zweitsprache"),
    ("ernaehrung_und_gesundheit", "Ernährung und Gesundheit"),
    ("es", "Ernährung und Soziales"),
    ("franzoesisch", "Französisch"),
    ("geol", "Geologie"),
    ("gpg", "Geschichte/Politik/Geographie"),
    ("ir", "Israelitische Religionslehre"),
    ("it", "Informationstechnologie"),
    ("iu", "Islamischer Unterricht"),
    ("nt", "Natur und Technik"),
    ("nt_gym", "Natur und Technik"),
    ("or", "Orthodoxe Religionslehre"),
    ("pln", "Polnisch"),
    ("ps", "Psychologie"),
    ("pug", "Politik und Gesellschaft"),
    (
        "sozialwissenschaftl-arbeitsfelder",
        "Sozialwissenschaftliche Arbeitsfelder",
    ),
    ("stb", "Tanz- und Bewegungskünstetheater"),
    ("sug", "Sport und Gesellschaft"),
    ("t", "Technik"),
    ("tast", "Tastschreiben"),
    ("tr", "Türkisch"),
    ("tsh", "Tschechisch"),
    ("tuf", "Theater und Film"),
    ("wib", "Wirtschaft und Beruf"),
    ("wik", "Wirtschaft und Kommunikation"),
];

/// The same for the different plans of one subject and year, where possible in the words on their pages. Those have the branches of
/// the Gymnasium, like NTG, only in short. Looked at on 2026-12-28.
const VARIANTS: &[(&str, &str)] = &[
    ("erhoeht", "erhöhtes Anforderungsniveau"),
    ("grundlegend", "grundlegendes Anforderungsniveau"),
    (
        "grundlegend-1-2-3",
        "grundlegendes Anforderungsniveau, 1. bis 3. Fremdsprache",
    ),
    (
        "grundlegend-3",
        "grundlegendes Anforderungsniveau, 3. Fremdsprache",
    ),
    (
        "grundlegend-spaet",
        "grundlegendes Anforderungsniveau, spät beginnend",
    ),
    (
        "grundlegend-astro",
        "grundlegendes Anforderungsniveau, Astrophysik",
    ),
    (
        "grundlegend-bio",
        "grundlegendes Anforderungsniveau, Biophysik",
    ),
    ("vertieft", "Vertiefungskurs"),
    // Branches of the Gymnasium, in Chemie, Informatik, and Wirtschaft und Recht.
    ("andere", "HG, SG, NTG, MuG, SWG"),
    ("ch", "HG, SG, MuG, WWG, SWG"),
    ("ch-ntg", "NTG"),
    ("mug_swg_sg", "HG, SG, MuG, SWG"),
    ("ntg", "NTG"),
    ("wsg-w", "WWG"),
    ("wwg", "WWG"),
    // For Politik und Gesellschaft. Which branch has how many lessons is different in each year.
    ("einstuendig", "einstündig"),
    ("zweistuendig", "zweistündig"),
    ("dreistuendig", "dreistündig"),
    ("basis_sport", "Basissport"),
    ("diff_sport", "Differenzierter Sport"),
    ("regulaer", "regulär"),
    ("spaet", "spät beginnend"),
    ("spaet-fremdsprache", "spät beginnende Fremdsprache"),
    ("1fs", "1. Fremdsprache"),
    ("2fs", "2. Fremdsprache"),
    ("fs3", "3. Fremdsprache"),
    ("1-fremdsprache", "1. Fremdsprache"),
    ("2-fremdsprache", "2. Fremdsprache"),
    ("1-2-fremdsprache", "1. und 2. Fremdsprache"),
    ("3-fremdsprache", "3. Fremdsprache"),
    ("mittlere-reife-klasse", "Mittlere-Reife-Klasse"),
    ("mittlere-reife-zug", "Mittlere-Reife-Zug"),
];

/// A part of an address in the words of the state. One that the app does not know stays as it is, only with spaces and capitals.
fn written(part: &str, known: &[(&str, &str)]) -> String {
    if let Some((_, name)) = known.iter().find(|(short, _)| *short == part) {
        return (*name).into();
    }
    if let Some(groups) = part.strip_prefix("wpfg") {
        return format!("Wahlpflichtfächergruppe {groups}");
    }
    let capital = |word: &str| match word {
        "und" => word.to_owned(),
        _ => {
            let mut signs = word.chars();
            let first = signs.next().into_iter().flat_map(char::to_uppercase);
            first.chain(signs.clone()).collect()
        }
    };
    let words = part.split(['-', '_']).map(capital);
    words.collect::<Vec<_>>().join(" ")
}

/// The plans of one type of school in BY: ".../fachlehrplan/gymnasium/12/physik/grundlegend".
fn read_sitemap(reader: &mut Reader<'_>, sitemap: &str) -> Result<(), OfficialProblem> {
    let school = reader.page.about;
    for rest in sitemap.split("<loc>").skip(1) {
        let Some((address, _)) = rest.split_once("</loc>") else {
            return changed("an address has no end");
        };
        let Ok(mut address) = Url::parse(address.trim()) else {
            continue;
        };
        // Some plans are there again for each of their entries.
        address.set_fragment(None);
        let parts: Vec<_> = address.path().split('/').skip(1).collect();
        let ["fachlehrplan", of, year, subject, variants @ ..] = &parts[..] else {
            continue;
        };
        let (true, Ok(year)) = (*of == school.to_lowercase(), year.parse::<u8>()) else {
            continue;
        };
        let title = clean(
            &format!("{} {year}", written(subject, SHORT_NAMES)),
            MAX_TITLE,
        );
        let variants = variants.iter().map(|part| match (*subject, year, *part) {
            // Its page says NTG, unlike those of the years 9 and 10 with the same ending.
            ("chemie", 11, "ch") => written("ntg", VARIANTS),
            (_, _, part) => written(part, VARIANTS),
        });
        let variants = clean(&variants.collect::<Vec<_>>().join(", "), MAX_REMARK);
        if let Some(entry) = reader.add(address.as_str(), title, true)? {
            entry.years = Some((year, year));
            entry.about.push(format!("Jahrgangsstufe {year}"));
            if !variants.is_empty() {
                entry.about.push(variants);
            }
        }
    }
    Ok(())
}

/// The page behind an answer of SN, which is a text in a script.
fn page_in(answer: &str) -> Result<Document, OfficialProblem> {
    let mut signs = answer.trim_start().chars();
    let mut page = String::with_capacity(answer.len());
    if signs.next() == Some('\'') {
        while let Some(sign) = signs.next() {
            match sign {
                '\'' => return Ok(Document::from(page)),
                '\\' => match signs.next() {
                    Some('n' | 'r' | 't') => page.push(' '),
                    Some(sign) => page.push(sign),
                    None => break,
                },
                _ => page.push(sign),
            }
        }
    }
    changed("an answer is no complete text")
}

/// The value with this name behind the question mark, if it is a number. Only numbers come out of the answers of SN.
fn number_in(address: &Url, name: &str) -> Option<u32> {
    let (_, value) = address.query_pairs().find(|(key, _)| key == name)?;
    value.parse().ok()
}

/// The subjects of a type of school in SN, with the addresses of the answers that have their plans.
pub(super) fn read_answer_subjects(
    page: &Page,
    address: &Url,
    answer: &str,
) -> Result<Vec<(String, Url)>, OfficialProblem> {
    let document = page_in(answer)?;
    let school = address.query_pairs().filter(|(key, _)| key == "rsargs[]");
    let school = school.map(|(_, value)| value).nth(1).unwrap_or_default();
    let mut subjects = Vec::new();
    for link in document.select("a[href*='showAuswahlFach(']").nodes() {
        // "javascript:showAuswahlFach(1, 21, 'f', 1)"
        let href = link.attr("href").unwrap_or_default();
        let number = href.split(',').nth(1).map(|number| number.trim().parse());
        let Some(Ok::<u32, _>(number)) = number else {
            return changed("a subject has no number");
        };
        let mut address = address.clone();
        // The last number is only for vocational schools.
        address.set_query(Some(&format!(
            "rs=onchangeLehrplansucheFach2&rsargs[]=1&rsargs[]={school}&rsargs[]={number}&rsargs[]=0"
        )));
        subjects.push((clean(&text_of(link), MAX_TITLE), address));
    }
    match subjects.len() >= page.least {
        true => Ok(subjects),
        false => changed(&format!("it has only {} subjects", subjects.len())),
    }
}

/// The plans of one subject in SN. Materials stand below them.
pub(super) fn read_answer(list: &List, page: &Page, address: &Url, answer: &str) -> Entries {
    let document = page_in(answer)?;
    let page = Page { least: 1, ..*page };
    let mut reader = Reader::new(list, &page, address.clone());
    for link in document.select("a[href*='lplanid=']").nodes() {
        let href = link.attr("href").and_then(|href| address.join(&href).ok());
        let Some(number) = href.and_then(|href| number_in(&href, "lplanid")) else {
            return changed("a plan has no number");
        };
        // "Physik", " (2004)", ", Überarbeitung 2026"
        let beside = link.parent().map(|parent| parent.element_children());
        let beside = beside.unwrap_or_default().into_iter();
        let beside = beside.filter(|one| one.has_name("span"));
        let mut beside = beside.map(|one| clean(&text_of(&one), MAX_REMARK));
        let title = format!("{} {}", text_of(link), beside.next().unwrap_or_default());
        let title = clean(&title, MAX_TITLE);
        let address = format!("/lplandb/lehrplan/{number}");
        if let Some(entry) = reader.add(&address, title, true)? {
            let beside = beside.map(|text| text.trim_start_matches([',', ' ']).to_owned());
            entry.about.extend(beside.filter(|text| !text.is_empty()));
        }
    }
    reader.finish()
}

/// Where the page of a plan in SN has its PDF.
pub(super) fn read_pdf_link(address: &Url, html: &str) -> Result<Url, OfficialProblem> {
    let number = address.path().rsplit('/').next().unwrap_or_default();
    let begin = format!("/lplandb/lehrplan/file/{number}/");
    let document = Document::from(html);
    let links = document.select("a[href]");
    let links = links.nodes().iter().filter_map(|link| link.attr("href"));
    let mut links = links.filter_map(|href| address.join(&href).ok());
    match links.find(|link| link.path().starts_with(&begin)) {
        Some(link) => Ok(link),
        None => changed("the page of a plan has no PDF"),
    }
}

/// How much of a plan its page has.
pub(super) enum Plan {
    Whole(Text),
    /// The pages that together are the plan.
    Tree(Vec<Url>),
}

/// The title of a plan in BY, and its text.
pub(super) fn read_year(html: &str) -> Result<(String, Text), OfficialProblem> {
    let document = Document::from(html);
    // "Fachlehrplan", "Physik 8", "Gymnasium, Physik, Jahrgangsstufe 8"
    let title = document.select("#content__intro h1");
    let title = title.nodes().first().map(text_of).unwrap_or_default();
    let last = document.select("#content__intro h1 small:last-child");
    let last = last.nodes().last().map(text_of).unwrap_or_default();
    let (title, last) = (clean(&title, MAX_REMARK), clean(&last, MAX_REMARK));
    let title = title.strip_suffix(&last).unwrap_or(&title).trim();
    if title.is_empty() {
        return changed("a plan has no title");
    }
    let layout = Layout {
        contents: "#flyer a[href^='#']",
        text: "#content__sections",
        left_out: &["footer"],
    };
    let sections = read_plan(&document, title, &layout)?;
    Ok((title.into(), put_together(&sections)?))
}

/// The largest tree that was seen has 47.
const MAX_BRANCHES: usize = 80;

/// The page of a plan in BW: a new one has all its text, an old one only links.
pub(super) fn read_bw(address: &Url, title: &str, html: &str) -> Result<Plan, OfficialProblem> {
    let document = Document::from(html);
    let contents = "ul.nav-list a[href^='#']";
    if document.select(contents).exists() {
        let layout = Layout {
            contents,
            text: "#textcontent",
            left_out: &["references_icons", "references_boxes", "figure__copyright"],
        };
        let sections = read_plan(&document, title, &layout)?;
        return Ok(Plan::Whole(put_together(&sections)?));
    }
    let links = document.select(&format!("main .{BW_CONTENTS} a[href]"));
    let mut branches = Vec::new();
    for link in links.nodes() {
        let branch = link.attr("href").and_then(|href| address.join(&href).ok());
        let Some(mut branch) = branch else {
            return changed("a page of a plan has no address");
        };
        branch.set_fragment(None);
        if !branches.contains(&branch) {
            branches.push(branch);
        }
    }
    match branches.len() {
        1..=MAX_BRANCHES => Ok(Plan::Tree(branches)),
        count => changed(&format!("a plan has {count} pages")),
    }
}

const BW_CONTENTS: &str = "composedcontent-ls_bp_fach";

/// One page of an old plan in BW.
pub(super) fn read_branch(html: &str) -> Result<Section, OfficialProblem> {
    let document = Document::from(html);
    // "Bildungspläne 2016", "Gymnasium" and the plan stand above every page.
    let above = document.select(".breadcrumb__item-label");
    let above = above.nodes().iter().skip(3);
    let above: Vec<_> = above.map(|one| clean(&text_of(one), MAX_TITLE)).collect();
    let main = document.select("main");
    let Some(main) = main.nodes().first().filter(|_| !above.is_empty()) else {
        return changed("a page of a plan has no heading or no text");
    };
    let left_out = [
        BW_CONTENTS,
        "breadcrumb",
        "BP_LEFTHAND",
        "BP_RIGHTHAND",
        "bereichsnavigationDiv",
        "bildungsplan-download-link",
        "bplink-cont",
        // Links to the other pages of the plan. Those in a text have another class.
        "link--internal",
        "uhlayercont",
    ];
    read_section(*main, above, &left_out)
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
