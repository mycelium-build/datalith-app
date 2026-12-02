//! The shells handle every closed kind and hold no private UI (architecture §7.4, §12.7).
//!
//! Each shell has one registry folder, `apps/native-ios/Datalith/Parity/` and
//! `apps/native-android/…/parity/`, with one file per closed kind of the catalog, named after it,
//! that names every variant with no catch-all and no stub, and the generic renderers. Outside it a
//! shell constructs no control, writes no UI string and draws no system glyph. Files not yet moved
//! to the core are listed as legacy in `scripts/mobile/parity-allow.toml`, which also holds the
//! exceptions, each marked `parity-allow: <id>` in both shells.
#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use datalith_native_core::catalog::{CLOSED_KINDS, ClosedKind, GENERIC_RENDERERS};
use datalith_native_core::strings::{self, LOCALES};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Shell {
    Ios,
    Android,
}

impl Shell {
    const ALL: [Self; 2] = [Self::Ios, Self::Android];

    const fn name(self) -> &'static str {
        match self {
            Self::Ios => "iOS",
            Self::Android => "Android",
        }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Ios => "swift",
            Self::Android => "kt",
        }
    }

    /// The folders holding the shell's UI code, from the repository root.
    const fn sources(self) -> &'static [&'static str] {
        match self {
            Self::Ios => &[
                "apps/native-ios/Datalith",
                "apps/native-ios/Shared",
                "apps/native-ios/ShareExtension",
            ],
            Self::Android => &["apps/native-android/app/src/main/java"],
        }
    }

    const fn registry(self) -> &'static str {
        match self {
            Self::Ios => "apps/native-ios/Datalith/Parity",
            Self::Android => {
                "apps/native-android/app/src/main/java/build/mycelium/datalith/native/parity"
            }
        }
    }

    /// Catch-alls and stubs, refused in the registry (whitespace removed before matching).
    const fn stubs(self) -> &'static [&'static str] {
        match self {
            Self::Ios => &[
                "default:",
                "@unknowndefault",
                "fatalError",
                "preconditionFailure",
            ],
            Self::Android => &["else->", "TODO(", "NotImplementedError", "error("],
        }
    }

    /// Constructors of a control: only the generic renderers of the registry may call them.
    const fn controls(self) -> &'static [&'static str] {
        match self {
            Self::Ios => &[
                "Button(",
                "UIBarButtonItem(",
                "UIAction(",
                "UIMenu(",
                "Menu(",
                "Toggle(",
                "Link(",
                "UIContextualAction(",
            ],
            Self::Android => &[
                "Button(",
                "DropdownMenuItem(",
                "DropdownMenu(",
                "Switch(",
                "Checkbox(",
                "Slider(",
                "FloatingActionButton(",
            ],
        }
    }

    /// UI strings and system glyphs: refused in every file that is not legacy.
    const fn private(self) -> &'static [&'static str] {
        match self {
            Self::Ios => &[
                "Text(\"",
                "Text(verbatim:\"",
                "Label(\"",
                "TextField(\"",
                "SecureField(\"",
                ".navigationTitle(\"",
                ".navigationBarTitle(\"",
                ".accessibilityLabel(\"",
                ".accessibilityHint(\"",
                ".accessibilityValue(\"",
                ".help(\"",
                ".alert(\"",
                ".confirmationDialog(\"",
                "NSLocalizedString(",
                "String(localized:",
                "LocalizedStringKey(",
                "Image(systemName:",
                "UIImage(systemName:",
                "systemImage:",
                "systemImageName:",
            ],
            Self::Android => &[
                "Text(\"",
                "Text(text=\"",
                "contentDescription=\"",
                "stateDescription=\"",
                "onClickLabel=\"",
                "onLongClickLabel=\"",
                "label=\"",
                "stringResource(",
                "R.string.",
                "getString(",
                "Icons.Default",
                "Icons.Filled",
                "Icons.Outlined",
                "Icons.Rounded",
                "Icons.Sharp",
                "Icons.TwoTone",
                "Icons.AutoMirrored",
                "material.icons",
            ],
        }
    }

    /// How a variant of `kind` is spelled in this shell's bindings.
    fn variant(self, kind: &ClosedKind, variant: &str) -> String {
        match self {
            // UniFFI's Swift enums use lowerCamelCase cases.
            Self::Ios => {
                let mut chars = variant.chars();
                let first = chars.next().map(|c| c.to_ascii_lowercase());
                format!(".{}{}", first.unwrap_or_default(), chars.as_str())
            }
            // A Kotlin `enum class` uses SCREAMING_SNAKE_CASE; a sealed class keeps the name.
            Self::Android if kind.flat => format!("{}.{}", kind.name, screaming(variant)),
            Self::Android => format!("{}.{variant}", kind.name),
        }
    }
}

