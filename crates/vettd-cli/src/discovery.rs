//! Host and workdir surface discovery.
//!
//! Enumerates candidate files/directories from bounded host roots
//! or an explicit workspace path. Each candidate is tagged with its
//! origin ("host", "workdir", or "filesystem") so downstream detectors
//! and reports can distinguish them.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

// ---------------------------------------------------------------------------
// Guardrails – directory depth limit for bounded walks
// ---------------------------------------------------------------------------

pub const MAX_DEPTH: usize = 5;

// ---------------------------------------------------------------------------
// Excluded directory sets
// ---------------------------------------------------------------------------

/// The only directories pruned inside a harness root: version-control metadata.
const HARNESS_ROOT_EXCLUDED_DIRS: &[&str] = &[".git", ".hg", ".svn"];

const NON_FORENSIC_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".venv",
    "venv",
    "node_modules",
    "dist",
    // `build` is deliberately not pruned: skills ship under build/ and were
    // silently missing from inventory (#316).
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    ".idea",
    ".next",
    "target",
    ".cache",
    "cache",
    "Caches",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".gradle",
    ".m2",
    ".terraform",
    ".bundle",
    ".gem",
    ".nuget",
    ".swiftpm",
    ".build",
    "DerivedData",
    "vendor",
];

const FILESYSTEM_EXTRA_EXCLUDED: &[&str] = &[
    "proc",
    "sys",
    "dev",
    "run",
    "snap",
    "boot",
    "tmp",
    "private",
    "cores",
    "Volumes",
    "Network",
    "automount",
    "System",
    "Library",
];

const FILESYSTEM_EXTRA_ROOTS: &[&str] = &["/Applications", "/opt/homebrew", "/usr/local"];

const MACOS_USER_SPACE_DIRS: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Developer",
    "Projects",
    "Code",
    "Workspace",
    "Work",
    "src",
    "GitHub",
];

const LINUX_USER_SPACE_DIRS: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "projects",
    "code",
    "workspace",
    "work",
    "src",
    "git",
    "GitHub",
];

const WINDOWS_USER_SPACE_DIRS: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Projects",
    "Code",
    "Workspace",
    "Source",
    "src",
    "GitHub",
];

// ---------------------------------------------------------------------------
// Candidate model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: PathBuf,
    pub origin: String,
}

// ---------------------------------------------------------------------------
// Excluded-dir helpers
// ---------------------------------------------------------------------------

fn nonforensic_excluded_set() -> HashSet<&'static str> {
    NON_FORENSIC_EXCLUDED_DIRS.iter().copied().collect()
}

fn filesystem_excluded_set() -> HashSet<&'static str> {
    let mut set = nonforensic_excluded_set();
    for d in FILESYSTEM_EXTRA_EXCLUDED {
        set.insert(d);
    }
    set
}

fn is_excluded_dir(entry: &walkdir::DirEntry, excluded: &HashSet<&str>) -> bool {
    if !entry.file_type().is_dir() {
        return false;
    }
    entry
        .file_name()
        .to_str()
        .is_some_and(|name| excluded.contains(name))
}

/// `.vscode` is a targeted exception to directory exclusion: the MCP
/// detector explicitly looks for `mcp.json`, and VS Code's per-project
/// config directory is a standard location for it. We still don't want
/// general editor noise (settings.json, launch.json, extensions/, etc.)
/// surfacing as candidates, so an organically-discovered `.vscode` is
/// always descended into (to see its direct children) but nothing *inside*
/// it is ever descended into further, and `is_vscode_noise_file` filters
/// its direct children down to `mcp.json` only. An explicitly-targeted
/// `.vscode` root (depth 0) is unaffected and keeps its full contents,
/// same as any other explicit root.
fn is_vscode_dir(entry: &walkdir::DirEntry) -> bool {
    entry.file_type().is_dir() && entry.file_name().to_str() == Some(".vscode")
}

fn is_inside_organic_vscode_dir(entry: &walkdir::DirEntry, walk_root: &Path) -> bool {
    if walk_root.file_name().and_then(|n| n.to_str()) == Some(".vscode") {
        // The walk root itself is a .vscode directory — it was explicitly
        // targeted, so scan its full contents (matching the general
        // explicit-root-is-never-excluded rule) rather than applying the
        // organic-discovery noise heuristic anywhere within it.
        return false;
    }
    entry
        .path()
        .parent()
        .filter(|parent| *parent != walk_root)
        .is_some_and(|parent| parent.file_name().and_then(|n| n.to_str()) == Some(".vscode"))
}

