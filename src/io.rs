use std::borrow::Cow;
use std::collections::HashMap;

/// Abstraction over the filesystem or an in-memory bundle.
///
/// Paths are normalized forward-slash strings. Native callers can use
/// [`FsProvider`]; the WASM caller supplies a [`BundleProvider`] built from
/// the uploaded files.
pub trait FileProvider {
    fn read<'a>(&'a self, path: &str) -> Option<Cow<'a, [u8]>>;
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, Clone, Copy)]
pub struct FsProvider;

#[cfg(not(target_arch = "wasm32"))]
impl FileProvider for FsProvider {
    fn read<'a>(&'a self, path: &str) -> Option<Cow<'a, [u8]>> {
        std::fs::read(path).ok().map(Cow::Owned)
    }
}

#[derive(Debug, Default, Clone)]
pub struct BundleProvider {
    files: HashMap<String, Vec<u8>>,
}

impl BundleProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: impl AsRef<str>, data: Vec<u8>) {
        self.files.insert(normalize_path(path.as_ref()), data);
    }

    pub fn insert_str(&mut self, path: impl AsRef<str>, data: &str) {
        self.insert(path, data.as_bytes().to_vec());
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(&normalize_path(path))
    }
}

impl FileProvider for BundleProvider {
    fn read<'a>(&'a self, path: &str) -> Option<Cow<'a, [u8]>> {
        self.files
            .get(&normalize_path(path))
            .map(|data| Cow::Borrowed(data.as_slice()))
    }
}

/// A bundle that borrows file data instead of owning it. The WASM ABI uses
/// this to point directly into the input buffer.
#[derive(Debug, Default)]
pub struct BundleView<'a> {
    files: HashMap<String, &'a [u8]>,
}

impl<'a> BundleView<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: impl AsRef<str>, data: &'a [u8]) {
        self.files.insert(normalize_path(path.as_ref()), data);
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(&normalize_path(path))
    }
}

impl<'a> FileProvider for BundleView<'a> {
    fn read<'s>(&'s self, path: &str) -> Option<Cow<'s, [u8]>> {
        self.files
            .get(&normalize_path(path))
            .map(|data| Cow::Borrowed(*data))
    }
}

/// Normalize a path using POSIX rules: forward slashes, remove `.` and
/// resolve `..` lexically. A leading slash is preserved.
pub fn normalize_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let absolute = replaced.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            _ => parts.push(part),
        }
    }
    let mut result = parts.join("/");
    if absolute {
        result.insert(0, '/');
    }
    if result.is_empty() {
        ".".to_string()
    } else {
        result
    }
}

pub fn join_path(base: &str, path: &str) -> String {
    if path.starts_with('/') {
        return normalize_path(path);
    }
    if base.is_empty() || base == "." {
        normalize_path(path)
    } else {
        normalize_path(&format!("{base}/{path}"))
    }
}

pub fn parent_dir(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => "",
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn file_stem(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

/// Extension including the leading dot, lowercased. Empty when absent.
pub fn extension(path: &str) -> String {
    let name = file_name(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name[i..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Lexical relative path from `dir` to `path`, using POSIX rules.
pub fn relative_path(dir: &str, path: &str) -> String {
    let dir = normalize_path(dir);
    let path = normalize_path(path);
    let dir_abs = dir.starts_with('/');
    let path_abs = path.starts_with('/');
    let dir_parts: Vec<&str> = if dir == "." {
        Vec::new()
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    let path_parts: Vec<&str> = if path == "." {
        Vec::new()
    } else {
        path.split('/').filter(|s| !s.is_empty()).collect()
    };

    if dir_abs != path_abs {
        return path;
    }

    let mut common = 0;
    while common < dir_parts.len()
        && common < path_parts.len()
        && dir_parts[common] == path_parts[common]
    {
        common += 1;
    }

    let mut out: Vec<&str> = Vec::new();
    out.extend(std::iter::repeat_n("..", dir_parts.len() - common));
    out.extend_from_slice(&path_parts[common..]);
    let result = out.join("/");
    if result.is_empty() {
        ".".to_string()
    } else {
        result
    }
}

pub fn is_outside(file: &str, directory: &str) -> bool {
    relative_path(directory, file).starts_with("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize_path("a/./b/../c"), "a/c");
        assert_eq!(normalize_path("/a/../../b"), "/b");
        assert_eq!(normalize_path("a//b/"), "a/b");
        assert_eq!(normalize_path(""), ".");
    }

    #[test]
    fn joins_paths() {
        assert_eq!(join_path("a/b", "c.mtl"), "a/b/c.mtl");
        assert_eq!(join_path("a/b", "../c.mtl"), "a/c.mtl");
        assert_eq!(join_path("a/b", "/tmp/c.mtl"), "/tmp/c.mtl");
    }

    #[test]
    fn checks_outside() {
        assert!(is_outside("a/b.png", "a/c"));
        assert!(!is_outside("a/c/b.png", "a/c"));
        assert!(!is_outside("a/c/d/../b.png", "a/c"));
    }
}