/// `SidebarToolbar` → `SIDEBAR_TOOLBAR`, as `UniFFI`'s Kotlin bindings name enum entries.
fn screaming(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (index, c) in chars.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|at| chars.get(at));
        let next = chars.get(index.saturating_add(1));
        let boundary = c.is_ascii_uppercase()
            && previous.is_some_and(|p| {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_ascii_uppercase() && next.is_some_and(char::is_ascii_lowercase))
            });
        if boundary {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

/// Whether `text` holds `word` with no identifier character right after it.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text
            .get(at.saturating_add(word.len())..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|next| next.is_alphanumeric() || next == '_')
    })
}

/// The lines of a Swift or Kotlin file with comments removed and string literals kept.
fn code_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        let mut out = String::new();
        let mut in_string = false;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if in_block {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    in_block = false;
                }
                continue;
            }
            if in_string {
                out.push(c);
                if c == '\\' {
                    if let Some(escaped) = chars.next() {
                        out.push(escaped);
                    }
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            match (c, chars.peek()) {
                ('/', Some('/')) => break,
                ('/', Some('*')) => {
                    chars.next();
                    in_block = true;
                }
                ('"', _) => {
                    in_string = true;
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        lines.push(out);
    }
    lines
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The 1-based lines of `text` where one of `patterns` starts, also across a line break.
fn findings(lines: &[String], patterns: &[&str], exempt: &BTreeSet<usize>) -> Vec<(usize, String)> {
    let squeezed: Vec<String> = lines.iter().map(|line| squeeze(line)).collect();
    let mut found = Vec::new();
    for (index, line) in squeezed.iter().enumerate() {
        if exempt.contains(&index) {
            continue;
        }
        let next = squeezed
            .get(index.saturating_add(1))
            .map_or("", String::as_str);
        let joined = format!("{line}{next}");
        for pattern in patterns {
            if joined.find(pattern).is_some_and(|at| at < line.len()) {
                found.push((index.saturating_add(1), (*pattern).to_owned()));
            }
        }
    }
    found
}

fn files(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        if path.is_dir() {
            files(&path, extension, out);
        } else if path.extension().is_some_and(|ext| ext == extension) {
            out.push(path);
        }
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// `scripts/mobile/parity-allow.toml`.
struct Allow {
    legacy: BTreeSet<String>,
    exceptions: BTreeMap<String, String>,
}

fn allow() -> Allow {
    let path = repo().join("scripts/mobile/parity-allow.toml");
    let table: toml::Table = read(&path)
        .parse()
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    for key in table.keys() {
        assert!(
            key == "legacy" || key == "exception",
            "parity-allow.toml: unknown key {key}"
        );
    }
    let legacy = table
        .get("legacy")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("parity-allow.toml: legacy holds paths"))
                .to_owned()
        })
        .collect();
    let mut exceptions = BTreeMap::new();
    for exception in table
        .get("exception")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
    {
        let field = |name: &str| {
            exception
                .get(name)
                .and_then(toml::Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| panic!("parity-allow.toml: an exception needs an {name}"))
                .to_owned()
        };
        let id = field("id");
        assert!(
            exceptions.insert(id.clone(), field("reason")).is_none(),
            "parity-allow.toml: exception {id} is listed twice"
        );
    }
    Allow { legacy, exceptions }
}

/// A shell's UI source, relative to the repository root.
struct Source {
    path: String,
    lines: Vec<String>,
    /// The `parity-allow` ids its comments carry, with the 0-based lines they exempt.
    markers: Vec<(String, usize)>,
}

fn sources(shell: Shell) -> Vec<Source> {
    let root = repo();
    let mut paths = Vec::new();
    for dir in shell.sources() {
        files(&root.join(dir), shell.extension(), &mut paths);
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let text = read(&path);
            let mut markers = Vec::new();
            for (index, line) in text.lines().enumerate() {
                if let Some((_, rest)) = line.split_once("parity-allow:") {
                    let id: String = rest
                        .trim()
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect();
                    markers.push((id, index));
                }
            }
            Source {
                path: path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .display()
                    .to_string(),
                lines: code_lines(&text),
                markers,
            }
        })
        .collect()
}