pub(crate) fn should_descend(
    entry: &walkdir::DirEntry,
    excluded: &HashSet<&str>,
    walk_root: &Path,
) -> bool {
    // filter_entry runs on every entry (files included) — a `false` here
    // means "don't yield this entry at all", not just "don't descend into
    // it". The .vscode-subdirectory rule below must only ever prune
    // directories; files (e.g. `.vscode/mcp.json` itself) always need to
    // pass through here so `is_vscode_noise_file` gets a chance to filter
    // them by name afterward.
    if entry.depth() == 0 || !entry.file_type().is_dir() {
        return true;
    }
    if is_inside_organic_vscode_dir(entry, walk_root) {
        // A directory (e.g. `extensions/`, or even a nested `.vscode/`)
        // inside an organically-found `.vscode`: never descend into it,
        // only the outer `.vscode`'s direct mcp.json child is ever a
        // candidate. Checked before is_vscode_dir below so a
        // pathologically nested `.vscode/.vscode/` doesn't re-open descent.
        return false;
    }
    if is_vscode_dir(entry) {
        return true;
    }
    !is_excluded_dir(entry, excluded)
}

fn is_regular_file(entry: &walkdir::DirEntry) -> bool {
    if entry.file_type().is_file() {
        return true;
    }
    if entry.file_type().is_symlink() {
        return entry
            .path()
            .metadata()
            .map(|m| m.is_file())
            .unwrap_or(false);
    }
    false
}

/// Filters out non-`mcp.json` direct children of a `.vscode` directory that
/// was reached organically during a walk (see `is_vscode_dir`), while
/// leaving an explicitly-targeted `.vscode` root's contents untouched.
/// Nested subdirectories of an organic `.vscode` never reach this check —
/// `should_descend`/`is_inside_organic_vscode_dir` already prunes descent
/// into them.
fn is_vscode_noise_file(entry: &walkdir::DirEntry, walk_root: &Path) -> bool {
    is_inside_organic_vscode_dir(entry, walk_root)
        && entry.path().file_name().and_then(|n| n.to_str()) != Some("mcp.json")
}

pub(crate) fn is_included_file(entry: &walkdir::DirEntry, walk_root: &Path) -> bool {
    is_regular_file(entry) && !is_vscode_noise_file(entry, walk_root)
}

// ---------------------------------------------------------------------------
// Platform-aware roots
// ---------------------------------------------------------------------------

fn home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

fn existing_unique_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| path.exists())
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

fn default_user_space_dir_names() -> &'static [&'static str] {
    match std::env::consts::OS {
        "macos" => MACOS_USER_SPACE_DIRS,
        "windows" => WINDOWS_USER_SPACE_DIRS,
        _ => LINUX_USER_SPACE_DIRS,
    }
}

/// User-scoped harness locations `scan quick` examines. See [`crate::harness`].
pub fn host_roots() -> Vec<PathBuf> {
    crate::harness::user_scoped_roots()
}

/// [`host_roots`], plus other local users' harness roots when `all_users`.
pub fn host_roots_for(all_users: bool) -> Vec<PathBuf> {
    let mut roots = host_roots();
    if all_users {
        roots.extend(crate::harness::other_users_roots());
    }
    roots
}

pub fn browser_profile_roots() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let roots = match std::env::consts::OS {
        "macos" => {
            let app_support = home.join("Library").join("Application Support");
            vec![
                app_support.join("Google").join("Chrome"),
                app_support.join("Microsoft Edge"),
                app_support.join("BraveSoftware").join("Brave-Browser"),
                app_support.join("Arc").join("User Data"),
            ]
        }
        "linux" => {
            let config = home.join(".config");
            vec![
                config.join("google-chrome"),
                config.join("microsoft-edge"),
                config.join("BraveSoftware").join("Brave-Browser"),
            ]
        }
        _ => Vec::new(),
    };
    roots.into_iter().filter(|r| r.exists()).collect()
}

pub fn default_user_space_roots() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    existing_unique_paths(
        default_user_space_dir_names()
            .iter()
            .map(|dir| home.join(dir)),
    )
}

// ---------------------------------------------------------------------------
// Walking functions
// ---------------------------------------------------------------------------

/// Keeps a link-following walk from descending into the same real directory
/// twice.
///
/// `walkdir` rejects a symlink that points at one of its own ancestors, but not
/// the other way a link can recurse: a link into a *sibling* subtree the walk
/// already visited. Each such link multiplies the paths to everything below it,
/// so a few links between sibling directories expand the walk combinatorially —
/// an eight-directory web is descended into 133 times. Recording the canonical
/// path of each directory entered keeps each real directory to a single
/// descent, whatever the link topology. (It bounds repeated descent only: a
/// link that leaves the root, e.g. to `/` or `~`, is still followed once.)
///
/// Only a walk that follows links needs this; call [`Self::allows`] from the
/// `filter_entry` predicate of a `follow_links(true)` walk.
#[derive(Default)]
struct WalkGuard {
    seen: HashSet<PathBuf>,
}

