use std::path::{Path, PathBuf};

pub(super) fn normal(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path);
    let path = absolute.as_deref().unwrap_or(path);
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut parts = path.components();
        if let Some(Component::Prefix(prefix)) = parts.next() {
            let base = match prefix.kind() {
                Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:", char::from(drive))),
                Prefix::VerbatimUNC(server, share) => Path::new(r"\\").join(server).join(share),
                _ => return path.to_path_buf(),
            };
            return base.join(parts.as_path());
        }
    }
    path.to_path_buf()
}

pub(super) fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap_or_else(|_| a.to_path_buf())
        == b.canonicalize().unwrap_or_else(|_| b.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_become_absolute() {
        let expected = std::env::current_dir().unwrap().join("notes.md");
        assert_eq!(normal(Path::new("notes.md")), expected);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_paths() {
        for (input, expected) in [
            (r"\\?\D:\中文\notes.md", r"D:\中文\notes.md"),
            (r"\\?\UNC\server\share\中文.md", r"\\server\share\中文.md"),
            (r"D:\notes.md", r"D:\notes.md"),
        ] {
            assert_eq!(normal(Path::new(input)), Path::new(expected));
        }
    }
}