/// What one shell still owes the registry: missing files, unnamed variants, catch-alls and stubs.
fn registry_debt(shell: Shell) -> Vec<String> {
    let root = repo();
    let registry = root.join(shell.registry());
    let mut debt = Vec::new();
    let expected: BTreeSet<String> = CLOSED_KINDS
        .iter()
        .map(|kind| kind.name)
        .chain(GENERIC_RENDERERS.iter().copied())
        .map(|name| format!("{name}.{}", shell.extension()))
        .collect();
    let mut present = Vec::new();
    files(&registry, shell.extension(), &mut present);
    for path in &present {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if !expected.contains(name) {
            debt.push(format!(
                "{}/{name}: the registry holds one file per closed kind or generic renderer",
                shell.registry()
            ));
        }
        let lines = code_lines(&read(path));
        for (line, stub) in findings(&lines, shell.stubs(), &BTreeSet::new()) {
            debt.push(format!(
                "{}/{name}:{line}: {stub:?} is a catch-all or a stub",
                shell.registry()
            ));
        }
    }
    for kind in CLOSED_KINDS {
        let file = registry.join(format!("{}.{}", kind.name, shell.extension()));
        let Ok(text) = std::fs::read_to_string(&file) else {
            debt.push(format!(
                "{}/{}.{}: missing; it must handle every {} variant",
                shell.registry(),
                kind.name,
                shell.extension(),
                kind.name
            ));
            continue;
        };
        let code = code_lines(&text).join("\n");
        for variant in kind.variants {
            let spelled = shell.variant(kind, variant);
            if !has_word(&code, &spelled) {
                debt.push(format!(
                    "{}/{}.{}: {}::{variant} is not handled ({spelled})",
                    shell.registry(),
                    kind.name,
                    shell.extension(),
                    kind.name
                ));
            }
        }
    }
    for renderer in GENERIC_RENDERERS {
        if !registry
            .join(format!("{renderer}.{}", shell.extension()))
            .is_file()
        {
            debt.push(format!(
                "{}/{renderer}.{}: the generic renderer is missing",
                shell.registry(),
                shell.extension()
            ));
        }
    }
    debt
}

#[test]
fn parity_shells_handle_every_kind() {
    let debt: Vec<String> = Shell::ALL
        .iter()
        .flat_map(|shell| registry_debt(*shell))
        .collect();
    assert!(
        debt.is_empty(),
        "the registries miss closed-kind variants (scripts/mobile/check-parity.sh --debt):\n{}",
        debt.join("\n")
    );
}

/// Private UI in the shells' files that are not legacy, and problems with the allow list.
fn private_ui() -> Vec<String> {
    let allow = allow();
    let mut problems = Vec::new();
    let mut listed: BTreeSet<&str> = allow.legacy.iter().map(String::as_str).collect();
    let mut marked: BTreeMap<String, BTreeSet<Shell>> = BTreeMap::new();
    for shell in Shell::ALL {
        for source in sources(shell) {
            let in_registry = source.path.starts_with(shell.registry());
            let legacy = listed.remove(source.path.as_str());
            if legacy && in_registry {
                problems.push(format!("{}: a registry file cannot be legacy", source.path));
            }
            let mut exempt = BTreeSet::new();
            for (id, line) in &source.markers {
                if allow.exceptions.contains_key(id) {
                    marked.entry(id.clone()).or_default().insert(shell);
                } else {
                    problems.push(format!(
                        "{}:{}: parity-allow: {id:?} is not an exception of parity-allow.toml",
                        source.path,
                        line.saturating_add(1)
                    ));
                }
                exempt.insert(*line);
                exempt.insert(line.saturating_add(1));
            }
            if legacy {
                continue;
            }
            let mut patterns: Vec<&str> = shell.private().to_vec();
            if !in_registry {
                patterns.extend(shell.controls());
            }
            for (line, pattern) in findings(&source.lines, &patterns, &exempt) {
                problems.push(format!("{}:{line}: {pattern:?}", source.path));
            }
        }
    }
    for path in listed {
        problems.push(format!(
            "parity-allow.toml lists {path} as legacy, but it is no shell UI file: remove it"
        ));
    }
    for id in allow.exceptions.keys() {
        let shells = marked.get(id).cloned().unwrap_or_default();
        for shell in Shell::ALL {
            if !shells.contains(&shell) {
                problems.push(format!(
                    "exception {id} has no `parity-allow: {id}` marker in the {} shell: an \
                     exception is never one-sided",
                    shell.name()
                ));
            }
        }
    }
    problems
}

