//! Where a finding is: the exact place as text, and the thing of the system that it is about.
//!
//! A body and a part may have the same name, and an event of a scenario may be called like a part.
//! So the thing is written down where the finding is made. Nobody has to guess it from the text later.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A thing of the flat system, by its full name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    /// A part or an assembly.
    Part(String),
    /// The name of a part or an assembly, and the name of its port.
    Port(String, String),
    Link(String),
    Body(String),
}

/// What a finding of the model is about. It is made for every check, so it holds no text of its own.
#[derive(Clone, Copy)]
pub(crate) enum Thing<'n> {
    Part(&'n str),
    Port(&'n str, &'n str),
    Link(&'n str),
    Body(&'n str),
    /// Another place in the file, such as `scenarios.one`, and the thing that it leads to if there is one.
    Place(&'n str, Option<&'n On>),
}

impl Thing<'_> {
    fn on(self) -> Option<On> {
        Some(match self {
            Thing::Part(name) => On::Part(name.to_string()),
            Thing::Port(part, port) => On::Port(part.to_string(), port.to_string()),
            Thing::Link(name) => On::Link(name.to_string()),
            Thing::Body(name) => On::Body(name.to_string()),
            Thing::Place(_, on) => return on.cloned(),
        })
    }
}

impl fmt::Display for Thing<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Thing::Part(name) | Thing::Link(name) | Thing::Body(name) | Thing::Place(name, _) => f.write_str(name),
            Thing::Port(part, port) => write!(f, "{part}.{port}"),
        }
    }
}

/// The place of a finding. As text: `FILE:LINE [VARIANT] PLACE`, without what is not known.
///
/// Two places with the same text are equal. `on` does not count, so that a report never holds two equal lines.
#[derive(Clone, Debug, Default)]
pub struct At {
    /// The file as it is shown. Nothing if only a definition or a folder is named; `place` then holds that name.
    pub file: Option<Arc<str>>,
    pub line: Option<usize>,
    /// The variant of the project with which this was found. Nothing for the project as written.
    pub variant: Option<Arc<str>>,
    /// The exact place, for example `gps.uart.baud`. Empty for the whole file.
    pub place: String,
    /// The thing that the finding is about. Nothing if it is about no single thing.
    pub on: Option<Box<On>>,
}

impl At {
    pub fn file(shown: &str) -> At {
        At { file: Some(shown.into()), ..At::default() }
    }

    pub fn line(self, line: usize) -> At {
        At { line: Some(line), ..self }
    }

    pub fn variant(self, name: &str) -> At {
        At { variant: Some(name.into()), ..self }
    }

    pub fn place(self, place: impl Into<String>) -> At {
        At { place: place.into(), ..self }
    }

    /// The same file and variant, at this thing.
    pub(crate) fn thing(&self, thing: Thing) -> At {
        At { place: thing.to_string(), on: thing.on().map(Box::new), ..self.clone() }
    }

    /// One step deeper: `place` and a word after it.
    pub(crate) fn below(&self, word: &str) -> At {
        At { place: format!("{} {word}", self.place), ..self.clone() }
    }
}

impl From<&str> for At {
    fn from(place: &str) -> At {
        At::default().place(place)
    }
}

impl From<String> for At {
    fn from(place: String) -> At {
        At::default().place(place)
    }
}

impl From<&String> for At {
    fn from(place: &String) -> At {
        At::default().place(place)
    }
}

impl From<&At> for At {
    fn from(at: &At) -> At {
        at.clone()
    }
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(file) = &self.file else { return f.write_str(&self.place) };
        f.write_str(file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        if let Some(variant) = &self.variant {
            write!(f, " [{variant}]")?;
        }
        if !self.place.is_empty() {
            write!(f, " {}", self.place)?;
        }
        Ok(())
    }
}

impl At {
    /// How many bytes the text has.
    pub(crate) fn length(&self) -> usize {
        struct Count(usize);
        impl fmt::Write for Count {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                self.0 += text.len();
                Ok(())
            }
        }
        let mut count = Count(0);
        // Counting cannot fail.
        let _ = fmt::write(&mut count, format_args!("{self}"));
        count.0
    }

    /// Everything that the text shows.
    fn text(&self) -> impl Eq + Hash {
        (&self.file, self.line, &self.variant, &self.place)
    }
}

impl PartialEq for At {
    fn eq(&self, other: &At) -> bool {
        self.text() == other.text()
    }
}

impl Eq for At {}

impl Hash for At {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text().hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_as_text() {
        let file = At::file("my robot/project.yaml");
        assert_eq!(file.to_string(), "my robot/project.yaml");
        assert_eq!(file.clone().line(3).to_string(), "my robot/project.yaml:3");
        let variant = file.variant("night");
        assert_eq!(variant.thing(Thing::Port("robot1/gps", "uart")).to_string(), "my robot/project.yaml [night] robot1/gps.uart");
        assert_eq!(variant.thing(Thing::Link("l")).below("intended").to_string(), "my robot/project.yaml [night] l intended");
        assert_eq!(At::from("gps-receiver").to_string(), "gps-receiver");
    }

    #[test]
    fn a_body_and_a_part_with_one_name_have_the_same_text() {
        let file = At::file("p");
        let (body, part) = (file.thing(Thing::Body("gps")), file.thing(Thing::Part("gps")));
        assert_eq!(body, part);
        assert_ne!(body.on, part.on);
    }
}
