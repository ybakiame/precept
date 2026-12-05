//! Test temporary directories rooted at `PRECEPT_TEST_TMPDIR` when set, otherwise the system temp dir; an ancestor containing `.git` causes a panic naming that ancestor and asking for its removal or a different `PRECEPT_TEST_TMPDIR`.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub use tempfile::TempDir;

pub fn tempdir() -> io::Result<TempDir> {
    Builder::new().tempdir()
}

pub struct Builder<'a, 'b>(tempfile::Builder<'a, 'b>);

impl Default for Builder<'_, '_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, 'b> Builder<'a, 'b> {
    pub fn new() -> Self {
        Self(tempfile::Builder::new())
    }

    pub fn prefix(&mut self, prefix: &'a str) -> &mut Self {
        self.0.prefix(prefix);
        self
    }

    pub fn tempdir(&self) -> io::Result<TempDir> {
        let root = root()?;
        refuse_git_ancestors(&root);
        fs::create_dir_all(&root)?;
        self.tempdir_in(root)
    }

    pub fn tempdir_in(&self, parent: impl AsRef<Path>) -> io::Result<TempDir> {
        let parent = plain(parent.as_ref().canonicalize()?);
        refuse_git_ancestors(&parent);
        self.0.tempdir_in(parent)
    }
}

/// A canonical Windows drive path without its `\\?\` verbatim prefix:
/// Git and the daemon's path checks expect `C:\...`. Verbatim UNC and device
/// paths, and every path elsewhere, stay as they are.
fn plain(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(prefix)) = path.components().next()
            && let Prefix::VerbatimDisk(_) = prefix.kind()
            && let Some(rest) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        {
            return PathBuf::from(rest);
        }
    }
    path
}

fn root() -> io::Result<PathBuf> {
    let root = std::env::var_os("PRECEPT_TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if root.is_absolute() {
        Ok(root)
    } else {
        Ok(std::env::current_dir()?.join(root))
    }
}

fn refuse_git_ancestors(root: &Path) {
    if let Some(ancestor) = root.ancestors().find(|path| path.join(".git").exists()) {
        panic!(
            "test temporary root {} has Git ancestor {}; remove {}/.git or set PRECEPT_TEST_TMPDIR outside every Git checkout",
            root.display(),
            ancestor.display(),
            ancestor.display()
        );
    }
}
