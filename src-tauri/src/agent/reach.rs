//! What a chat reaches of the dates, the to-dos and the plans for the school year. A chat of a class or an area reaches only what
//! belongs to it. One without a class reaches those of all classes and areas and what belongs to none; there the model says by the
//! name to which of them something belongs.

use super::notes::same_name;
use super::store::Chat;
use super::tools::named;
use crate::files::Class;

/// Is the same whether there is such a class or not.
const NOT_HERE: &str = "This chat reaches only its own class or area. Leave out `class`, or tell the teacher to begin a chat there.";

pub(super) struct Reach<'a> {
    /// Nothing if the chat reaches all of them.
    class: Option<u32>,
    classes: &'a [Class],
}

impl<'a> Reach<'a> {
    pub fn new(chat: &Chat, classes: &'a [Class]) -> Self {
        Self {
            class: chat.class,
            classes,
        }
    }

    /// To what something belongs that the model wants to enter: a class, an area or none. Otherwise why that is not clear.
    pub fn meant(&self, given: Option<&str>) -> Result<Option<&'a Class>, String> {
        let given = given.map(str::trim);
        if let Some(own) = self.class {
            let own = self.classes.iter().find(|class| class.id == own);
            let own = own.filter(|own| {
                given.is_none_or(|given| given.is_empty() || same_name(&own.name, given))
            });
            return match own {
                Some(own) => Ok(Some(own)),
                None => Err(NOT_HERE.into()),
            };
        }
        let given = given.ok_or_else(|| {
            format!(
                "`class` is missing: say to what it belongs, or give an empty text if it belongs to none. {}",
                all_names(self.classes)
            )
        })?;
        match given.is_empty() {
            true => Ok(None),
            false => self.with_name(given).map(Some),
        }
    }

    /// Of which class or area the model wants to see something. Unlike in `meant`, nothing is everything that the chat reaches.
    pub fn viewed(&self, given: Option<&str>) -> Result<Option<&'a Class>, String> {
        let given = given.map(str::trim).filter(|given| !given.is_empty());
        match (self.class, given) {
            (None, None) => Ok(None),
            (None, Some(given)) => self.with_name(given).map(Some),
            (Some(_), _) => self.meant(given),
        }
    }

    fn with_name(&self, given: &str) -> Result<&'a Class, String> {
        let mut same = (self.classes.iter()).filter(|class| same_name(&class.name, given));
        match (same.next(), same.next()) {
            (Some(class), None) => Ok(class),
            (None, _) => Err(format!(
                "There is no class and no area with the name {given:?}. {}",
                all_names(self.classes)
            )),
            (Some(_), Some(_)) => Err(format!(
                "Several have the name {given:?}, so it is not clear which one is meant. Tell the teacher to give one of them another \
                 name, or to begin a chat there."
            )),
        }
    }

    /// Stands behind something in a chat that reaches more than one class.
    pub fn label(&self, class: Option<u32>) -> String {
        if self.class.is_some() {
            return String::new();
        }
        let class = class.and_then(|id| self.classes.iter().find(|class| class.id == id));
        match class {
            Some(class) => format!(", {}", named(class.kind, &class.name)),
            None => ", no class".into(),
        }
    }

    /// Stands above everything about one class in such a chat.
    pub fn heading(&self, class: Option<&Class>) -> String {
        match class.filter(|_| self.class.is_none()) {
            Some(class) => format!(
                "All of this is about {}, also where it says \"this class\":\n",
                named(class.kind, &class.name)
            ),
            None => String::new(),
        }
    }
}

/// All classes and areas, for a chat that reaches all of them.
pub(super) fn all_names(classes: &[Class]) -> String {
    let names = classes.iter().map(|class| named(class.kind, &class.name));
    match names.collect::<Vec<_>>().join(", ") {
        names if names.is_empty() => "The teacher has no classes and no areas yet.".into(),
        names => format!("The teacher has {names}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{ClassKind, Colour};

    fn class(id: u32, name: &str, kind: ClassKind) -> Class {
        Class {
            id,
            name: name.into(),
            kind,
            colour: Colour::Blue,
            folders: Vec::new(),
        }
    }

    fn classes() -> [Class; 4] {
        [
            class(1, "8b Geografie", ClassKind::Class),
            class(2, "Oberstufe", ClassKind::Area),
            class(3, "9c", ClassKind::Class),
            class(4, "9C", ClassKind::Class),
        ]
    }

    #[test]
    fn without_a_class_a_name_says_what_is_meant() {
        let classes = classes();
        let reach = Reach {
            class: None,
            classes: &classes,
        };
        let meant = |given| reach.meant(given).map(|class| class.map(|class| class.id));
        assert_eq!(meant(Some(" 8B geografie")), Ok(Some(1)));
        assert_eq!(meant(Some("")), Ok(None));
        for (given, reason) in [
            // Never taken for one that belongs to none.
            (None, "is missing"),
            (Some("8b"), "no area with the name \"8b\""),
            (Some("9c"), "Several have the name"),
        ] {
            let refused = meant(given).unwrap_err();
            assert!(refused.contains(reason), "{refused}");
        }
        let names =
            "The teacher has the class \"8b Geografie\", the area \"Oberstufe\", the class \"9c\"";
        assert!(meant(None).unwrap_err().contains(names));
        assert_eq!(reach.viewed(None), Ok(None));
        assert!(reach.viewed(Some("8b")).is_err());
        assert_eq!(reach.label(Some(2)), ", the area \"Oberstufe\"");
        assert_eq!(reach.label(None), ", no class");
    }

    #[test]
    fn a_chat_of_a_class_reaches_only_this_one() {
        let classes = classes();
        let reach = Reach {
            class: Some(1),
            classes: &classes,
        };
        for own in [None, Some(""), Some("8b Geografie")] {
            assert_eq!(reach.meant(own).unwrap().unwrap().id, 1);
            assert_eq!(reach.viewed(own).unwrap().unwrap().id, 1);
        }
        for foreign in ["Oberstufe", "gibt es nicht"] {
            assert_eq!(reach.meant(Some(foreign)), Err(NOT_HERE.into()));
        }
        assert_eq!(reach.label(Some(1)), "");
        assert_eq!(reach.heading(Some(&classes[0])), "");
    }
}
