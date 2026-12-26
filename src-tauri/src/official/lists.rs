//! Where each state has the lists of its curricula, and what is special about them. All of them were looked at on 2026-12-26, with
//! their `robots.txt` and their terms of use. An address here can only be corrected by a new version of the app: that keeps the app
//! from ever being sent elsewhere, and until then the teacher adds the file by hand.
//!
//! By hand for good: HB forbids to store its documents, SL refuses programs, and TH allows only a few search engines.
//!
//! BW and BY have the texts as web pages. BW has PDFs of them too, but its `robots.txt` forbids programs to load them.

use crate::agent::Level;
use crate::calendar::FederalState;

/// How a list is written.
#[derive(Clone, Copy)]
pub(super) enum Form {
    /// Links to documents below headings.
    Links,
    /// The same, but the link says only what kind of document it is, and the heading says the subject.
    LinksBelowSubjects,
    /// Entries in an attribute (RP).
    Entries,
    /// What a search has found, as a table (NI).
    Results,
    /// A page for each subject with a table of its documents (MV).
    SubjectsWithTables,
    /// A page for each subject with links, and sentences above them that say from when they count (SH).
    SubjectsWithLinks,
    /// What the script of a page gets, for all subjects and then for each one (SN). A plan has a page that links its PDF.
    Answers,
    /// All pages of the site (BY). A plan is one of them.
    Sitemap,
    /// A table of plans, each of which is one page or a tree of them (BW).
    Plans,
}

pub(super) struct Page {
    pub address: &'static str,
    /// What the page is about, if its documents do not say it themselves.
    pub about: &'static str,
    /// With fewer curricula, or subjects, it is not the page that the app knows. About half of what was there.
    pub least: usize,
}

pub(super) struct List {
    /// The only computers that the app asks, for the lists and for the documents.
    pub hosts: &'static [&'static str],
    pub form: Form,
    /// How the titles of the curricula begin. Everything else in the list is only beside them. Empty if they have only the subject.
    pub marks: &'static [&'static str],
    /// Stands before a title that has only the subject when it is stored.
    pub name: &'static str,
    /// Together they are the whole list.
    pub pages: &'static [Page],
}

const BB_HOST: &str = "bildungsserver.berlin-brandenburg.de";

/// The last number is how many plans there are: with one the answer is this plan and not the subjects.
const SN_GYMNASIUM: Page = Page {
    address: "https://www.schulportal.sachsen.de/lplandb/?rs=onchangeLehrplansucheSchulart2&rsargs[]=1&rsargs[]=2&rsargs[]=2",
    about: "Gymnasium",
    least: 21,
};
const SN_OBERSCHULE: Page = Page {
    address: "https://www.schulportal.sachsen.de/lplandb/?rs=onchangeLehrplansucheSchulart2&rsargs[]=1&rsargs[]=4&rsargs[]=2",
    about: "Oberschule",
    least: 12,
};
const BY_SITEMAP: &str = "https://www.lehrplanplus.bayern.de/sitemap.xml";

/// The computers of a state, also of one whose list depends on the type of the school.
fn hosts(state: FederalState) -> &'static [&'static str] {
    use FederalState::*;
    match state {
        BB => &[BB_HOST],
        // Some documents are on the server of Brandenburg.
        BE => &["www.berlin.de", "berlin.de", BB_HOST],
        BW => &["www.bildungsplaene-bw.de"],
        BY => &["www.lehrplanplus.bayern.de"],
        HE => &["kultus.hessen.de"],
        HH => &["www.hamburg.de", "dokumente.hamburg.de"],
        MV => &["www.bildung-mv.de"],
        NI => &["cuvo.nibis.de"],
        NW => &["lehrplannavigator.nrw.de"],
        RP => &["bildung.rlp.de"],
        SH => &["fachportal.lernnetz.de"],
        SN => &["www.schulportal.sachsen.de"],
        ST => &["www.bildung-lsa.de"],
        HB | SL | TH => &[],
    }
}

pub(super) const STATES: [FederalState; 13] = {
    use FederalState::*;
    [BB, BE, BW, BY, HE, HH, MV, NI, NW, RP, SH, SN, ST]
};

