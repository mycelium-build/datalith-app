use crate::FfiError;
#[cfg(test)]
use datalith_vault::source::provider::{Attributes, DocumentProvider as Backend};
#[cfg(test)]
use std::io;
use std::path::Path;

#[derive(uniffi::Record)]
pub struct Metadata {
    pub size: i64,
    pub modified_ns: i64,
}

#[uniffi::export(callback_interface)]
pub trait DocumentProvider: Send + Sync {
    fn list(&self, directory: String) -> Result<Vec<String>, FfiError>;
    fn is_directory(&self, path: String) -> Result<bool, FfiError>;
    fn read(&self, path: String) -> Result<Vec<u8>, FfiError>;
    fn attributes(&self, path: String) -> Result<Metadata, FfiError>;
    fn save(
        &self,
        path: String,
        expected: Option<Vec<u8>>,
        content: Vec<u8>,
    ) -> Result<(), FfiError>;
    fn mkdir(&self, path: String) -> Result<(), FfiError>;
    fn rename(&self, from: String, to: String) -> Result<(), FfiError>;
}

/// The tests' own provider mounts; the app's providers are the core's (S1A, S9A).
#[cfg(test)]
pub struct Adapter(pub Box<dyn DocumentProvider>);
pub fn name(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
impl Backend for Adapter {
    fn list(&self, directory: &Path) -> io::Result<Vec<String>> {
        self.0.list(name(directory)).map_err(io::Error::other)
    }
    fn is_directory(&self, path: &Path) -> io::Result<bool> {
        self.0.is_directory(name(path)).map_err(io::Error::other)
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.0.read(name(path)).map_err(io::Error::other)
    }
    fn attributes(&self, path: &Path) -> io::Result<Attributes> {
        self.0
            .attributes(name(path))
            .map(|attr| Attributes {
                size: attr.size,
                modified_ns: attr.modified_ns,
                created_ns: 0,
            })
            .map_err(io::Error::other)
    }
    fn save(&self, path: &Path, expected: Option<&[u8]>, content: &[u8]) -> io::Result<()> {
        self.0
            .save(name(path), expected.map(<[u8]>::to_vec), content.to_vec())
            .map_err(io::Error::other)
    }
    fn mkdir(&self, path: &Path) -> io::Result<()> {
        self.0.mkdir(name(path)).map_err(io::Error::other)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.0
            .rename(name(from), name(to))
            .map_err(io::Error::other)
    }
}