#[test]
fn parity_shells_have_no_private_ui() {
    let problems = private_ui();
    assert!(
        problems.is_empty(),
        "private UI in the shells: take labels, icons and controls from the core's Items and \
         draw them with the registry's renderers (architecture §12.7):\n{}",
        problems.join("\n")
    );
}

/// The app name and the share target's name in the platform files are `[platform]`'s.
#[test]
fn parity_platform_names_match() {
    let english = LOCALES
        .iter()
        .find(|(language, _)| *language == strings::FALLBACK)
        .and_then(|(_, source)| strings::parse(source).ok())
        .unwrap_or_else(|| panic!("strings/en.toml does not parse"));
    let name = |key: &str| {
        english
            .platform_names
            .get(key)
            .cloned()
            .unwrap_or_else(|| panic!("[platform] {key} is missing"))
    };
    let (app, share) = (name("app_name"), name("share_name"));

    let project = read(&repo().join("apps/native-ios/project.yml"));
    let (main_target, share_target) = project
        .split_once("\n  DatalithShare:")
        .unwrap_or_else(|| panic!("project.yml has no DatalithShare target"));
    let display_names = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix("CFBundleDisplayName:"))
            .map(|value| value.trim().trim_matches('"').to_owned())
            .collect()
    };
    assert_eq!(
        display_names(main_target),
        std::slice::from_ref(&app),
        "iOS app name"
    );
    assert_eq!(
        display_names(share_target),
        std::slice::from_ref(&share),
        "iOS share target name"
    );

    let manifest = read(&repo().join("apps/native-android/app/src/main/AndroidManifest.xml"));
    let label = |element: &str| {
        let start = manifest
            .find(element)
            .unwrap_or_else(|| panic!("AndroidManifest.xml has no {element}"));
        let tag = manifest
            .get(start..)
            .and_then(|rest| rest.split_once('>'))
            .map_or("", |(tag, _)| tag);
        tag.split_once("android:label=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.to_owned())
    };
    assert_eq!(
        label("<application").as_deref(),
        Some(app.as_str()),
        "Android app name"
    );
    // The clip activity inherits the application's label unless it sets one.
    let clip = label("android:name=\"build.mycelium.datalith.native.ClipActivity\"")
        .unwrap_or_else(|| app.clone());
    assert_eq!(clip, share, "Android share target name");
}

/// `scripts/mobile/check-parity.sh --debt`: what each shell still owes, without failing.
#[test]
#[ignore = "a report, run by check-parity.sh --debt"]
fn parity_debt() {
    let allow = allow();
    let mut report = String::new();
    for shell in Shell::ALL {
        let debt = registry_debt(shell);
        let legacy: Vec<&String> = allow
            .legacy
            .iter()
            .filter(|path| {
                shell
                    .sources()
                    .iter()
                    .any(|dir| path.starts_with(&format!("{dir}/")))
            })
            .collect();
        let _ = writeln!(report, "== {} ==", shell.name());
        if debt.is_empty() {
            let _ = writeln!(report, "registry: complete");
        } else {
            let _ = writeln!(report, "registry: {} to do", debt.len());
            for line in &debt {
                let _ = writeln!(report, "  {line}");
            }
        }
        let _ = writeln!(report, "legacy files still to move: {}", legacy.len());
        for path in legacy {
            let _ = writeln!(report, "  {path}");
        }
    }
    let problems = private_ui();
    if !problems.is_empty() {
        let _ = writeln!(report, "== private UI ==");
        for line in problems {
            let _ = writeln!(report, "  {line}");
        }
    }
    println!("{report}");
}

#[test]
fn checks_read_what_they_should() {
    assert_eq!(screaming("SidebarToolbar"), "SIDEBAR_TOOLBAR");
    assert_eq!(screaming("ActionList"), "ACTION_LIST");
    assert_eq!(screaming("OpenUrl"), "OPEN_URL");
    assert_eq!(screaming("Bar"), "BAR");
    let lines = code_lines(
        "let a = 1 // Text(\"x\")\n/* Button( */ let url = \"https://x\" \nText(\n  \"Hello\")",
    );
    assert_eq!(lines.first().map(String::as_str), Some("let a = 1 "));
    let found = findings(&lines, &["Text(\"", "Button("], &BTreeSet::new());
    assert_eq!(found, vec![(3, "Text(\"".to_owned())]);
    assert!(has_word("case .share(let x)", ".share"));
    assert!(!has_word("case .shareIn", ".share"));
}