/// All computers of all states.
pub(super) fn all_hosts() -> impl Iterator<Item = &'static str> {
    STATES.into_iter().flat_map(hosts).copied()
}

/// Whether the app can read the list of this state for some type of school.
pub(super) fn is_known(state: FederalState) -> bool {
    !hosts(state).is_empty()
}

/// The list for this type of school, as `src/schools.ts` names it. Nothing if the way by hand is the only one.
pub(super) fn list(state: FederalState, school: &str, level: Level) -> Option<List> {
    use FederalState::*;
    let is_upper = level == Level::Upper;
    if school == "Förderschule" && (is_upper || !matches!(state, BB | BE | NI | RP)) {
        return None;
    }
    // Types of schools that lead to the Abitur themselves.
    if is_upper && !has_upper_level(state, school) {
        return None;
    }
    let (form, marks, name, pages): (_, &[&str], _, &[Page]) = match state {
        BB if is_upper => (
            Form::Links,
            &[],
            "Rahmenlehrplan",
            &[Page {
                address: "https://bildungsserver.berlin-brandenburg.de/curricula-gost-bb",
                about: "Gymnasiale Oberstufe",
                least: 22,
            }],
        ),
        BB => (
            Form::Links,
            &[],
            "Rahmenlehrplan",
            &[Page {
                address: "https://bildungsserver.berlin-brandenburg.de/unterricht/rahmenlehrplaene/jahrgangsstufen-1-10",
                about: "Jahrgangsstufen 1 bis 10",
                least: 18,
            }],
        ),
        BE if is_upper => (
            Form::Links,
            &[],
            "Rahmenlehrplan",
            &[Page {
                address: "https://www.berlin.de/sen/bildung/unterricht/faecher-rahmenlehrplaene/rahmenlehrplaene/oberstufe/",
                about: "Oberstufe",
                least: 21,
            }],
        ),
        BE => (
            Form::Links,
            &[],
            "Rahmenlehrplan",
            &[Page {
                address: "https://www.berlin.de/sen/bildung/unterricht/faecher-rahmenlehrplaene/rahmenlehrplaene/klasse-1-10/",
                about: "Klasse 1 bis 10",
                least: 16,
            }],
        ),
        BW => (
            Form::Plans,
            &[],
            "Bildungsplan",
            match school {
                "Gymnasium" => &[Page {
                    address: "https://www.bildungsplaene-bw.de/,Lde/30823692",
                    about: "Gymnasium",
                    least: 57,
                }],
                "Gemeinschaftsschule" if is_upper => &[Page {
                    address: "https://www.bildungsplaene-bw.de/,Lde/30877176",
                    about: "Oberstufe an Gemeinschaftsschulen",
                    least: 28,
                }],
                "Gemeinschaftsschule" | "Realschule" | "Werkrealschule oder Hauptschule" => {
                    &[Page {
                        address: "https://www.bildungsplaene-bw.de/,Lde/32179352",
                        about: "Gemeinsamer Bildungsplan der Sekundarstufe I",
                        least: 23,
                    }]
                }
                _ => return None,
            },
        ),
        BY => (
            Form::Sitemap,
            &[],
            "Lehrplan",
            match school {
                "Gymnasium" => &[Page {
                    address: BY_SITEMAP,
                    about: "Gymnasium",
                    least: 150,
                }],
                "Realschule" => &[Page {
                    address: BY_SITEMAP,
                    about: "Realschule",
                    least: 70,
                }],
                "Mittelschule" => &[Page {
                    address: BY_SITEMAP,
                    about: "Mittelschule",
                    least: 70,
                }],
                _ => return None,
            },
        ),
        HE if is_upper => (
            Form::Links,
            &["KCGO", "Kerncurriculum"],
            "Kerncurriculum",
            &[Page {
                address: "https://kultus.hessen.de/unterricht/kerncurricula-und-lehrplaene/kerncurricula/gymnasiale-oberstufe-ab-schuljahr-20242025-kerncurricula",
                about: "Gymnasiale Oberstufe",
                least: 15,
            }],
        ),
        HE => (
            Form::Links,
            &["Kerncurriculum"],
            "Kerncurriculum",
            &[Page {
                address: "https://kultus.hessen.de/unterricht/kerncurricula-und-lehrplaene/kerncurricula/sekundarstufe-i-kerncurricula",
                about: "",
                least: 31,
            }],
        ),
        HH if is_upper => (
            Form::Links,
            &[],
            "Bildungsplan",
            &[Page {
                address: "https://www.hamburg.de/politik-und-verwaltung/behoerden/bsfb/veroeffentlichungen/bildungsplaene/start-sek2-2022-123118",
                about: "Studienstufe",
                least: 19,
            }],
        ),
        HH if school == "Gymnasium" => (
            Form::Links,
            &[],
            "Bildungsplan",
            &[Page {
                address: "https://www.hamburg.de/politik-und-verwaltung/behoerden/bsfb/veroeffentlichungen/bildungsplaene/gym-seki-122942",
                about: "Gymnasium, Sekundarstufe I",
                least: 16,
            }],
        ),
        HH if school == "Stadtteilschule" => (
            Form::Links,
            &[],
            "Bildungsplan",
            &[Page {
                address: "https://www.hamburg.de/politik-und-verwaltung/behoerden/bsfb/veroeffentlichungen/bildungsplaene/stadtteilschule-2022-122976",
                about: "Stadtteilschule, Jahrgangsstufen 5 bis 11",
                least: 17,
            }],
        ),
        MV => (
            Form::SubjectsWithTables,
            &[],
            "Rahmenplan",
            &[Page {
                address: "https://www.bildung-mv.de/unterricht/rahmenplaene/rahmenplaene-fuer-die-allgemein-bildenden-faecher/",
                about: "",
                least: 17,
            }],
        ),
        NI if is_upper => (
            Form::Results,
            &[
                "Kerncurriculum",
                "Curriculare Vorgaben",
                "Rahmenrichtlinien",
            ],
            "Kerncurriculum",
            &[Page {
                address: "https://cuvo.nibis.de/cuvo.php?p=search&k0_0=Schulbereich&v0_0=Sek+II",
                about: "",
                least: 20,
            }],
        ),
        NI => (
            Form::Results,
            &[
                "Kerncurriculum",
                "Curriculare Vorgaben",
                "Rahmenrichtlinien",
            ],
            "Kerncurriculum",
            &[Page {
                address: "https://cuvo.nibis.de/cuvo.php?p=search&k0_0=Schulbereich&v0_0=Sek+I",
                about: "",
                least: 40,
            }],
        ),
        NW if is_upper => (
            Form::Links,
            &["Kernlehrplan"],
            "Kernlehrplan",
            // They count beside each other for different years.
            &[
                Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-ii/kernlehrplaene-fuer-die-gymnasiale-oberstufe-ab-sj-2013",
                    about: "Gymnasiale Oberstufe, ab Schuljahr 2013",
                    least: 1,
                },
                Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-ii/kernlehrplaene-fuer-die-gymnasiale-oberstufe-ab-sj-20222023",
                    about: "Gymnasiale Oberstufe, ab Schuljahr 2022/2023",
                    least: 1,
                },
                Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-ii/kernlehrplaene-fuer-die-gymnasiale-oberstufe-ab-sj-20272028",
                    about: "Gymnasiale Oberstufe, ab Schuljahr 2027/2028",
                    least: 18,
                },
            ],
        ),
        NW => (
            Form::Links,
            &["Kernlehrplan"],
            "Kernlehrplan",
            match school {
                "Gymnasium" => &[Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-i/kernlehrplaene-fuer-das-gymnasium-aufsteigend-ab-sj-20192020",
                    about: "Gymnasium, ab Schuljahr 2019/2020",
                    least: 20,
                }],
                "Hauptschule" => &[Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-i/kernlehrplaene-fuer-die-hauptschule",
                    about: "Hauptschule",
                    least: 15,
                }],
                "Realschule" => &[Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-i/realschule",
                    about: "Realschule",
                    least: 25,
                }],
                // The state has one list for both.
                "Gesamtschule" | "Sekundarschule" => &[Page {
                    address: "https://lehrplannavigator.nrw.de/sekundarstufe-i/kernlehrplaene-fuer-die-gesamtschule",
                    about: "Gesamt- und Sekundarschule",
                    least: 22,
                }],
                _ => return None,
            },
        ),
        RP => (
            Form::Entries,
            &[],
            "Lehrplan",
            &[Page {
                address: "https://bildung.rlp.de/lehrplaene",
                about: "",
                least: 60,
            }],
        ),
        SH => (
            Form::SubjectsWithLinks,
            &["Fachanforderungen"],
            "Fachanforderungen",
            &[Page {
                address: "https://fachportal.lernnetz.de/sh/fachanforderungen.html",
                about: "",
                least: 16,
            }],
        ),
        SN => (
            Form::Answers,
            &[],
            "Lehrplan",
            match school {
                "Gymnasium" => &[SN_GYMNASIUM],
                "Oberschule" => &[SN_OBERSCHULE],
                // It teaches by the plans of both.
                "Gemeinschaftsschule" if is_upper => &[SN_GYMNASIUM],
                "Gemeinschaftsschule" => &[SN_OBERSCHULE, SN_GYMNASIUM],
                _ => return None,
            },
        ),
        ST => (
            Form::LinksBelowSubjects,
            &[
                "Fachlehrplan",
                "Erprobungslehrplan",
                "Kurslehrplan",
                "Fachliche Orientierung",
            ],
            "Lehrplan",
            match school {
                "Gymnasium" => &[Page {
                    address: "https://www.bildung-lsa.de/informationsportal/unterricht/gymnasium/schulformbezogene_informationen/lehrplan.htm",
                    about: "Gymnasium",
                    least: 14,
                }],
                "Sekundarschule" => &[Page {
                    address: "https://www.bildung-lsa.de/informationsportal/unterricht/sekundarschule/schulformbezogene_informationen/lehrplan.htm",
                    about: "Sekundarschule",
                    least: 13,
                }],
                "Gemeinschaftsschule" => &[Page {
                    address: "https://www.bildung-lsa.de/informationsportal/unterricht/gemeinschaftsschule/lehrplan.htm",
                    about: "Gemeinschaftsschule",
                    least: 4,
                }],
                _ => return None,
            },
        ),
        // A type of another state: the teacher can have chosen another one since.
        HH => return None,
        HB | SL | TH => return None,
    };
    Some(List {
        hosts: hosts(state),
        form,
        marks,
        name,
        pages,
    })
}

