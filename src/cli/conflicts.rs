use super::Cli;
use chm::keys::KeyProvider;
use chm::review::Choice;
use chm::store::Store;
use chm::{Error, Result};
use clap::{Subcommand, ValueEnum};

#[derive(Subcommand)]
pub(super) enum Conflicts {
    List,
    Show {
        id: String,
    },
    Resolve {
        id: String,
        /// For text, pipe UTF-8 Markdown into standard input.
        #[arg(long, value_enum)]
        take: Take,
        /// Review token from conflicts show.
        #[arg(long, value_name = "TOKEN")]
        expected: String,
        /// Select a particular source when several are available.
        #[arg(long, value_name = "SOURCE_ID")]
        source: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Take {
    Central,
    Source,
    Text,
}

impl Take {
    fn choice(self, source: Option<&str>) -> Result<Choice> {
        match (self, source) {
            (Self::Source, id) => Ok(Choice::Source(id.map(str::to_owned))),
            (Self::Central, None) => Ok(Choice::Central),
            (Self::Text, None) => {
                let text = std::io::read_to_string(std::io::stdin().lock())
                    .map_err(|_| Error::InvalidInput)?;
                if text.trim().is_empty() {
                    return Err(Error::InvalidInput);
                }
                Ok(Choice::Text(text))
            }
            _ => Err(Error::InvalidInput),
        }
    }
}

impl Conflicts {
    pub(super) fn reads_text(&self) -> bool {
        matches!(
            self,
            Self::Resolve {
                take: Take::Text,
                ..
            }
        )
    }
}

impl Cli {
    pub(super) fn conflicts<K: KeyProvider>(
        &self,
        command: &Conflicts,
        store: &mut Store<'_, K>,
    ) -> Result<()> {
        match command {
            Conflicts::List => self.print_result("conflicts", store.conflicts()?),
            Conflicts::Show { id } => self.print_result("conflict", store.conflict(id)?),
            Conflicts::Resolve {
                id,
                take,
                expected,
                source,
            } => {
                let choice = take.choice(source.as_deref())?;
                self.print_result("receipt", store.resolve(id, expected, choice)?)
            }
        }
    }
}