impl WalkGuard {
    /// Whether to keep this entry (and, for a directory, descend into it).
    fn allows(&mut self, entry: &walkdir::DirEntry) -> bool {
        if !entry.file_type().is_dir() {
            return true;
        }
        let restricted = is_vscode_dir(entry) && entry.depth() > 0;
        match entry.path().canonicalize() {
            Ok(real) => self.allows_dir(real, restricted),
            // Unresolvable: descend rather than risk hiding files.
            Err(_) => true,
        }
    }

    /// The dedup decision, split out from filesystem access so the invariant
    /// can be tested directly.
    ///
    /// An organically-found `.vscode` directory is walked in a restricted mode —
    /// `should_descend`/`is_included_file` keep only its direct `mcp.json` and
    /// prune its subdirectories — so it yields different files than an
    /// unrestricted visit to the same real directory. A restricted visit is
    /// therefore never recorded, so it can never suppress a later plain alias.
    /// A `.vscode` walk also never descends a subdirectory, so exempting it
    /// cannot let a link web recurse. (An explicit `.vscode` walk root is not
    /// restricted, so nested `.vscode` directories are exempted unnecessarily
    /// there; that is rare and harmless.)
    fn allows_dir(&mut self, real: PathBuf, restricted: bool) -> bool {
        if restricted {
            return true;
        }
        // False once the real directory has already been walked.
        self.seen.insert(real)
    }
}

pub fn walk_bounded(root: &Path, origin: &str, on_tick: Option<&dyn Fn(&str)>) -> Vec<Candidate> {
    let excluded = nonforensic_excluded_set();
    let mut candidates = Vec::new();
    let mut count: usize = 0;
    let mut depth_cap_hit = false;

    let walker = WalkDir::new(root).max_depth(MAX_DEPTH).follow_links(false);
    let filtered = walker
        .into_iter()
        .filter_entry(|e| should_descend(e, &excluded, root));

    for entry in filtered.filter_map(|e| e.ok()) {
        if entry.depth() == MAX_DEPTH && entry.file_type().is_dir() {
            depth_cap_hit = true;
        }
        if !is_included_file(&entry, root) {
            continue;
        }
        candidates.push(Candidate {
            path: entry.into_path(),
            origin: origin.to_string(),
        });
        count += 1;
        if let Some(tick) = on_tick {
            if count % 5000 == 0 {
                tick(&format!("{count} files"));
            }
        }
    }

    if depth_cap_hit {
        // Name a command that exists: `--deep` is only a `scan folder` flag,
        // and this walk also runs for `scan default` (#241 A4).
        eprintln!(
            "warning: scan depth capped at {MAX_DEPTH} under {}; some files may have been skipped.\n\
             To walk it without a depth limit, run: vettd scan folder {} --deep",
            root.display(),
            crate::formatters::command_path_arg(root)
        );
    }
    candidates
}

/// Walk one harness root (see [`crate::harness`]) completely.
///
/// These roots are the targets of `scan quick`, so the walk must not hide
/// assets inside them: no depth limit, and only VCS metadata is pruned.
/// `cache/` and `node_modules/` are where plugin managers and npm physically
/// install skills (e.g. `~/.claude/plugins/cache/...` sits 7 to 9 levels deep),
/// and skills are commonly symlinked into place, so links are followed. A
/// directory reached by more than one path is walked once (see [`WalkGuard`]),
/// so a web of links cannot grow the walk.
pub fn walk_harness_root(
    root: &Path,
    origin: &str,
    on_tick: Option<&dyn Fn(&str)>,
) -> Vec<Candidate> {
    let excluded: HashSet<&str> = HARNESS_ROOT_EXCLUDED_DIRS.iter().copied().collect();
    let mut candidates = Vec::new();
    let mut count: usize = 0;

    let mut guard = WalkGuard::default();
    let walker = WalkDir::new(root).follow_links(true);
    let filtered = walker
        .into_iter()
        .filter_entry(|e| should_descend(e, &excluded, root) && guard.allows(e));

    for entry in filtered.filter_map(|e| e.ok()) {
        if !is_included_file(&entry, root) {
            continue;
        }
        candidates.push(Candidate {
            path: entry.into_path(),
            origin: origin.to_string(),
        });
        count += 1;
        if let Some(tick) = on_tick {
            if count % 5000 == 0 {
                tick(&format!("{count} files"));
            }
        }
    }
    candidates
}