fn has_upper_level(state: FederalState, school: &str) -> bool {
    use FederalState::*;
    let others: &[&str] = match state {
        BB | HE | MV | NI | NW => &["Gesamtschule"],
        BE => &["Gemeinschaftsschule", "Integrierte Sekundarschule"],
        HH => &["Stadtteilschule"],
        RP => &["Integrierte Gesamtschule"],
        BW | SH | SN => &["Gemeinschaftsschule"],
        _ => &[],
    };
    school == "Gymnasium" || others.contains(&school)
}

/// How a list names the schools of this type. Empty if the names of others exclude nothing.
pub(super) fn names_of_school(state: FederalState, school: &str) -> &'static [&'static str] {
    use FederalState::*;
    match (state, school) {
        // These schools teach by the documents for all three branches.
        (HE, "Gesamtschule" | "Mittelstufenschule") => &[],
        (_, "Gymnasium") => &["gymnasium", "gymnasien", "gymnasiale oberstufe - gymnasium"],
        (_, "Hauptschule") => &["hauptschule"],
        (_, "Realschule") => &["realschule"],
        (NI, "Oberschule") => &["oberschule"],
        (_, "Gesamtschule") => &[
            "gesamtschule",
            "integrierte gesamtschule",
            "kooperative gesamtschule",
            "gymnasiale oberstufe - gesamtschule",
        ],
        (RP, "Realschule plus") => &["realschule plus"],
        (RP, "Integrierte Gesamtschule") => &["integrierte gesamtschule"],
        (MV, "Regionale Schule") => &["regionale schule"],
        (_, "Förderschule") => &["förderschule"],
        _ => &[],
    }
}
