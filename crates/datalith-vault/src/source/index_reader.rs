//! A catalog pass can use document IDs and attributes from the same directory
//! enumeration. Paths used to open, edit or move a document always resolve live.
use super::provider::{self, Attributes, IndexDirectory};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};

pub struct IndexReader {
    directories: HashMap<PathBuf, Box<dyn IndexDirectory>>,
}

impl IndexReader {
    pub(crate) fn for_files(files: &[PathBuf]) -> Self {
        let parents: BTreeSet<_> = files
            .iter()
            .filter(|p| provider::is_provider(p))
            .filter_map(|p| p.parent())
            .collect();
        let directories = parents
            .into_iter()
            .filter_map(|path| {
                let (provider, relative) = provider::resolve(path).ok()?;
                let entries = provider.index_directory(relative).ok()??;
                Some((path.to_owned(), entries))
            })
            .collect();
        Self { directories }
    }

    fn entry<'a>(&self, path: &'a Path) -> Option<(&dyn IndexDirectory, &'a str)> {
        Some((
            self.directories.get(path.parent()?)?.as_ref(),
            path.file_name()?.to_str()?,
        ))
    }

    pub(crate) fn is_file(&self, path: &Path) -> bool {
        self.entry(path).map_or_else(
            || super::is_file(path),
            |(dir, name)| dir.attributes(name).is_some(),
        )
    }

    pub(crate) fn attributes(&self, path: &Path) -> io::Result<Attributes> {
        match self.entry(path) {
            Some((dir, name)) => dir
                .attributes(name)
                .ok_or_else(|| io::ErrorKind::NotFound.into()),
            None => super::attributes(path),
        }
    }

    pub(crate) fn read(&self, path: &Path) -> io::Result<Cow<'static, [u8]>> {
        match self.entry(path) {
            Some((dir, name)) => dir.read(name).map(Cow::Owned),
            None => super::read(path),
        }
    }

    pub(crate) fn read_to_string(&self, path: &Path) -> io::Result<String> {
        String::from_utf8(self.read(path)?.into_owned())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}