pub fn walk_deep_workdir(
    root: &Path,
    origin: &str,
    on_tick: Option<&dyn Fn(&str)>,
) -> Vec<Candidate> {
    let excluded = nonforensic_excluded_set();
    let mut candidates = Vec::new();
    let mut count: usize = 0;

    let walker = WalkDir::new(root).follow_links(false);
    let filtered = walker
        .into_iter()
        .filter_entry(|e| should_descend(e, &excluded, root));

    for entry in filtered.filter_map(|e| e.ok()) {
        if !is_included_file(&entry, root) {
            continue;
        }
        candidates.push(Candidate {
            path: entry.into_path(),
            origin: origin.to_string(),
        });
        count += 1;
        if let Some(tick) = on_tick {
            if count % 5000 == 0 {
                tick(&format!("{count} files"));
            }
        }
    }
    candidates
}

fn discover_direct_files(root: &Path, origin: &str) -> Vec<Candidate> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };

    entries
        .flatten()
        .filter_map(|entry| {
            entry
                .file_type()
                .ok()
                .filter(|kind| kind.is_file())
                .map(|_| Candidate {
                    path: entry.path(),
                    origin: origin.to_string(),
                })
        })
        .collect()
}

pub fn discover_direct_home_files() -> Vec<Candidate> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    discover_direct_files(&home, "home")
}

fn extend_unique_candidates(
    candidates: &mut Vec<Candidate>,
    seen: &mut HashSet<PathBuf>,
    incoming: Vec<Candidate>,
) {
    for candidate in incoming {
        if seen.insert(candidate.path.clone()) {
            candidates.push(candidate);
        }
    }
}

// ---------------------------------------------------------------------------
// High-level discovery entry points
// ---------------------------------------------------------------------------

pub fn discover_host_surfaces(on_tick: Option<&dyn Fn(&str)>) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for root in host_roots() {
        candidates.extend(walk_harness_root(&root, "host", on_tick));
    }
    candidates
}

pub fn discover_scan_surfaces(on_tick: Option<&dyn Fn(&str)>) -> Vec<Candidate> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();

    extend_unique_candidates(
        &mut candidates,
        &mut seen,
        discover_direct_files(&home, "home"),
    );

    for root in host_roots() {
        extend_unique_candidates(
            &mut candidates,
            &mut seen,
            walk_harness_root(&root, "host", on_tick),
        );
    }

    for root in default_user_space_roots() {
        extend_unique_candidates(
            &mut candidates,
            &mut seen,
            walk_bounded(&root, "home", on_tick),
        );
    }

    candidates
}

pub fn discover_workdir_surfaces(
    path: &Path,
    deep: bool,
    on_tick: Option<&dyn Fn(&str)>,
) -> Vec<Candidate> {
    let resolved = match path.canonicalize() {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    if !resolved.is_dir() {
        return Vec::new();
    }
    if deep {
        walk_deep_workdir(&resolved, "workdir", on_tick)
    } else {
        walk_bounded(&resolved, "workdir", on_tick)
    }
}

pub fn discover_filesystem_surfaces(on_tick: Option<&dyn Fn(&str)>) -> Vec<Candidate> {
    let excluded = filesystem_excluded_set();
    let mut candidates = Vec::new();
    let mut count: usize = 0;

    let mut scan_roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = home_dir() {
        scan_roots.push(home);
    }
    for extra in FILESYSTEM_EXTRA_ROOTS {
        let p = PathBuf::from(extra);
        if p.exists() {
            scan_roots.push(p);
        }
    }

    for root in &scan_roots {
        let walker = WalkDir::new(root).follow_links(false);
        let filtered = walker
            .into_iter()
            .filter_entry(|e| should_descend(e, &excluded, root));

        for entry in filtered.filter_map(|e| e.ok()) {
            if !is_included_file(&entry, root) {
                continue;
            }
            candidates.push(Candidate {
                path: entry.into_path(),
                origin: "filesystem".to_string(),
            });
            count += 1;
            if let Some(tick) = on_tick {
                if count % 10_000 == 0 {
                    tick(&format!("{count} files"));
                }
            }
        }
    }
    candidates
}

pub fn discover_home_surfaces(on_tick: Option<&dyn Fn(&str)>) -> Vec<Candidate> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    walk_deep_workdir(&home, "home", on_tick)
}

pub fn discover_file_surface(path: &Path) -> Vec<Candidate> {
    let resolved = match path.canonicalize() {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    if !resolved.is_file() {
        return Vec::new();
    }
    vec![Candidate {
        path: resolved,
        origin: "workdir".to_string(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn nonforensic_excluded_set_contains_expected_dirs() {
        let set = nonforensic_excluded_set();
        assert!(set.contains(".git"));
        assert!(set.contains("node_modules"));
        assert!(set.contains("target"));
        assert!(set.contains("__pycache__"));
        assert!(set.contains(".cargo"));
        assert!(set.contains("vendor"));
    }

    #[test]
    fn vscode_is_descended_but_not_dir_excluded() {
        // .vscode is intentionally absent from the exclusion set: it's a
        // targeted exception (see `is_vscode_dir`/`is_vscode_noise_file`)
        // so mcp.json is still found, rather than a general exclusion.
        let set = nonforensic_excluded_set();
        assert!(!set.contains(".vscode"));
    }

    #[test]
    fn filesystem_excluded_set_extends_nonforensic_set() {
        let deep = nonforensic_excluded_set();
        let fs_set = filesystem_excluded_set();
        for item in &deep {
            assert!(fs_set.contains(item));
        }
        assert!(fs_set.contains("proc"));
        assert!(fs_set.contains("sys"));
        assert!(fs_set.contains("Library"));
    }

    #[test]
    fn walk_bounded_finds_files() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("test.txt"), "hello").unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("nested.txt"), "world").unwrap();

        let candidates = walk_bounded(tmp.path(), "test", None);
        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().all(|c| c.origin == "test"));
    }

    #[test]
    fn walk_bounded_skips_dirs() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        let candidates = walk_bounded(tmp.path(), "test", None);
        assert!(candidates.is_empty());
    }

    #[test]
    fn walk_bounded_excludes_low_value_dirs() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("target")).unwrap();
        fs::create_dir(tmp.path().join("src")).unwrap();
        fs::write(tmp.path().join("target").join("generated.txt"), "noise").unwrap();
        fs::write(tmp.path().join("src").join("main.rs"), "fn main() {}\n").unwrap();

        let candidates = walk_bounded(tmp.path(), "test", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("src/main.rs"));
    }

    #[test]
    fn walk_bounded_finds_skill_under_build_dir() {
        // #316: discovery pruned build/, so skills there vanished from the
        // inventory without a reason. They must be discovered.
        let tmp = TempDir::new().unwrap();
        let skill = tmp.path().join("build").join("demo");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# demo\n").unwrap();

        let candidates = walk_bounded(tmp.path(), "test", None);
        assert!(
            candidates
                .iter()
                .any(|c| c.path.ends_with("build/demo/SKILL.md")),
            "{candidates:?}"
        );
        let deep = walk_deep_workdir(tmp.path(), "test", None);
        assert!(deep.iter().any(|c| c.path.ends_with("build/demo/SKILL.md")));
    }

    #[test]
    fn walk_bounded_preserves_explicit_root_even_if_name_is_excluded() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join(".vscode");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("settings.json"), "{}\n").unwrap();

        let candidates = walk_bounded(&root, "host", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with(".vscode/settings.json"));
    }

    #[test]
    fn walk_bounded_preserves_full_explicit_vscode_root_including_nested_subdirs() {
        // Same invariant as the walk_deep_workdir version, exercised
        // through the bounded (MAX_DEPTH-limited) walker used by default
        // workdir/host scans.
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join(".vscode");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("mcp.json"), "{}\n").unwrap();
        fs::write(root.join("settings.json"), "{}\n").unwrap();
        let nested = root.join("extensions").join("foo");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("package.json"), "{}\n").unwrap();
        let inner_vscode = root.join(".vscode");
        fs::create_dir(&inner_vscode).unwrap();
        fs::write(inner_vscode.join("settings.json"), "{}\n").unwrap();

        let candidates = walk_bounded(&root, "host", None);
        assert_eq!(candidates.len(), 4, "found: {candidates:?}");
    }

    #[test]
    fn walk_deep_workdir_preserves_full_explicit_vscode_root_including_nested_subdirs() {
        // The organic-.vscode noise heuristic must not leak into an
        // explicitly-targeted `.vscode` root: if a user explicitly points
        // the scanner at `.vscode` (e.g. `vettd scan folder ~/.vscode`),
        // they want its full contents, including nested subdirectories and
        // even a pathological nested `.vscode/.vscode`, not just mcp.json.
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join(".vscode");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("mcp.json"), "{}\n").unwrap();
        fs::write(root.join("settings.json"), "{}\n").unwrap();
        let nested = root.join("extensions").join("foo");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("package.json"), "{}\n").unwrap();
        let inner_vscode = root.join(".vscode");
        fs::create_dir(&inner_vscode).unwrap();
        fs::write(inner_vscode.join("settings.json"), "{}\n").unwrap();

        let candidates = walk_deep_workdir(&root, "host", None);
        assert_eq!(candidates.len(), 4, "found: {candidates:?}");
    }

    #[test]
    fn walk_bounded_finds_nested_vscode_mcp_json() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".vscode")).unwrap();
        fs::write(tmp.path().join(".vscode").join("mcp.json"), "{}\n").unwrap();

        let candidates = walk_bounded(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with(".vscode/mcp.json"));
    }

    #[test]
    fn walk_bounded_ignores_other_files_in_nested_vscode_dir() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".vscode")).unwrap();
        fs::write(tmp.path().join(".vscode").join("mcp.json"), "{}\n").unwrap();
        fs::write(tmp.path().join(".vscode").join("settings.json"), "{}\n").unwrap();
        fs::write(tmp.path().join(".vscode").join("launch.json"), "{}\n").unwrap();

        let candidates = walk_bounded(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with(".vscode/mcp.json"));
    }

    #[test]
    fn walk_deep_workdir_finds_nested_vscode_mcp_json() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".vscode")).unwrap();
        fs::write(tmp.path().join(".vscode").join("mcp.json"), "{}\n").unwrap();
        fs::write(tmp.path().join(".vscode").join("settings.json"), "{}\n").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with(".vscode/mcp.json"));
    }

    #[test]
    fn walk_deep_workdir_does_not_descend_into_nested_vscode_subdirectories() {
        // The .vscode targeted exception must not become a general
        // un-exclusion: files nested *inside* an organically-discovered
        // .vscode directory (e.g. .vscode/extensions/foo/package.json)
        // must stay excluded, not just direct siblings of mcp.json.
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".vscode")).unwrap();
        fs::write(tmp.path().join(".vscode").join("mcp.json"), "{}\n").unwrap();
        let nested = tmp.path().join(".vscode").join("extensions").join("foo");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("package.json"), "{}\n").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1, "found: {candidates:?}");
        assert!(candidates[0].path.ends_with(".vscode/mcp.json"));
    }

    #[test]
    fn walk_deep_workdir_does_not_treat_pathologically_nested_vscode_as_a_new_root() {
        // A directory literally named `.vscode` nested inside an
        // organically-discovered `.vscode` must not re-open descent — the
        // "always descend into a directory named .vscode" rule is only
        // meant to apply once, to reach the outer .vscode's own direct
        // mcp.json, not recursively re-trigger on nested `.vscode/.vscode`.
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".vscode")).unwrap();
        fs::write(tmp.path().join(".vscode").join("mcp.json"), "{}\n").unwrap();
        let inner_vscode = tmp.path().join(".vscode").join(".vscode");
        fs::create_dir(&inner_vscode).unwrap();
        fs::write(inner_vscode.join("mcp.json"), "{}\n").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1, "found: {candidates:?}");
        assert!(candidates[0].path.ends_with(".vscode/mcp.json"));
        assert!(!candidates[0].path.ends_with(".vscode/.vscode/mcp.json"));
    }

    #[cfg(unix)]
    #[test]
    fn walk_bounded_finds_symlinked_files() {
        use std::os::unix::fs::symlink;
        let tmp = TempDir::new().unwrap();
        let real = tmp.path().join("real.txt");
        let link = tmp.path().join("SKILL.md");
        fs::write(&real, "content").unwrap();
        symlink(&real, &link).unwrap();

        let candidates = walk_bounded(tmp.path(), "test", None);
        let paths: Vec<_> = candidates
            .iter()
            .map(|c| c.path.file_name().unwrap())
            .collect();
        assert!(
            paths.contains(&std::ffi::OsStr::new("SKILL.md")),
            "symlinked file should be found"
        );
    }

    #[cfg(unix)]
    #[test]
    fn walk_deep_workdir_finds_symlinked_files() {
        use std::os::unix::fs::symlink;
        let tmp = TempDir::new().unwrap();
        let real = tmp.path().join("real.txt");
        let link = tmp.path().join("SKILL.md");
        fs::write(&real, "content").unwrap();
        symlink(&real, &link).unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "test", None);
        let paths: Vec<_> = candidates
            .iter()
            .map(|c| c.path.file_name().unwrap())
            .collect();
        assert!(
            paths.contains(&std::ffi::OsStr::new("SKILL.md")),
            "symlinked file should be found"
        );
    }

    #[test]
    fn walk_deep_workdir_excludes_git() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        fs::write(tmp.path().join(".git").join("config"), "git data").unwrap();
        fs::write(tmp.path().join("real.txt"), "real file").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("real.txt"));
    }

    #[test]
    fn walk_deep_workdir_excludes_node_modules() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join("node_modules")).unwrap();
        fs::write(tmp.path().join("node_modules").join("package.json"), "{}").unwrap();
        fs::write(tmp.path().join("index.js"), "code").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "workdir", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("index.js"));
    }

    #[test]
    fn walk_deep_workdir_excludes_dependency_cache_dirs() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join(".cargo").join("registry").join("src")).unwrap();
        fs::write(
            tmp.path()
                .join(".cargo")
                .join("registry")
                .join("src")
                .join("agents.md"),
            "cached dependency file",
        )
        .unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "real file").unwrap();

        let candidates = walk_deep_workdir(tmp.path(), "test", None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("AGENTS.md"));
    }

    #[test]
    fn discover_file_surface_single_file() {
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("agents.md");
        fs::write(&file, "# Agents").unwrap();

        let candidates = discover_file_surface(&file);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].origin, "workdir");
    }

    #[test]
    fn discover_file_surface_nonexistent() {
        let candidates = discover_file_surface(Path::new("/nonexistent/file.txt"));
        assert!(candidates.is_empty());
    }

    #[test]
    fn discover_file_surface_directory_returns_empty() {
        let tmp = TempDir::new().unwrap();
        let candidates = discover_file_surface(tmp.path());
        assert!(candidates.is_empty());
    }

    #[test]
    fn discover_workdir_surfaces_nonexistent() {
        let candidates = discover_workdir_surfaces(Path::new("/nonexistent/path"), false, None);
        assert!(candidates.is_empty());
    }

    #[test]
    fn discover_workdir_surfaces_finds_files() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("test.md"), "hello").unwrap();

        let candidates = discover_workdir_surfaces(tmp.path(), false, None);
        assert_eq!(candidates.len(), 1);
    }

    #[test]
    fn discover_workdir_deep_excludes_git() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        fs::write(tmp.path().join(".git").join("HEAD"), "ref").unwrap();
        fs::write(tmp.path().join("code.rs"), "fn main() {}").unwrap();

        let candidates = discover_workdir_surfaces(tmp.path(), true, None);
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("code.rs"));
    }

    #[test]
    fn walk_harness_root_has_no_depth_limit() {
        // #278: Claude plugin skills sit 7 to 9 levels below ~/.claude.
        let tmp = TempDir::new().unwrap();
        let deep = tmp
            .path()
            .join("plugins/cache/mkt/plug/1.0.0/skills/ns/skill");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("SKILL.md"), "# s\n").unwrap();

        assert!(walk_bounded(tmp.path(), "host", None).is_empty());
        let found = walk_harness_root(tmp.path(), "host", None);
        assert_eq!(found.len(), 1);
        assert!(found[0].path.ends_with("skill/SKILL.md"));
    }

    #[test]
    fn walk_harness_root_walks_install_destinations_but_not_vcs_metadata() {
        let tmp = TempDir::new().unwrap();
        for dir in [
            "node_modules/pkg/skills/a",
            "cache/x/skills/b",
            ".git/hooks",
        ] {
            fs::create_dir_all(tmp.path().join(dir)).unwrap();
        }
        fs::write(tmp.path().join("node_modules/pkg/skills/a/SKILL.md"), "#\n").unwrap();
        fs::write(tmp.path().join("cache/x/skills/b/SKILL.md"), "#\n").unwrap();
        fs::write(tmp.path().join(".git/hooks/SKILL.md"), "#\n").unwrap();

        let found = walk_harness_root(tmp.path(), "host", None);
        assert_eq!(found.len(), 2, "found: {found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn walk_harness_root_follows_symlinked_skill_directories() {
        // Skills are often symlinked into ~/.claude/skills from elsewhere.
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("elsewhere/my-skill");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("SKILL.md"), "# s\n").unwrap();
        let root = tmp.path().join("root");
        fs::create_dir_all(root.join("skills")).unwrap();
        std::os::unix::fs::symlink(&target, root.join("skills/my-skill")).unwrap();

        let found = walk_harness_root(&root, "host", None);
        assert_eq!(found.len(), 1, "found: {found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn walk_harness_root_survives_symlink_loops() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("a")).unwrap();
        fs::write(tmp.path().join("a/SKILL.md"), "#\n").unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join("a/loop")).unwrap();

        let found = walk_harness_root(tmp.path(), "host", None);
        assert!(!found.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn walk_harness_root_walks_a_shared_link_target_once() {
        // The shared directory lives outside the root — skills are commonly
        // symlinked in from elsewhere — and two links point at it: its file must
        // be reported once, not once per alias.
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("root");
        let shared = tmp.path().join("shared");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("SKILL.md"), "#\n").unwrap();
        for name in ["a", "b"] {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            std::os::unix::fs::symlink(&shared, dir.join("link")).unwrap();
        }

        let found = walk_harness_root(&root, "host", None);
        let paths: Vec<_> = found
            .iter()
            .map(|c| c.path.canonicalize().unwrap())
            .collect();
        assert_eq!(
            paths,
            vec![shared.join("SKILL.md").canonicalize().unwrap()],
            "shared target walked once: {found:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn walk_harness_root_walks_each_directory_once_despite_a_link_web() {
        // Links between sibling directories multiply the paths to everything
        // below them: without a visited set this 8-directory web is descended
        // into 133 times, so every real directory is walked many times over.
        // Each must be walked once.
        let tmp = TempDir::new().unwrap();
        let dirs: Vec<_> = (0..8).map(|i| tmp.path().join(format!("d{i}"))).collect();
        for dir in &dirs {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("SKILL.md"), "#\n").unwrap();
        }
        for i in 0..dirs.len() - 1 {
            std::os::unix::fs::symlink(&dirs[i + 1], dirs[i].join("next")).unwrap();
        }
        for i in 0..dirs.len() - 2 {
            std::os::unix::fs::symlink(&dirs[i + 2], dirs[i].join("skip")).unwrap();
        }

        let found = walk_harness_root(tmp.path(), "host", None);
        assert_eq!(found.len(), dirs.len(), "each directory once: {found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn walk_harness_root_does_not_let_a_vscode_alias_hide_another_alias() {
        // `.vscode` is walked in a restricted mode (direct `mcp.json` only, no
        // subdirectories). A plain alias to the same directory must not be
        // skipped just because the `.vscode` alias was walked first, or its
        // files would be silently lost.
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("root");
        let shared = tmp.path().join("shared");
        fs::create_dir_all(shared.join("nested")).unwrap();
        fs::write(shared.join("SKILL.md"), "#\n").unwrap();
        fs::write(shared.join("nested/SKILL.md"), "#\n").unwrap();
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(&shared, root.join(".vscode")).unwrap();
        std::os::unix::fs::symlink(&shared, root.join("alias")).unwrap();

        let found = walk_harness_root(&root, "host", None);
        let mut got: Vec<_> = found
            .iter()
            .map(|c| c.path.canonicalize().unwrap())
            .collect();
        got.sort();
        let mut want = vec![
            shared.join("SKILL.md").canonicalize().unwrap(),
            shared.join("nested/SKILL.md").canonicalize().unwrap(),
        ];
        want.sort();
        assert_eq!(got, want, "both aliases' files found: {found:?}");
    }

    #[test]
    fn walk_guard_never_lets_a_restricted_visit_suppress_an_unrestricted_one() {
        // A `.vscode` visit sees fewer files than an unrestricted visit to the
        // same real directory, so it must not mark the directory seen; a plain
        // visit deduplicates normally. Tested directly to avoid depending on
        // directory enumeration order.
        let mut guard = WalkGuard::default();
        let dir = PathBuf::from("/real/dir");

        assert!(guard.allows_dir(dir.clone(), true));
        assert!(
            guard.allows_dir(dir.clone(), true),
            "restricted never records"
        );
        assert!(
            guard.allows_dir(dir.clone(), false),
            "a plain alias is still walked"
        );
        assert!(!guard.allows_dir(dir.clone(), false), "but only once");
    }

    #[test]
    fn host_roots_returns_existing_paths() {
        let roots = host_roots();
        for root in &roots {
            assert!(root.exists(), "{root:?} should exist");
        }
    }

    #[test]
    fn default_user_space_dir_names_include_documents() {
        let dirs = default_user_space_dir_names();
        assert!(dirs.contains(&"Documents"));
    }

    #[test]
    fn discover_direct_files_only_collects_immediate_files() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("agents.md"), "hello").unwrap();
        fs::create_dir(tmp.path().join("nested")).unwrap();
        fs::write(tmp.path().join("nested").join("other.md"), "world").unwrap();

        let candidates = discover_direct_files(tmp.path(), "home");
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].path.ends_with("agents.md"));
        assert_eq!(candidates[0].origin, "home");
    }

    #[test]
    fn extend_unique_candidates_deduplicates_paths() {
        let mut candidates = Vec::new();
        let mut seen = HashSet::new();
        let path = PathBuf::from("/tmp/agents.md");

        extend_unique_candidates(
            &mut candidates,
            &mut seen,
            vec![Candidate {
                path: path.clone(),
                origin: "host".to_string(),
            }],
        );
        extend_unique_candidates(
            &mut candidates,
            &mut seen,
            vec![Candidate {
                path,
                origin: "home".to_string(),
            }],
        );

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].origin, "host");
    }
}
