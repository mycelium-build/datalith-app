//! The shells handle every closed kind and hold no private UI (architecture §7.4, §12.7).
//!
//! Each shell has one registry folder, `apps/native-ios/Datalith/Parity/` and
//! `apps/native-android/…/parity/`, with one file per closed kind of the catalog, named after it,
//! that names every variant with no catch-all and no stub, and the generic renderers. Outside it a
//! shell constructs no control and draws no icon; nowhere does it write a UI string or keep a
//! setting of its own (the rules are [`Rule`]).
//!
//! Every production source of both shells is scanned: each target of the iOS project, each main
//! or flavour source set of Android, in Swift, Kotlin or Java, and the Android string resources.
//! Files not yet moved onto the core are legacy: `scripts/mobile/parity-baseline.toml` records
//! how many findings of each rule each one had at F5, and that count can only go down. The
//! exceptions are in `scripts/mobile/parity-allow.toml`, each bound to one rule and one line in
//! each shell.
//!
//! Known limits, accepted: a static check cannot see everything, and the device walk (S1 on) is
//! the second line. Not found here:
//! - a control or glyph imported under another name (`import … as Plain`);
//! - a `UIControl` subclass of the shell's own;
//! - a preference store backed by a file of the shell's own;
//! - a caption built with `Bundle.localizedString` or `String(format:)`;
//! - a legacy file that swaps one control for another and keeps its count;
//! - an iOS effect routed to the wrong handler: the iOS app has no unit-test target yet, so the
//!   wrong-route coverage arrives with the slices.
#![allow(clippy::panic, reason = "a test fails by panicking")]

mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use datalith_native_core::PlatformKind;
use datalith_native_core::catalog::{
    CLOSED_KINDS, Capabilities, Capability, ClosedKind, GENERIC_RENDERERS,
};
use datalith_native_core::strings::{self, LOCALES};
use scan::{HOLE, Kind, Lang, Token};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn relative(path: &Path) -> String {
    let root = repo();
    path.strip_prefix(&root)
        .unwrap_or(path)
        .display()
        .to_string()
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

    /// Its key in `parity-allow.toml`.
    const fn key(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
        }
    }

    const fn lang(self) -> Lang {
        match self {
            Self::Ios => Lang::Swift,
            Self::Android => Lang::Kotlin,
        }
    }

    /// The source extensions the shell's code is written in. Java is scanned as Kotlin.
    const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Ios => &["swift"],
            Self::Android => &["kt", "java"],
        }
    }

    /// The registry's extension: one file per closed kind and generic renderer.
    const fn extension(self) -> &'static str {
        match self {
            Self::Ios => "swift",
            Self::Android => "kt",
        }
    }

    const fn root(self) -> &'static str {
        match self {
            Self::Ios => "apps/native-ios",
            Self::Android => "apps/native-android",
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

    /// The registry's files, by their path relative to the registry folder: one per closed kind
    /// and generic renderer, right in the folder.
    fn registry_files(self) -> BTreeSet<String> {
        CLOSED_KINDS
            .iter()
            .map(|kind| kind.name)
            .chain(GENERIC_RENDERERS.iter().copied())
            .map(|name| format!("{name}.{}", self.extension()))
            .collect()
    }

    /// Whether `path` (from the repository root) is a registry file, by its path relative to the
    /// registry folder: `Datalith/ParityExtras.swift` is not, nor is `parity/feature/Item.kt`.
    fn in_registry(self, path: &str) -> bool {
        Path::new(path)
            .strip_prefix(self.registry())
            .ok()
            .and_then(Path::to_str)
            .is_some_and(|inside| self.registry_files().contains(inside))
    }

    /// Catch-alls and stubs, refused in the registry, as token sequences.
    const fn stubs(self) -> &'static [&'static [&'static str]] {
        match self {
            Self::Ios => &[
                &["default", ":"],
                &["@", "unknown"],
                &["fatalError"],
                &["preconditionFailure"],
            ],
            Self::Android => &[
                &["else", "-", ">"],
                &["TODO"],
                &["NotImplementedError"],
                &["error", "("],
            ],
        }
    }

    /// How a variant of `kind` is spelled in this shell's bindings.
    fn variant(self, kind: &ClosedKind, variant: &str) -> String {
        match self {
            // UniFFI's Swift enums use lowerCamelCase cases.
            Self::Ios => format!(".{}", lower_camel(variant)),
            // A Kotlin `enum class` uses SCREAMING_SNAKE_CASE; a sealed class keeps the name.
            Self::Android if kind.flat => format!("{}.{}", kind.name, screaming(variant)),
            Self::Android => format!("{}.{variant}", kind.name),
        }
    }
}

fn lower_camel(name: &str) -> String {
    let mut chars = name.chars();
    let first = chars.next().map(|c| c.to_ascii_lowercase());
    format!("{}{}", first.unwrap_or_default(), chars.as_str())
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

// ---------------------------------------------------------------------------------------------
// Sources

/// The folders of generated code, from the repository root: these exact paths, never any folder
/// that happens to be named `Generated`.
const GENERATED_ROOTS: &[&str] = &["apps/native-ios/Generated"];

/// Directories never scanned: build outputs, the Rust FFI crates, tests.
fn skipped_dir(name: &str) -> bool {
    matches!(
        name,
        "build" | "DerivedData" | "ffi" | "scripts" | ".gradle" | ".build"
    ) || name.ends_with(".xcodeproj")
        || name.ends_with("Tests")
        || name.starts_with('.')
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if GENERATED_ROOTS.contains(&relative(dir).as_str()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        // `build` under `src/` is a package (`build.mycelium…`), elsewhere Gradle's output.
        let package = name == "build" && path.to_string_lossy().contains("/src/");
        if path.is_dir() {
            if package || !skipped_dir(name) {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// Whether an Android path is in a production source set: `src/<set>/…` with a set that is not a
/// test one (`test`, `androidTest`, `testFixtures`, `testDebug`…).
fn android_production(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.windows(2).any(|pair| {
        pair.first() == Some(&"src")
            && pair
                .get(1)
                .is_some_and(|set| !set.starts_with("test") && !set.starts_with("androidTest"))
    })
}

/// Every production file of the shell, from the repository root, sorted.
fn shell_files(shell: Shell) -> Vec<String> {
    let mut paths = Vec::new();
    walk(&repo().join(shell.root()), &mut paths);
    let mut files: Vec<String> = paths
        .iter()
        .map(|path| relative(path))
        .filter(|path| shell == Shell::Ios || android_production(path))
        .collect();
    files.sort();
    files
}

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| extensions.contains(&ext))
}

/// A shell's code file, scanned.
struct Source {
    path: String,
    tokens: Vec<Token>,
    /// The `parity-allow:` markers of its comments: id and 1-based line.
    markers: Vec<(String, usize)>,
}

fn load(shell: Shell, path: &str) -> Source {
    let text = read(&repo().join(path));
    let scanned = scan::scan(&text, shell.lang());
    let markers = scanned
        .comments
        .iter()
        .filter_map(|comment| {
            let (_, rest) = comment.text.split_once("parity-allow:")?;
            let id: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            Some((id, comment.line))
        })
        .collect();
    Source {
        path: path.to_owned(),
        tokens: scan::without_imports(scanned.tokens),
        markers,
    }
}

fn sources(shell: Shell) -> Vec<Source> {
    shell_files(shell)
        .iter()
        .filter(|path| has_extension(path, shell.extensions()))
        .map(|path| load(shell, path))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Rules

/// What a shell file may not do outside the registry (control, glyph) or anywhere (text, storage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rule {
    /// Constructs a control or an interaction: a button, a toggle, a menu, a tap handler… Every
    /// control is a catalog `Item` drawn by the registry's generic renderer.
    Control,
    /// Constructs an image or names a system glyph. Icons are `IconId`s drawn through the generated
    /// mapping, by the registry.
    Glyph,
    /// A UI string: a literal in a text, label or accessibility call, a prose literal, a
    /// localization API. Strings come resolved from the core.
    Text,
    /// Keeps a setting of its own (`@AppStorage`, `UserDefaults`, `SharedPreferences`,
    /// `DataStore`). Settings are the core's schema.
    Storage,
}

impl Rule {
    const ALL: [Self; 4] = [Self::Control, Self::Glyph, Self::Text, Self::Storage];

    const fn id(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::Glyph => "glyph",
            Self::Text => "text",
            Self::Storage => "storage",
        }
    }

    fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.id() == id)
    }

    /// Whether the registry may do it: its generic renderers draw controls and icons.
    const fn registry_may(self) -> bool {
        matches!(self, Self::Control | Self::Glyph)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Finding {
    line: usize,
    rule: Rule,
    what: String,
    /// The token it was found at, in the file's tokens.
    token: usize,
}

/// `SwiftUI` and `UIKit` controls and interactions, refused as constructed (`Name(` or `Name {`).
const SWIFT_CONTROLS: &[&str] = &[
    "Button",
    "Toggle",
    "Picker",
    "Menu",
    "Link",
    "NavigationLink",
    "TextField",
    "SecureField",
    "TextEditor",
    "Stepper",
    "Slider",
    "DatePicker",
    "ColorPicker",
    "ShareLink",
    "EditButton",
    "PasteButton",
    "RenameButton",
    "TapGesture",
    "LongPressGesture",
    "SpatialTapGesture",
    "UIButton",
    "UIAction",
    "UIBarButtonItem",
    "UIMenu",
    "UIDeferredMenuElement",
    "UIContextualAction",
    "UIContextMenuConfiguration",
    "UIKeyCommand",
    "UISwitch",
    "UISlider",
    "UIStepper",
    "UISegmentedControl",
    "UITextField",
    "UIDatePicker",
    "UIAlertAction",
    "UITapGestureRecognizer",
    "UILongPressGestureRecognizer",
];

/// `SwiftUI` modifiers that attach an action: `.name(` or `.name {`.
const SWIFT_ACTION_MODIFIERS: &[&str] = &[
    "onTapGesture",
    "onLongPressGesture",
    "contextMenu",
    "swipeActions",
    "keyboardShortcut",
    "accessibilityAction",
    "accessibilityActions",
    "onDelete",
    "onMove",
    "refreshable",
    "addTarget",
];

/// Compose and View controls, refused as constructed (`Name(` or `Name {`).
const KOTLIN_CONTROLS: &[&str] = &[
    "Button",
    "IconButton",
    "TextButton",
    "OutlinedButton",
    "ElevatedButton",
    "FilledTonalButton",
    "FilledIconButton",
    "FilledTonalIconButton",
    "OutlinedIconButton",
    "IconToggleButton",
    "FilledIconToggleButton",
    "FloatingActionButton",
    "SmallFloatingActionButton",
    "LargeFloatingActionButton",
    "ExtendedFloatingActionButton",
    "Switch",
    "Checkbox",
    "TriStateCheckbox",
    "RadioButton",
    "Slider",
    "RangeSlider",
    "DropdownMenu",
    "DropdownMenuItem",
    "ExposedDropdownMenuBox",
    "TextField",
    "OutlinedTextField",
    "BasicTextField",
    "SegmentedButton",
    "NavigationBarItem",
    "NavigationRailItem",
    "NavigationDrawerItem",
    "Tab",
    "LeadingIconTab",
    "FilterChip",
    "AssistChip",
    "InputChip",
    "SuggestionChip",
    "ElevatedFilterChip",
    "ElevatedAssistChip",
    "ElevatedSuggestionChip",
    "SearchBar",
    "DockedSearchBar",
    "PopupMenu",
    "CustomAccessibilityAction",
];

/// Compose modifiers and View listeners that attach an action: refused after a `.`, or called.
const KOTLIN_ACTION_MODIFIERS: &[&str] = &[
    "clickable",
    "combinedClickable",
    "toggleable",
    "triStateToggleable",
    "selectable",
    "setOnClickListener",
    "setOnLongClickListener",
    "setOnMenuItemClickListener",
    "onKeyEvent",
    "onPreviewKeyEvent",
    "detectTapGestures",
];

/// Calls whose string arguments are UI text: a literal anywhere inside is refused.
const SWIFT_TEXT_CALLS: &[&str] = &[
    "Text",
    "Label",
    "TextField",
    "SecureField",
    "Section",
    "Toggle",
    "Picker",
    "Menu",
    "Button",
    "Link",
    "ShareLink",
    "Tab",
    "ContentUnavailableView",
    "UIAlertController",
    "UIAlertAction",
    "UIAction",
    "UIMenu",
    "UIBarButtonItem",
    "UIContextualAction",
    "navigationTitle",
    "navigationBarTitle",
    "accessibilityLabel",
    "accessibilityHint",
    "accessibilityValue",
    "accessibilityInputLabels",
    "help",
    "alert",
    "confirmationDialog",
    "badge",
    "searchable",
    "setTitle",
];

const KOTLIN_TEXT_CALLS: &[&str] = &[
    "Text",
    "BasicText",
    "ClickableText",
    "Tab",
    "makeText",
    "showSnackbar",
    "setText",
    "setTitle",
    "setContentDescription",
    "announceForAccessibility",
];

/// Named arguments and semantics properties that are UI text: `name = "…"` is refused.
const KOTLIN_TEXT_NAMES: &[&str] = &[
    "text",
    "label",
    "title",
    "contentDescription",
    "stateDescription",
    "onClickLabel",
    "onLongClickLabel",
    "placeholder",
    "paneTitle",
];

/// Calls whose strings are never shown: logs, assertions, errors, annotations.
const SWIFT_SILENT_CALLS: &[&str] = &[
    "print",
    "debugPrint",
    "NSLog",
    "os_log",
    "fatalError",
    "precondition",
    "preconditionFailure",
    "assert",
    "assertionFailure",
    "Logger",
    "available",
    // Identifiers and format patterns, never shown.
    "accessibilityIdentifier",
    "dateFormat",
    "setLocalizedDateFormatFromTemplate",
];

const KOTLIN_SILENT_CALLS: &[&str] = &[
    "println",
    "print",
    "require",
    "check",
    "error",
    "requireNotNull",
    "checkNotNull",
    "assert",
    "TODO",
    // Identifiers and format patterns, never shown.
    "testTag",
    "SimpleDateFormat",
    "ofPattern",
    "DecimalFormat",
    "applyPattern",
    "applyLocalizedPattern",
];

/// Properties whose string is an identifier or a format pattern: `name = "…"` is never shown.
const SILENT_PROPERTIES: &[&str] = &["testTag", "dateFormat", "positiveFormat", "negativeFormat"];

/// Compose named arguments that attach an action to a call that is no control of its own:
/// `Surface(onClick = …)`, `Card(onClick = …)`.
const KOTLIN_ACTION_ARGUMENTS: &[&str] =
    &["onClick", "onLongClick", "onDoubleClick", "onCheckedChange"];

/// Logger methods (`logger.error(…)`, `Log.w(…)`).
const LOG_METHODS: &[&str] = &[
    "debug", "info", "notice", "warning", "error", "fault", "trace", "critical", "log", "v", "d",
    "i", "w", "e", "wtf",
];

const SWIFT_STORAGE: &[&str] = &[
    "UserDefaults",
    "NSUbiquitousKeyValueStore",
    "NSUserDefaults",
];

const KOTLIN_STORAGE: &[&str] = &[
    "SharedPreferences",
    "getPreferences",
    "getSharedPreferences",
    "getDefaultSharedPreferences",
    "PreferenceManager",
    "EncryptedSharedPreferences",
    "DataStore",
    "preferencesDataStore",
    "dataStore",
    "PreferenceDataStoreFactory",
    "DataStoreFactory",
];

const SWIFT_GLYPHS: &[&str] = &["systemName", "systemImage", "systemImageName"];

const KOTLIN_GLYPHS: &[&str] = &[
    "painterResource",
    "vectorResource",
    "imageResource",
    "ImageVector",
    "rememberVectorPainter",
    "getDrawable",
    "Icons",
];

const SWIFT_LOCALIZATION: &[&str] = &[
    "NSLocalizedString",
    "LocalizedStringKey",
    "LocalizedStringResource",
];

const KOTLIN_LOCALIZATION: &[&str] = &[
    "stringResource",
    "pluralStringResource",
    "stringArrayResource",
];

/// Declarations: a name after them is declared, not constructed.
const DECLARATIONS: &[&str] = &[
    "struct",
    "class",
    "enum",
    "protocol",
    "extension",
    "func",
    "fun",
    "typealias",
    "interface",
    "object",
    "case",
];

fn before(tokens: &[Token], at: usize, back: usize) -> Option<&Token> {
    at.checked_sub(back).and_then(|index| tokens.get(index))
}

fn after(tokens: &[Token], at: usize, ahead: usize) -> Option<&Token> {
    at.checked_add(ahead).and_then(|index| tokens.get(index))
}

fn opens_call(token: Option<&Token>) -> bool {
    token.is_some_and(|token| token.is_punct('(') || token.is_punct('{'))
}

/// Whether the name at `at` is constructed: called or given a trailing closure, and neither
/// declared nor reached as a member (`Role.Button`), unless through its module (`SwiftUI.Button`).
fn constructed(tokens: &[Token], at: usize) -> bool {
    if !opens_call(after(tokens, at, 1)) {
        return false;
    }
    if before(tokens, at, 1).is_some_and(|token| {
        token.kind == Kind::Ident && DECLARATIONS.contains(&token.text.as_str())
    }) {
        return false;
    }
    if before(tokens, at, 1).is_some_and(|token| token.is_punct('.')) {
        return before(tokens, at, 2).is_some_and(|token| {
            matches!(
                token.text.as_str(),
                "SwiftUI" | "UIKit" | "material3" | "material" | "foundation"
            )
        });
    }
    true
}

fn after_dot(tokens: &[Token], at: usize) -> bool {
    before(tokens, at, 1).is_some_and(|token| token.is_punct('.'))
}

/// The rule an identifier breaks, if any.
fn ident_finding(shell: Shell, tokens: &[Token], at: usize) -> Option<(Rule, String)> {
    let token = tokens.get(at)?;
    let name = token.text.as_str();
    let next = after(tokens, at, 1);
    let found = |rule: Rule, what: &str| Some((rule, what.to_owned()));
    match shell {
        Shell::Ios => {
            if SWIFT_CONTROLS.contains(&name) && constructed(tokens, at) {
                return found(Rule::Control, name);
            }
            if name == "toolbar"
                && after_dot(tokens, at)
                && (next.is_some_and(|token| token.is_punct('{'))
                    || (next.is_some_and(|token| token.is_punct('('))
                        && !after(tokens, at, 2).is_some_and(|token| token.is_punct('.'))))
            {
                return found(Rule::Control, ".toolbar");
            }
            if SWIFT_ACTION_MODIFIERS.contains(&name) && after_dot(tokens, at) && opens_call(next) {
                return found(Rule::Control, &format!(".{name}"));
            }
            if matches!(name, "AppStorage" | "SceneStorage")
                && before(tokens, at, 1).is_some_and(|token| token.is_punct('@'))
            {
                return found(Rule::Storage, &format!("@{name}"));
            }
            if SWIFT_STORAGE.contains(&name) {
                return found(Rule::Storage, name);
            }
            if matches!(name, "Image" | "UIImage" | "NSImage") && constructed(tokens, at) {
                return found(Rule::Glyph, name);
            }
            if SWIFT_GLYPHS.contains(&name) {
                return found(Rule::Glyph, name);
            }
            if SWIFT_LOCALIZATION.contains(&name)
                || (name == "String"
                    && next.is_some_and(|token| token.is_punct('('))
                    && after(tokens, at, 2).is_some_and(|token| token.is_ident("localized")))
            {
                return found(Rule::Text, name);
            }
        }
        Shell::Android => {
            if KOTLIN_CONTROLS.contains(&name) && constructed(tokens, at) {
                return found(Rule::Control, name);
            }
            if KOTLIN_ACTION_MODIFIERS.contains(&name)
                && (after_dot(tokens, at) || opens_call(next))
                && !before(tokens, at, 1).is_some_and(|token| token.is_ident("fun"))
            {
                return found(Rule::Control, name);
            }
            // Semantics actions: `onClick(label) { … }`, `onClick { … }`.
            if matches!(name, "onClick" | "onLongClick")
                && opens_call(next)
                && !before(tokens, at, 1).is_some_and(|token| token.is_ident("fun"))
            {
                return found(Rule::Control, name);
            }
            if KOTLIN_STORAGE.contains(&name) {
                return found(Rule::Storage, name);
            }
            if matches!(name, "Icon" | "Image") && constructed(tokens, at) {
                return found(Rule::Glyph, name);
            }
            if KOTLIN_GLYPHS.contains(&name) {
                return found(Rule::Glyph, name);
            }
            if name == "R"
                && next.is_some_and(|token| token.is_punct('.'))
                && let Some(kind) = after(tokens, at, 2)
            {
                match kind.text.as_str() {
                    "drawable" | "mipmap" => return found(Rule::Glyph, "R.drawable"),
                    "string" | "plurals" | "array" => return found(Rule::Text, "R.string"),
                    _ => {}
                }
            }
            if KOTLIN_LOCALIZATION.contains(&name) {
                return found(Rule::Text, name);
            }
        }
    }
    None
}

/// A literal that reads as words for a person: two words, or one capitalized word ("Share").
/// Keys, paths, MIME types, formats and modes do not ("text/plain", "r", "%d", "settings.open").
fn is_prose(text: &str) -> bool {
    let interpolated = text.contains(HOLE) && text.contains(char::is_whitespace);
    let text: String = text.chars().filter(|c| *c != HOLE).collect();
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace())
        .filter(|word| word.chars().any(char::is_alphabetic))
        .collect();
    match words.as_slice() {
        [] => false,
        // "\(count) notes": words around a value.
        [_] if interpolated => true,
        [word] => {
            let mut chars = word.chars().skip_while(|c| !c.is_alphabetic());
            chars.next().is_some_and(char::is_uppercase)
                && chars.next().is_some_and(char::is_lowercase)
        }
        _ => true,
    }
}

/// What an open parenthesis belongs to, for the literals inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// A UI text call: any literal inside is refused.
    Text,
    /// A log, an assertion, an error, an annotation: literals inside are never shown.
    Silent,
    Other,
}

fn frame(shell: Shell, tokens: &[Token], open: usize) -> Frame {
    let Some(callee) = before(tokens, open, 1).filter(|token| token.kind == Kind::Ident) else {
        return Frame::Other;
    };
    let name = callee.text.as_str();
    let marker = before(tokens, open, 2);
    let annotation = marker.is_some_and(|token| token.is_punct('@') || token.is_punct('#'));
    let method = marker.is_some_and(|token| token.is_punct('.'));
    let (silent, text) = match shell {
        Shell::Ios => (SWIFT_SILENT_CALLS, SWIFT_TEXT_CALLS),
        Shell::Android => (KOTLIN_SILENT_CALLS, KOTLIN_TEXT_CALLS),
    };
    if annotation
        || silent.contains(&name)
        || (method && LOG_METHODS.contains(&name))
        || name.ends_with("Exception")
        || name.ends_with("Error")
    {
        Frame::Silent
    } else if text.contains(&name) {
        Frame::Text
    } else {
        Frame::Other
    }
}

/// The legacy helpers of a shell, by name, with the rule a call to one breaks: each type or
/// function a legacy file ([`F5_LEGACY`]) declares at its top level (or in a top-level
/// `extension`), not private, whose body constructs a control or draws a glyph, itself or through
/// another helper: `IconAction`, `Pixel`, `Tool`, `Glyph`, the legacy screens. A call to one is
/// that control or glyph: outside the registry a new file may not call it, and each call in a
/// legacy file counts in the baseline. Methods of types are not helpers: their names are too
/// common to tell apart, and they are reached through their type.
type Helpers = BTreeMap<String, Rule>;

/// Keywords that declare a type or a function.
const DECLARES: &[&str] = &[
    "extension",
    "struct",
    "class",
    "enum",
    "actor",
    "protocol",
    "interface",
    "object",
    "func",
    "fun",
];

/// Declared names that are never helpers: a view's body, an initializer.
const NOT_HELPERS: &[&str] = &["body", "init", "makeBody", "Companion"];

/// A type or function declared in a file: its name and the tokens from its keyword to the end of
/// its body.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Declaration {
    name: String,
    /// Its keyword: `struct`, `fun`, `extension`…
    keyword: String,
    private: bool,
    /// At the file's top level, or right inside a top-level `extension`.
    top: bool,
    start: usize,
    end: usize,
}

/// The name a declaration keyword at `at` declares: `struct Name`, `fun <T> Name`, the `name` of
/// `fun Receiver.name`. None for `enum class` (the `class` declares), `object :` and the like.
fn declared_name(tokens: &[Token], at: usize) -> Option<String> {
    let mut index = at.saturating_add(1);
    if tokens.get(index).is_some_and(|token| token.is_punct('<')) {
        let mut depth = 0_usize;
        while let Some(token) = tokens.get(index) {
            if token.is_punct('<') {
                depth = depth.saturating_add(1);
            } else if token.is_punct('>') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            index = index.saturating_add(1);
        }
        index = index.saturating_add(1);
    }
    let first = tokens
        .get(index)
        .filter(|token| token.kind == Kind::Ident)?;
    if DECLARES.contains(&first.text.as_str())
        || matches!(first.text.as_str(), "var" | "let" | "val")
    {
        return None;
    }
    let mut name = first.text.clone();
    while tokens
        .get(index.saturating_add(1))
        .is_some_and(|token| token.is_punct('.'))
        && let Some(member) = tokens
            .get(index.saturating_add(2))
            .filter(|token| token.kind == Kind::Ident)
    {
        name.clone_from(&member.text);
        index = index.saturating_add(2);
    }
    Some(name)
}

/// The types and functions a file declares, each with the tokens of its body: up to its closing
/// brace, or, for an expression body (`fun F() = Icon(…)`), up to the next declaration.
fn declarations(tokens: &[Token]) -> Vec<Declaration> {
    let mut out: Vec<Declaration> = Vec::new();
    // Declarations whose body brace is open: index in `out`, brace depth inside.
    let mut open: Vec<(usize, usize)> = Vec::new();
    // A declaration whose body has not started: index in `out`, brace and bracket depth.
    let mut pending: Option<(usize, usize, usize)> = None;
    let (mut depth, mut parens) = (0_usize, 0_usize);
    for (at, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Ident
            && DECLARES.contains(&token.text.as_str())
            && !before(tokens, at, 1).is_some_and(|token| token.is_punct('.'))
        {
            if let Some((index, _, _)) = pending.take()
                && let Some(declaration) = out.get_mut(index)
            {
                declaration.end = at.saturating_sub(1);
            }
            if let Some(name) = declared_name(tokens, at) {
                let line = token.line;
                let private = tokens
                    .get(..at)
                    .unwrap_or_default()
                    .iter()
                    .rev()
                    .take_while(|token| token.line == line)
                    .any(|token| token.is_ident("private") || token.is_ident("fileprivate"));
                let in_extension = |index: &(usize, usize)| {
                    out.get(index.0)
                        .is_some_and(|outer| outer.keyword == "extension" && outer.top)
                };
                let top = depth == 0 || (depth == 1 && open.last().is_some_and(in_extension));
                pending = Some((out.len(), depth, parens));
                out.push(Declaration {
                    name,
                    keyword: token.text.clone(),
                    private,
                    top,
                    start: at,
                    end: tokens.len(),
                });
            }
            continue;
        }
        if token.is_punct('(') || token.is_punct('[') {
            parens = parens.saturating_add(1);
        } else if token.is_punct(')') || token.is_punct(']') {
            parens = parens.saturating_sub(1);
        } else if token.is_punct('{') {
            if let Some((index, at_depth, at_parens)) = pending
                && at_depth == depth
                && at_parens == parens
            {
                pending = None;
                open.push((index, depth.saturating_add(1)));
            }
            depth = depth.saturating_add(1);
        } else if token.is_punct('}') {
            if let Some((index, at_depth, _)) = pending
                && at_depth == depth
            {
                pending = None;
                if let Some(declaration) = out.get_mut(index) {
                    declaration.end = at;
                }
            }
            while let Some((index, inside)) = open.last().copied()
                && inside >= depth
            {
                open.pop();
                if let Some(declaration) = out.get_mut(index) {
                    declaration.end = at;
                }
            }
            depth = depth.saturating_sub(1);
        }
    }
    out
}

/// The helpers declared in `legacy` files, to a fixed point: a function that calls a helper is
/// one too.
fn helpers_of(shell: Shell, legacy: &[&Source]) -> Helpers {
    let mut helpers = Helpers::new();
    loop {
        let mut next = Helpers::new();
        for source in legacy {
            let found = findings(shell, &source.tokens, &helpers);
            for declaration in declarations(&source.tokens) {
                if declaration.private
                    || !declaration.top
                    || declaration.keyword == "extension"
                    || NOT_HELPERS.contains(&declaration.name.as_str())
                {
                    continue;
                }
                let inside = found.iter().filter(|finding| {
                    (declaration.start..=declaration.end).contains(&finding.token)
                        && matches!(finding.rule, Rule::Control | Rule::Glyph)
                });
                for finding in inside {
                    // A helper with both is a control helper: `Control` sorts first.
                    let rule = next.entry(declaration.name.clone()).or_insert(finding.rule);
                    *rule = (*rule).min(finding.rule);
                }
            }
        }
        if next == helpers {
            return helpers;
        }
        helpers = next;
    }
}

/// Whether the name at `at` calls a helper: `Name(`, `Name {` or `.name(`, not its declaration.
fn helper_call(tokens: &[Token], at: usize, helpers: &Helpers) -> Option<Rule> {
    let rule = helpers.get(tokens.get(at)?.text.as_str())?;
    let declared = before(tokens, at, 1).is_some_and(|token| {
        token.kind == Kind::Ident && DECLARATIONS.contains(&token.text.as_str())
    });
    (opens_call(after(tokens, at, 1)) && !declared).then_some(*rule)
}

/// Every finding in a scanned file, in order. `helpers` are the shell's legacy helpers.
fn findings(shell: Shell, tokens: &[Token], helpers: &Helpers) -> Vec<Finding> {
    let mut out = Vec::new();
    // Per open parenthesis: what it belongs to, and the name it calls.
    let mut frames: Vec<(Frame, Option<String>)> = Vec::new();
    let mut named_text: BTreeSet<usize> = BTreeSet::new();
    let mut push = |token: &Token, at: usize, rule: Rule, what: String| {
        out.push(Finding {
            line: token.line,
            rule,
            what,
            token: at,
        });
    };
    for (at, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Punct if token.is_punct('(') => {
                let callee = before(tokens, at, 1)
                    .filter(|token| token.kind == Kind::Ident)
                    .map(|token| token.text.clone());
                frames.push((frame(shell, tokens, at), callee));
            }
            Kind::Punct if token.is_punct(')') => {
                frames.pop();
            }
            Kind::Ident => {
                if let Some(rule) = helper_call(tokens, at, helpers) {
                    let what = format!("{}, a legacy {} helper", token.text, rule.id());
                    push(token, at, rule, what);
                } else if let Some((rule, what)) = ident_finding(shell, tokens, at) {
                    push(token, at, rule, what);
                }
                let name = token.text.as_str();
                let assigned = after(tokens, at, 1).is_some_and(|token| token.is_punct('='))
                    && !after(tokens, at, 2).is_some_and(|token| token.is_punct('='));
                let declared = before(tokens, at, 1).is_some_and(|token| {
                    ["val", "var", "let"]
                        .iter()
                        .any(|kind| token.is_ident(kind))
                });
                // `Surface(onClick = …)`: an action given to a call that is no control itself.
                let callee = frames.last().and_then(|(_, callee)| callee.as_deref());
                let control_call = callee.is_some_and(|callee| {
                    KOTLIN_CONTROLS.contains(&callee)
                        || KOTLIN_ACTION_MODIFIERS.contains(&callee)
                        || helpers.contains_key(callee)
                });
                if shell == Shell::Android
                    && KOTLIN_ACTION_ARGUMENTS.contains(&name)
                    && assigned
                    && !declared
                    && !control_call
                {
                    push(token, at, Rule::Control, format!("{name} = …"));
                }
                if assigned && SILENT_PROPERTIES.contains(&name) {
                    named_text.insert(at.saturating_add(2));
                }
                let named = shell == Shell::Android
                    && KOTLIN_TEXT_NAMES.contains(&name)
                    && assigned
                    && after(tokens, at, 2).is_some_and(|token| token.kind == Kind::Str);
                if named {
                    named_text.insert(at.saturating_add(2));
                    push(token, at, Rule::Text, format!("{name} = \"…\""));
                }
            }
            Kind::Str => {
                if named_text.contains(&at)
                    || frames.iter().any(|(frame, _)| *frame == Frame::Silent)
                {
                    continue;
                }
                let what = if frames.last().map(|(frame, _)| *frame) == Some(Frame::Text) {
                    "a literal in a text call"
                } else if is_prose(&token.text) {
                    "a prose literal"
                } else {
                    continue;
                };
                push(token, at, Rule::Text, format!("{what}: {:?}", token.text));
            }
            Kind::Punct | Kind::Number => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// parity-allow.toml: the exceptions

#[derive(Clone, Debug)]
struct Site {
    file: String,
    snippet: String,
}

#[derive(Clone, Debug)]
struct Exception {
    id: String,
    rule: Rule,
    sites: BTreeMap<Shell, Site>,
}

fn exceptions_from(text: &str) -> Result<Vec<Exception>, String> {
    let table: toml::Table = text.parse().map_err(|error| format!("{error}"))?;
    if let Some(key) = table.keys().find(|key| *key != "exception") {
        return Err(format!("unknown key {key}"));
    }
    let mut out: Vec<Exception> = Vec::new();
    let entries = table
        .get("exception")
        .map(|value| value.as_array().ok_or("exception is an array of tables"))
        .transpose()?
        .cloned()
        .unwrap_or_default();
    for entry in entries {
        let entry = entry.as_table().ok_or("exception is an array of tables")?;
        let field = |name: &str| {
            entry
                .get(name)
                .and_then(toml::Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("an exception needs a {name}"))
        };
        let id = field("id")?;
        field("reason")?;
        let rule = Rule::parse(&field("rule")?).ok_or_else(|| format!("{id}: unknown rule"))?;
        let known = ["id", "reason", "rule", "ios", "android"];
        if let Some(key) = entry.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(format!("{id}: unknown key {key}"));
        }
        let mut sites = BTreeMap::new();
        for shell in Shell::ALL {
            let site = entry
                .get(shell.key())
                .and_then(toml::Value::as_table)
                .ok_or_else(|| {
                    format!(
                        "{id}: no {} site: an exception is never one-sided",
                        shell.key()
                    )
                })?;
            let part = |name: &str| {
                site.get(name)
                    .and_then(toml::Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{id}: the {} site needs a {name}", shell.key()))
            };
            sites.insert(
                shell,
                Site {
                    file: part("file")?,
                    snippet: part("snippet")?,
                },
            );
        }
        if out.iter().any(|exception| exception.id == id) {
            return Err(format!("exception {id} is listed twice"));
        }
        out.push(Exception { id, rule, sites });
    }
    Ok(out)
}

fn exceptions() -> Vec<Exception> {
    let path = repo().join("scripts/mobile/parity-allow.toml");
    exceptions_from(&read(&path)).unwrap_or_else(|error| panic!("parity-allow.toml: {error}"))
}

/// Applies the markers of `source`: each takes away exactly one finding of its exception's rule
/// on its own line, at the exception's site. Returns what is left and the marker problems.
fn apply_markers(
    shell: Shell,
    source: &Source,
    mut found: Vec<Finding>,
    exceptions: &[Exception],
    seen: &mut BTreeMap<(String, Shell), usize>,
) -> (Vec<Finding>, Vec<String>) {
    let mut problems = Vec::new();
    for (id, line) in &source.markers {
        let place = format!("{}:{line}", source.path);
        let Some(exception) = exceptions.iter().find(|exception| exception.id == *id) else {
            problems.push(format!(
                "{place}: parity-allow: {id:?} is no exception of parity-allow.toml"
            ));
            continue;
        };
        let count = seen.entry((id.clone(), shell)).or_default();
        *count = count.saturating_add(1);
        let site = exception.sites.get(&shell);
        if site.is_none_or(|site| site.file != source.path) {
            problems.push(format!(
                "{place}: parity-allow: {id} belongs to {} in the {} shell",
                site.map_or("no file", |site| site.file.as_str()),
                shell.name()
            ));
            continue;
        }
        // The snippet is matched against the code of the marker's line, token by token: text
        // that only appears in the marker's comment, or in a string, names nothing.
        let snippet: Vec<String> = site.map_or_else(Vec::new, |site| {
            scan::scan(&site.snippet, shell.lang())
                .tokens
                .into_iter()
                .map(|token| token.text)
                .collect()
        });
        let spans: Vec<std::ops::Range<usize>> = (0..source.tokens.len())
            .filter(|start| {
                !snippet.is_empty()
                    && snippet.iter().enumerate().all(|(offset, text)| {
                        source
                            .tokens
                            .get(start.saturating_add(offset))
                            .is_some_and(|token| token.line == *line && token.text == *text)
                    })
            })
            .map(|start| start..start.saturating_add(snippet.len()))
            .collect();
        if spans.is_empty() {
            problems.push(format!(
                "{place}: parity-allow: {id} is not on the code its snippet names"
            ));
            continue;
        }
        let hits: Vec<usize> = found
            .iter()
            .enumerate()
            .filter(|(_, finding)| {
                finding.line == *line
                    && finding.rule == exception.rule
                    && spans.iter().any(|span| span.contains(&finding.token))
            })
            .map(|(index, _)| index)
            .collect();
        match hits.as_slice() {
            [one] => {
                found.remove(*one);
            }
            [] => problems.push(format!(
                "{place}: parity-allow: {id} is unused: no {} finding in its snippet",
                exception.rule.id()
            )),
            _ => problems.push(format!(
                "{place}: parity-allow: {id} covers {} {} findings; a marker covers exactly one",
                hits.len(),
                exception.rule.id()
            )),
        }
    }
    (found, problems)
}

// ---------------------------------------------------------------------------------------------
// The legacy baseline: a ratchet

/// Per legacy file, per rule, its count of findings.
type Baseline = BTreeMap<String, BTreeMap<Rule, usize>>;

const BASELINE: &str = "scripts/mobile/parity-baseline.toml";

/// The shell files that were legacy at F5. The baseline may only hold these: a file written
/// since is never legacy. This list only ever loses lines, as files move onto the core.
const F5_LEGACY: &[&str] = &[
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ClipActivity.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/MainActivity.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/AppearanceStore.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/Clip.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/CoverCache.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/IntentRoutes.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/LinkHistory.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/Media.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/Prefs.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/SafProvider.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/data/VaultRepository.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Adaptive.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Bars.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Gestures.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Shell.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Shortcuts.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/TaskCheckbox.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/shell/Toasts.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/theme/Theme.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/ImageViewer.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/SyntaxHighlight.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/base/Base.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/base/Cells.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/base/Definition.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/base/Kanban.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/files/Drawer.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/graph/Canvas.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/graph/Controls.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/graph/Geometry.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/graph/Graph.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/graph/NodeAccessibility.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/note/Note.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/search/Search.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/settings/Fonts.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/settings/Gallery.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/settings/Notices.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/settings/Settings.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/todo/Todo.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/todo/TodoSheets.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/workspace/DocumentViewport.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/workspace/ToastQueue.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/workspace/TodoQuery.kt",
    "apps/native-android/app/src/main/java/build/mycelium/datalith/native/workspace/Workspace.kt",
    "apps/native-ios/Datalith/AppModel.swift",
    "apps/native-ios/Datalith/BaseCellField.swift",
    "apps/native-ios/Datalith/BaseGraphView.swift",
    "apps/native-ios/Datalith/BasePresentation.swift",
    "apps/native-ios/Datalith/BaseView.swift",
    "apps/native-ios/Datalith/BrowserActions.swift",
    "apps/native-ios/Datalith/BrowserSheets.swift",
    "apps/native-ios/Datalith/DatalithApp.swift",
    "apps/native-ios/Datalith/DocumentObservation.swift",
    "apps/native-ios/Datalith/EmphasisEdit.swift",
    "apps/native-ios/Datalith/FileShare.swift",
    "apps/native-ios/Datalith/FontSettings.swift",
    "apps/native-ios/Datalith/GraphScene.swift",
    "apps/native-ios/Datalith/GraphTouchSurface.swift",
    "apps/native-ios/Datalith/GraphTransform.swift",
    "apps/native-ios/Datalith/ImageViewer.swift",
    "apps/native-ios/Datalith/KanbanView.swift",
    "apps/native-ios/Datalith/LicenseNotice.swift",
    "apps/native-ios/Datalith/LicensesView.swift",
    "apps/native-ios/Datalith/MarkdownTable.swift",
    "apps/native-ios/Datalith/NoteEditor.swift",
    "apps/native-ios/Datalith/NoteReader.swift",
    "apps/native-ios/Datalith/PaneLayout.swift",
    "apps/native-ios/Datalith/PaneSheet.swift",
    "apps/native-ios/Datalith/PropertyCard.swift",
    "apps/native-ios/Datalith/SearchPanel.swift",
    "apps/native-ios/Datalith/SettingsView.swift",
    "apps/native-ios/Datalith/Shell.swift",
    "apps/native-ios/Datalith/ShellPan.swift",
    "apps/native-ios/Datalith/Sidebar.swift",
    "apps/native-ios/Datalith/Theme.swift",
    "apps/native-ios/Datalith/ThemeDocument.swift",
    "apps/native-ios/Datalith/ThemeFonts.swift",
    "apps/native-ios/Datalith/ThemeGallery.swift",
    "apps/native-ios/Datalith/ThemeLibrary.swift",
    "apps/native-ios/Datalith/TodoListView.swift",
    "apps/native-ios/Datalith/TodoPresentation.swift",
    "apps/native-ios/Datalith/TodoSheets.swift",
    "apps/native-ios/Datalith/VaultService.swift",
    "apps/native-ios/ShareExtension/ShareViewController.swift",
    "apps/native-ios/Shared/ShareBarTheme.swift",
    "apps/native-ios/Shared/SharedVaults.swift",
];

/// What the baseline's counts count. Each format counts more than the one before it, so versions
/// are compared only within one format, and the file must be in this one. 1: F5. 2: also calls
/// to legacy helpers, named actions and semantics actions, and the code inside string templates.
/// Raising it is a reviewed change of this file, never of the baseline alone.
const BASELINE_FORMAT: i64 = 2;

/// A baseline and its format (1 when the file names none).
fn baseline_from(text: &str) -> Result<(i64, Baseline), String> {
    let mut table: toml::Table = text.parse().map_err(|error| format!("{error}"))?;
    let format = match table.remove("format") {
        None => 1,
        Some(value) => value
            .as_integer()
            .filter(|format| (1..=BASELINE_FORMAT).contains(format))
            .ok_or_else(|| format!("format is a whole number up to {BASELINE_FORMAT}"))?,
    };
    let mut out = Baseline::new();
    for (path, counts) in table {
        let counts = counts
            .as_table()
            .ok_or_else(|| format!("{path}: a table of rule = count"))?;
        let mut rules = BTreeMap::new();
        for (rule, count) in counts {
            let rule = Rule::parse(rule).ok_or_else(|| format!("{path}: unknown rule {rule}"))?;
            let count = count
                .as_integer()
                .and_then(|count| usize::try_from(count).ok())
                .ok_or_else(|| format!("{path}: counts are whole numbers"))?;
            rules.insert(rule, count);
        }
        out.insert(path, rules);
    }
    Ok((format, out))
}

fn baseline_text(baseline: &Baseline) -> String {
    let mut text = String::from(
        "# The legacy ratchet of the parity contract (architecture §12.7), read by\n\
         # crates/datalith-native-core/tests/parity_shells.rs behind scripts/mobile/check-parity.sh.\n\
         #\n\
         # Per shell file not yet moved onto the core, the count of each private-UI rule it still\n\
         # breaks (control, glyph, text, storage), as at F5. A count can only go down and a file\n\
         # can only leave: the check fails when a count rises, when a file not listed at F5 is\n\
         # added, and when a count falls without being lowered here. Lower it with\n\
         #   PARITY_BASELINE=lower scripts/mobile/check-parity.sh\n\
         # which only ever lowers. Each A and I milestone empties its files; the file is empty at X1.\n\
         # `format` is what the counts count (BASELINE_FORMAT in parity_shells.rs): versions are\n\
         # compared within one format only.\n",
    );
    let _ = writeln!(text, "\nformat = {BASELINE_FORMAT}");
    for (path, rules) in baseline {
        let _ = write!(text, "\n[\"{path}\"]\n");
        for (rule, count) in rules {
            let _ = writeln!(text, "{} = {count}", rule.id());
        }
    }
    text
}

/// Every committed version of the baseline reachable from HEAD, newest first, and the versions
/// that could not be read. Empty when git or the history is not there (a shallow clone has one
/// version, which check-parity.sh refuses under CI).
fn committed_baselines() -> (Vec<(String, i64, Baseline)>, Vec<String>) {
    let root = repo();
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
    };
    let Some(log) = git(&["log", "--full-history", "--format=%h", "--", BASELINE]) else {
        return (Vec::new(), vec![format!("git log -- {BASELINE} failed")]);
    };
    let mut versions = Vec::new();
    let mut unreadable = Vec::new();
    for commit in String::from_utf8_lossy(&log.stdout).lines() {
        // In a partial clone the blob is fetched here; a failed fetch must not drop a version.
        let Some(shown) = git(&["show", &format!("{commit}:{BASELINE}")]) else {
            unreadable.push(format!("{BASELINE} at {commit} could not be read"));
            continue;
        };
        match baseline_from(&String::from_utf8_lossy(&shown.stdout)) {
            Ok((format, baseline)) => versions.push((commit.to_owned(), format, baseline)),
            Err(error) => {
                unreadable.push(format!("{BASELINE} at {commit} does not parse: {error}"));
            }
        }
    }
    (versions, unreadable)
}

/// Where `newer` holds more than `older`: a new file, a new rule, a higher count.
fn raised(older: &Baseline, newer: &Baseline) -> Vec<String> {
    let mut out = Vec::new();
    for (path, rules) in newer {
        let Some(before) = older.get(path) else {
            out.push(format!("{path} was added"));
            continue;
        };
        for (rule, count) in rules {
            let was = before.get(rule).copied().unwrap_or(0);
            if *count > was {
                out.push(format!("{path}: {} rose from {was} to {count}", rule.id()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The scan of both shells

/// Every problem of the private-UI check, and each scanned file's counts.
struct Report {
    problems: Vec<String>,
    counts: Baseline,
}

fn check_shells(baseline: &Baseline, exceptions: &[Exception]) -> Report {
    let mut problems = Vec::new();
    let mut counts = Baseline::new();
    let mut seen: BTreeMap<(String, Shell), usize> = BTreeMap::new();
    let mut scanned: BTreeSet<String> = BTreeSet::new();
    for shell in Shell::ALL {
        let sources = sources(shell);
        let legacy: Vec<&Source> = sources
            .iter()
            .filter(|source| F5_LEGACY.contains(&source.path.as_str()))
            .collect();
        let helpers = helpers_of(shell, &legacy);
        for source in &sources {
            scanned.insert(source.path.clone());
            let registry = shell.in_registry(&source.path);
            let all = findings(shell, &source.tokens, &helpers)
                .into_iter()
                .filter(|finding| !(registry && finding.rule.registry_may()))
                .collect();
            let (found, marker_problems) = apply_markers(shell, source, all, exceptions, &mut seen);
            problems.extend(marker_problems);
            let mut per_rule: BTreeMap<Rule, usize> = BTreeMap::new();
            for finding in &found {
                let count = per_rule.entry(finding.rule).or_default();
                *count = count.saturating_add(1);
            }
            if !per_rule.is_empty() {
                counts.insert(source.path.clone(), per_rule.clone());
            }
            let Some(allowed) = baseline.get(&source.path) else {
                problems.extend(found.iter().map(|finding| {
                    format!(
                        "{}:{}: {} — {}",
                        source.path,
                        finding.line,
                        finding.rule.id(),
                        finding.what
                    )
                }));
                continue;
            };
            if registry {
                problems.push(format!("{}: a registry file is never legacy", source.path));
            }
            for rule in Rule::ALL {
                let now = per_rule.get(&rule).copied().unwrap_or(0);
                let was = allowed.get(&rule).copied().unwrap_or(0);
                if now > was {
                    let lines: Vec<String> = found
                        .iter()
                        .filter(|finding| finding.rule == rule)
                        .map(|finding| format!("    {}: {}", finding.line, finding.what))
                        .collect();
                    problems.push(format!(
                        "{}: {} findings rose from {was} to {now}: legacy files only shrink; \
                         take the new code's labels, icons, controls and settings from the \
                         core\n{}",
                        source.path,
                        rule.id(),
                        lines.join("\n")
                    ));
                } else if now < was {
                    problems.push(format!(
                        "{}: {} findings fell from {was} to {now}: lower {BASELINE} \
                         (PARITY_BASELINE=lower scripts/mobile/check-parity.sh)",
                        source.path,
                        rule.id()
                    ));
                }
            }
        }
    }
    problems.extend(unbound(exceptions, &seen));
    problems.extend(stale_baseline(baseline, &scanned));
    Report { problems, counts }
}

/// The exceptions whose marker is missing or repeated in a shell.
fn unbound(exceptions: &[Exception], seen: &BTreeMap<(String, Shell), usize>) -> Vec<String> {
    let mut problems = Vec::new();
    for exception in exceptions {
        for shell in Shell::ALL {
            match seen.get(&(exception.id.clone(), shell)).copied() {
                Some(1) => {}
                None => problems.push(format!(
                    "exception {} has no `parity-allow: {}` marker in the {} shell: an exception \
                     is never one-sided",
                    exception.id,
                    exception.id,
                    shell.name()
                )),
                Some(many) => problems.push(format!(
                    "exception {} has {many} markers in the {} shell: one per shell",
                    exception.id,
                    shell.name()
                )),
            }
        }
    }
    problems
}

/// Baseline entries that are not, or no longer, legacy files with findings.
fn stale_baseline(baseline: &Baseline, scanned: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, rules) in baseline {
        if !F5_LEGACY.contains(&path.as_str()) {
            problems.push(format!(
                "{BASELINE} lists {path}, which was not legacy at F5: a new file is never legacy"
            ));
        }
        if !scanned.contains(path) {
            problems.push(format!(
                "{BASELINE} lists {path}, which is no shell source: remove it"
            ));
        }
        if rules.values().any(|count| *count == 0) || rules.is_empty() {
            problems.push(format!("{BASELINE}: {path} holds a zero count: remove it"));
        }
    }
    problems
}

fn baseline() -> Baseline {
    let (format, baseline) = baseline_from(&read(&repo().join(BASELINE)))
        .unwrap_or_else(|error| panic!("{BASELINE}: {error}"));
    assert_eq!(
        format, BASELINE_FORMAT,
        "{BASELINE}: format must be {BASELINE_FORMAT}, what the check now counts"
    );
    baseline
}

/// The baseline problems that need git: a count raised against a committed version of the same
/// format.
fn baseline_history(current: &Baseline) -> Vec<String> {
    let (versions, unreadable) = committed_baselines();
    let mut problems = Vec::new();
    // Under CI every committed version must be compared: one that is skipped could hide a raise.
    // Locally (no git, an offline partial clone) the ratchet checks what it can read.
    if std::env::var_os("CI").is_some() {
        problems.extend(
            unreadable
                .into_iter()
                .map(|problem| format!("{problem}: the ratchet needs every version under CI")),
        );
    }
    for (commit, format, committed) in &versions {
        if *format != BASELINE_FORMAT {
            continue;
        }
        for raise in raised(committed, current) {
            problems.push(format!(
                "{BASELINE}: {raise} since {commit}: the baseline only goes down"
            ));
        }
    }
    for pair in versions.windows(2) {
        if let [
            (newer_commit, newer_format, newer),
            (older_commit, older_format, older),
        ] = pair
        {
            if newer_format != older_format {
                continue;
            }
            for raise in raised(older, newer) {
                problems.push(format!(
                    "{BASELINE}: {raise} in {newer_commit} (after {older_commit}): the baseline \
                     only goes down"
                ));
            }
        }
    }
    problems
}

/// Private UI in the shells, and the problems of the baseline and the exceptions.
fn private_ui() -> Vec<String> {
    let current = baseline();
    let report = check_shells(&current, &exceptions());
    let mut problems = report.problems;
    problems.extend(baseline_history(&current));
    if std::env::var_os("PARITY_BASELINE").is_some_and(|value| value == "lower") {
        assert!(
            std::env::var_os("CI").is_none(),
            "PARITY_BASELINE=lower is refused when CI is set: lower the baseline locally"
        );
        let lowered: Baseline = current
            .iter()
            .filter_map(|(path, rules)| {
                let now = report.counts.get(path)?;
                let rules: BTreeMap<Rule, usize> = rules
                    .iter()
                    .filter_map(|(rule, was)| {
                        let count = now.get(rule).copied().unwrap_or(0).min(*was);
                        (count > 0).then_some((*rule, count))
                    })
                    .collect();
                (!rules.is_empty()).then(|| (path.clone(), rules))
            })
            .collect();
        std::fs::write(repo().join(BASELINE), baseline_text(&lowered))
            .unwrap_or_else(|error| panic!("{error}"));
        problems.retain(|problem| !problem.contains("lower "));
        problems.retain(|problem| !problem.contains("remove it"));
    }
    problems
}

#[test]
fn parity_shells_have_no_private_ui() {
    let problems = private_ui();
    assert!(
        problems.is_empty(),
        "private UI in the shells: take labels, icons, controls and settings from the core's \
         catalog and draw them with the registry's renderers (architecture §12.7):\n{}",
        problems.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// Resources: no string table of the shells' own

/// The Android string resources a platform file may need, by name, with the `[platform]` name of
/// `strings/en.toml` each must equal. Nothing else is a string resource: app text is the core's.
const ANDROID_PLATFORM_STRINGS: &[(&str, &str)] =
    &[("app_name", "app_name"), ("share_name", "share_name")];

fn platform_names() -> BTreeMap<String, String> {
    LOCALES
        .iter()
        .find(|(language, _)| *language == strings::FALLBACK)
        .and_then(|(_, source)| strings::parse(source).ok())
        .unwrap_or_else(|| panic!("strings/en.toml does not parse"))
        .platform_names
}

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

/// A string resource of a values file: its tag (`string`, `plurals`, `string-array`, or `item`
/// typed `string`), its name and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StringResource {
    tag: String,
    name: String,
    text: String,
}

/// Each string resource of an XML file, read with an XML parser: either quote style, any
/// attribute order, `<item type="string">` as surely as `<string>`.
fn string_resources(xml: &str) -> Result<Vec<StringResource>, String> {
    let document = roxmltree::Document::parse(xml).map_err(|error| error.to_string())?;
    Ok(document
        .descendants()
        .filter(roxmltree::Node::is_element)
        .filter_map(|node| {
            let tag = node.tag_name().name();
            let tag = match tag {
                "string" | "plurals" | "string-array" => tag.to_owned(),
                "item" => {
                    let kind = node.attribute("type")?;
                    matches!(kind, "string" | "plurals" | "array")
                        .then(|| format!("item type=\"{kind}\""))?
                }
                _ => return None,
            };
            let text: String = node
                .descendants()
                .filter(roxmltree::Node::is_text)
                .filter_map(|text| text.text())
                .collect();
            Some(StringResource {
                tag,
                name: node.attribute("name").unwrap_or_default().to_owned(),
                text: text.trim().to_owned(),
            })
        })
        .collect())
}

/// UI text in the shells' resource files: string tables, layouts and menus.
fn resource_problems() -> Vec<String> {
    let names = platform_names();
    let mut problems = Vec::new();
    for path in shell_files(Shell::Android) {
        let parts: Vec<&str> = path.split('/').collect();
        let Some(res) = parts.iter().position(|part| *part == "res") else {
            continue;
        };
        let folder = parts
            .get(res.saturating_add(1))
            .copied()
            .unwrap_or_default();
        if ["layout", "menu", "navigation"]
            .iter()
            .any(|kind| folder.starts_with(kind))
        {
            problems.push(format!(
                "{path}: the shells build UI in code from the core's view models, not in XML"
            ));
            continue;
        }
        if !has_extension(&path, &["xml"]) {
            continue;
        }
        let xml = read(&repo().join(&path));
        let resources = match string_resources(&xml) {
            Ok(resources) => resources,
            Err(error) => {
                problems.push(format!("{path}: not XML the check can read: {error}"));
                continue;
            }
        };
        for StringResource { tag, name, text } in resources {
            let platform = ANDROID_PLATFORM_STRINGS
                .iter()
                .find(|(resource, _)| *resource == name)
                .map(|(_, key)| *key);
            match platform {
                Some(key) if tag == "string" && names.get(key) == Some(&text) => {}
                Some(key) => problems.push(format!(
                    "{path}: <{tag} name=\"{name}\"> must be the string [platform] {key} of \
                     strings/en.toml"
                )),
                None => problems.push(format!(
                    "{path}: <{tag} name=\"{name}\">: app text comes from the core's strings, \
                     never from a string resource"
                )),
            }
        }
        let document = roxmltree::Document::parse(&xml).ok();
        let nodes = document.iter().flat_map(roxmltree::Document::descendants);
        for node in nodes.filter(roxmltree::Node::is_element) {
            for name in ["text", "title", "contentDescription", "hint", "tooltipText"] {
                if node
                    .attribute((ANDROID_NS, name))
                    .is_some_and(|value| !value.starts_with('@') && !value.starts_with('?'))
                {
                    problems.push(format!(
                        "{path}: android:{name} holds text: app text comes from the core"
                    ));
                }
            }
        }
    }
    for path in shell_files(Shell::Ios) {
        if has_extension(&path, &["strings", "stringsdict", "xcstrings"]) {
            problems.push(format!(
                "{path}: app text comes from the core's strings, never from a string table"
            ));
        }
    }
    for shell in Shell::ALL {
        let foreign: &[&str] = match shell {
            Shell::Ios => &["m", "mm", "c", "cpp", "kt", "java"],
            Shell::Android => &["swift", "m", "mm"],
        };
        for path in shell_files(shell) {
            let native = path.contains("/cpp/") || path.contains("/jni/");
            if has_extension(&path, foreign) && !native {
                problems.push(format!(
                    "{path}: a source the parity check cannot scan: write the shell in {}",
                    shell.extensions().join(" or ")
                ));
            }
        }
    }
    problems
}

#[test]
fn parity_shells_have_no_string_tables() {
    let problems = resource_problems();
    assert!(
        problems.is_empty(),
        "UI text outside the core (architecture §12.5):\n{}",
        problems.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// The registry

/// Effects a shell may leave without an action, each because the platform lacks the capability
/// that makes the core ask for it (architecture §12.6).
const EFFECT_EXEMPT: &[(Shell, &str, Capability)] =
    &[(Shell::Ios, "LeaveApp", Capability::SystemBack)];

/// The body of the branch handling `variant` in a registry's `switch` or `when`, as tokens.
fn branch_body(shell: Shell, tokens: &[Token], variant: &str) -> Option<Vec<Token>> {
    match shell {
        Shell::Ios => swift_case_body(tokens, &lower_camel(variant)),
        Shell::Android => kotlin_branch_body(tokens, variant),
    }
}

/// Swift: from the `:` after `case … .name …` to the next `case`, `default` or the closing brace.
fn swift_case_body(tokens: &[Token], name: &str) -> Option<Vec<Token>> {
    let mut depth = 0_usize;
    let mut case_depth = None;
    let mut start = None;
    for (at, token) in tokens.iter().enumerate() {
        if token.is_punct('{') {
            depth = depth.saturating_add(1);
        } else if token.is_punct('}') {
            if start.is_some() && Some(depth) == case_depth {
                return Some(tokens.get(start?..at)?.to_vec());
            }
            depth = depth.saturating_sub(1);
        } else if (token.is_ident("case") || token.is_ident("default"))
            && Some(depth) == case_depth
            && let Some(from) = start
        {
            return Some(tokens.get(from..at)?.to_vec());
        } else if token.is_ident("case") && start.is_none() {
            let pattern_end = (at..tokens.len())
                .find(|index| tokens.get(*index).is_some_and(|token| token.is_punct(':')))?;
            let pattern = tokens.get(at..pattern_end)?;
            let names = pattern.windows(2).any(|pair| {
                pair.first().is_some_and(|token| token.is_punct('.'))
                    && pair.get(1).is_some_and(|token| token.is_ident(name))
            });
            if names {
                case_depth = Some(depth);
                start = Some(pattern_end.saturating_add(1));
            }
        }
    }
    None
}

/// Kotlin: after `Effect.Name ->` (or `is Effect.Name ->`), the block or the expression up to the
/// next branch, which starts a line with `is`, `else` or `Kind.`.
fn kotlin_branch_body(tokens: &[Token], variant: &str) -> Option<Vec<Token>> {
    let named = tokens.windows(3).position(|three| {
        three.get(1).is_some_and(|token| token.is_punct('.'))
            && three.get(2).is_some_and(|token| token.is_ident(variant))
            && three.first().is_some_and(|token| token.kind == Kind::Ident)
    })?;
    let arrow = (named..tokens.len().saturating_sub(1)).find(|at| {
        tokens.get(*at).is_some_and(|token| token.is_punct('-'))
            && tokens
                .get(at.saturating_add(1))
                .is_some_and(|token| token.is_punct('>'))
    })?;
    let from = arrow.saturating_add(2);
    let first = tokens.get(from)?;
    if first.is_punct('{') {
        let mut depth = 0_usize;
        for (at, token) in tokens.iter().enumerate().skip(from) {
            if token.is_punct('{') {
                depth = depth.saturating_add(1);
            } else if token.is_punct('}') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(tokens.get(from..=at)?.to_vec());
                }
            }
        }
        return None;
    }
    let mut depth = 0_usize;
    let mut end = tokens.len();
    for (at, token) in tokens.iter().enumerate().skip(from) {
        let new_line = before(tokens, at, 1).is_some_and(|previous| previous.line != token.line);
        if depth == 0
            && new_line
            && at > from
            && (token.is_ident("is")
                || token.is_ident("else")
                || after(tokens, at, 1).is_some_and(|next| next.is_punct('.'))
                    && token.text.starts_with(char::is_uppercase))
        {
            end = at;
            break;
        }
        if token.is_punct('(') || token.is_punct('{') {
            depth = depth.saturating_add(1);
        } else if token.is_punct(')') || token.is_punct('}') {
            if depth == 0 {
                end = at;
                break;
            }
            depth = depth.saturating_sub(1);
        }
    }
    Some(tokens.get(from..end)?.to_vec())
}

/// Whether a branch body does nothing: empty, `Unit`, `{}`, `break`, a bare `return`, `()`.
fn does_nothing(body: &[Token]) -> bool {
    let inner: Vec<&str> = body
        .iter()
        .map(|token| token.text.as_str())
        .filter(|text| !matches!(*text, "{" | "}" | "(" | ")" | ";"))
        .collect();
    matches!(
        inner.as_slice(),
        [] | ["Unit" | "break" | "return" | "null"] | ["return", "Unit"]
    ) || (inner.first() == Some(&"return") && inner.get(1) == Some(&"@") && inner.len() == 3)
}

/// What one shell still owes the registry: missing files, unnamed variants, catch-alls, stubs.
fn registry_debt(shell: Shell) -> Vec<String> {
    let root = repo();
    let registry = root.join(shell.registry());
    let mut debt = Vec::new();
    let expected = shell.registry_files();
    let mut present = Vec::new();
    walk(&registry, &mut present);
    for path in &present {
        // By its path inside the registry: `feature/Item.kt` is not the registry's `Item.kt`.
        let name = path
            .strip_prefix(&registry)
            .ok()
            .and_then(Path::to_str)
            .unwrap_or_default();
        if !expected.contains(name) {
            debt.push(format!(
                "{}/{name}: the registry holds one file per closed kind or generic renderer",
                shell.registry()
            ));
        }
        let tokens = scan::scan(&read(path), shell.lang()).tokens;
        for stub in shell.stubs() {
            for (at, _) in tokens.iter().enumerate() {
                let matches = stub.iter().enumerate().all(|(offset, text)| {
                    after(&tokens, at, offset).is_some_and(|token| token.text == *text)
                });
                if matches {
                    let line = tokens.get(at).map_or(0, |token| token.line);
                    debt.push(format!(
                        "{}/{name}:{line}: {:?} is a catch-all or a stub",
                        shell.registry(),
                        stub.concat()
                    ));
                }
            }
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
        let tokens = scan::scan(&text, shell.lang()).tokens;
        let code: String = tokens
            .iter()
            .map(|token| token.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .replace(" . ", ".");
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
                continue;
            }
            if kind.name != "Effect" {
                continue;
            }
            let exempt = EFFECT_EXEMPT
                .iter()
                .any(|(exempt, name, _)| *exempt == shell && name == variant);
            let body = branch_body(shell, &tokens, variant);
            if !exempt && body.as_deref().is_none_or(does_nothing) {
                debt.push(format!(
                    "{}/Effect.{}: Effect::{variant} is handled by doing nothing: route it, or \
                     exempt it in EFFECT_EXEMPT if the platform lacks its capability",
                    shell.registry(),
                    shell.extension()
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

/// Whether `text` holds `word` with no identifier character right after it.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text
            .get(at.saturating_add(word.len())..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|next| next.is_alphanumeric() || next == '_')
    })
}

#[test]
fn parity_shells_handle_every_kind() {
    for (shell, variant, capability) in EFFECT_EXEMPT {
        let platform = match shell {
            Shell::Ios => PlatformKind::Ios,
            Shell::Android => PlatformKind::Android,
        };
        assert!(
            !Capabilities::for_platform(platform).has(*capability),
            "EFFECT_EXEMPT: {} has {capability:?}, so it must handle Effect::{variant}",
            shell.name()
        );
    }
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

// ---------------------------------------------------------------------------------------------
// Platform names

/// What an intent filter offers: the launcher entry or the share target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Launcher,
    Share,
}

fn offer(filter: roxmltree::Node<'_, '_>) -> Option<Offer> {
    let named = |tag: &str, value: &str| {
        filter.children().any(|child| {
            child.has_tag_name(tag) && child.attribute((ANDROID_NS, "name")) == Some(value)
        })
    };
    if named("action", "android.intent.action.SEND")
        || named("action", "android.intent.action.SEND_MULTIPLE")
    {
        Some(Offer::Share)
    } else if named("action", "android.intent.action.MAIN")
        && named("category", "android.intent.category.LAUNCHER")
    {
        Some(Offer::Launcher)
    } else {
        None
    }
}

/// An activity's name without its package, so a flavour's `.ClipActivity` meets the main one.
fn short_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The labels the system shows for the app and its share target, in every production manifest
/// (each source set's, which the build merges): every `android:label` the application, an
/// activity or an intent filter sets must be the app's name, or the share target's name on the
/// share target. A share target with no label of its own shows the application's.
fn manifest_problems(
    manifests: &[(String, String)],
    resources: &BTreeMap<String, String>,
    app: &str,
    share: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut documents = Vec::new();
    for (path, xml) in manifests {
        match roxmltree::Document::parse(xml) {
            Ok(document) => documents.push((path, document)),
            Err(error) => problems.push(format!("{path}: not XML the check can read: {error}")),
        }
    }
    let activities = |document: &roxmltree::Document<'_>| -> Vec<(String, bool)> {
        document
            .descendants()
            .filter(|node| node.has_tag_name("activity") || node.has_tag_name("activity-alias"))
            .map(|node| {
                let name = short_name(node.attribute((ANDROID_NS, "name")).unwrap_or_default());
                let labelled = node.attribute((ANDROID_NS, "label")).is_some();
                (name.to_owned(), labelled)
            })
            .collect()
    };
    let shares: BTreeSet<String> = documents
        .iter()
        .flat_map(|(_, document)| document.descendants())
        .filter(|node| node.has_tag_name("intent-filter") && offer(*node) == Some(Offer::Share))
        .filter_map(|node| node.parent_element())
        .filter_map(|node| node.attribute((ANDROID_NS, "name")))
        .map(|name| short_name(name).to_owned())
        .collect();
    let mut launchers = 0_usize;
    for (path, document) in &documents {
        for node in document.descendants().filter(roxmltree::Node::is_element) {
            let tag = node.tag_name().name();
            if tag == "intent-filter" && offer(node) == Some(Offer::Launcher) {
                launchers = launchers.saturating_add(1);
            }
            let Some(label) = node.attribute((ANDROID_NS, "label")) else {
                continue;
            };
            let resolved = label
                .strip_prefix("@string/")
                .map_or(Some(label), |name| resources.get(name).map(String::as_str));
            let on_share = match tag {
                "intent-filter" => offer(node) == Some(Offer::Share),
                "activity" | "activity-alias" => node
                    .attribute((ANDROID_NS, "name"))
                    .is_some_and(|name| shares.contains(short_name(name))),
                _ => false,
            };
            let expected = if on_share { share } else { app };
            if resolved != Some(expected) {
                problems.push(format!(
                    "{path}: <{tag}> android:label={label:?} shows {resolved:?}, not the [platform] \
                     name {expected:?} of strings/en.toml"
                ));
            }
        }
    }
    // Variant overlays (debug, release, flavours) are merged into main only for their own
    // variant: the labels every shipping variant shows must come from the main source set.
    let is_main = |path: &str| path == "main" || path.contains("/src/main/");
    let application_labelled =
        documents
            .iter()
            .filter(|(path, _)| is_main(path))
            .any(|(_, document)| {
                document.descendants().any(|node| {
                    node.has_tag_name("application")
                        && node.attribute((ANDROID_NS, "label")).is_some()
                })
            });
    if !application_labelled {
        problems.push("the main manifest gives <application> no android:label".to_owned());
    }
    if launchers == 0 {
        problems.push("no manifest has a launcher activity".to_owned());
    }
    if shares.is_empty() {
        problems.push("no manifest has a share target".to_owned());
    }
    for name in &shares {
        let labelled = documents
            .iter()
            .filter(|(path, _)| is_main(path))
            .any(|(_, document)| {
                activities(document)
                    .iter()
                    .any(|(activity, labelled)| activity == name && *labelled)
            });
        if !labelled && app != share {
            problems.push(format!(
                "{name} shows the application's label {app:?}, not the share name {share:?}"
            ));
        }
    }
    problems
}

/// The app name and the share target's name in the platform files are `[platform]`'s.
#[test]
fn parity_platform_names_match() {
    let names = platform_names();
    let name = |key: &str| {
        names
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

    let files = shell_files(Shell::Android);
    let resources: BTreeMap<String, String> = files
        .iter()
        .filter(|path| path.contains("/res/values") && has_extension(path, &["xml"]))
        .flat_map(|path| {
            string_resources(&read(&repo().join(path)))
                .unwrap_or_else(|error| panic!("{path}: {error}"))
        })
        .filter(|resource| resource.tag == "string" || resource.tag == "item type=\"string\"")
        .map(|resource| (resource.name, resource.text))
        .collect();
    let manifests: Vec<(String, String)> = files
        .iter()
        .filter(|path| path.ends_with("/AndroidManifest.xml"))
        .map(|path| (path.clone(), read(&repo().join(path))))
        .collect();
    let problems = manifest_problems(&manifests, &resources, &app, &share);
    assert!(
        problems.is_empty(),
        "Android app and share names:\n{}",
        problems.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// The debt report

/// `scripts/mobile/check-parity.sh --debt`: what each shell still owes, without failing.
#[test]
#[ignore = "a report, run by check-parity.sh --debt"]
fn parity_debt() {
    let current = baseline();
    let mut report = String::new();
    for shell in Shell::ALL {
        let debt = registry_debt(shell);
        let _ = writeln!(report, "== {} ==", shell.name());
        if debt.is_empty() {
            let _ = writeln!(report, "registry: complete");
        } else {
            let _ = writeln!(report, "registry: {} to do", debt.len());
            for line in &debt {
                let _ = writeln!(report, "  {line}");
            }
        }
        let legacy: Vec<(&String, &BTreeMap<Rule, usize>)> = current
            .iter()
            .filter(|(path, _)| path.starts_with(&format!("{}/", shell.root())))
            .collect();
        let _ = writeln!(report, "legacy files still to move: {}", legacy.len());
        for (path, rules) in legacy {
            let counts: Vec<String> = rules
                .iter()
                .map(|(rule, count)| format!("{} {count}", rule.id()))
                .collect();
            let _ = writeln!(report, "  {path} ({})", counts.join(", "));
        }
    }
    let mut problems = private_ui();
    problems.extend(resource_problems());
    if !problems.is_empty() {
        let _ = writeln!(report, "== private UI ==");
        for line in problems {
            let _ = writeln!(report, "  {line}");
        }
    }
    println!("{report}");
}

// ---------------------------------------------------------------------------------------------
// The checks check what they should

fn rules_of(shell: Shell, code: &str) -> Vec<(usize, &'static str)> {
    let tokens = scan::without_imports(scan::scan(code, shell.lang()).tokens);
    findings(shell, &tokens, &Helpers::new())
        .into_iter()
        .map(|finding| (finding.line, finding.rule.id()))
        .collect()
}

#[test]
fn checks_read_what_they_should() {
    assert_eq!(screaming("SidebarToolbar"), "SIDEBAR_TOOLBAR");
    assert_eq!(screaming("ActionList"), "ACTION_LIST");
    assert_eq!(screaming("OpenUrl"), "OPEN_URL");
    assert_eq!(screaming("Bar"), "BAR");
    assert!(has_word("case .share(let x)", ".share"));
    assert!(!has_word("case .shareIn", ".share"));
    assert!(is_prose("Share"));
    assert!(is_prose("\u{1} notes"));
    assert!(!is_prose("text/plain"));
    assert!(!is_prose("settings.open"));
    assert!(!is_prose("r"));
    assert!(!is_prose("%d"));
}

/// The reviewer's bypasses of F5, each a finding now.
#[test]
fn private_ui_is_found_by_syntax() {
    let swift = "struct Private: View {\n\
                 @AppStorage(\"x\") var x = false\n\
                 let caption = \"Share\"\n\
                 var body: some View {\n\
                 Button { x.toggle() } label: {\n\
                 Text(caption)\n\
                 Image(\"share\")\n\
                 }\n\
                 Text(\"\\(n)\")\n\
                 // Button( in a comment\n\
                 .onTapGesture { }\n\
                 Image(systemName: \"gear\")\n\
                 }\n\
                 }";
    assert_eq!(
        rules_of(Shell::Ios, swift),
        [
            (2, "storage"),
            (3, "text"),
            (5, "control"),
            (7, "glyph"),
            (9, "text"),
            (11, "control"),
            (12, "glyph"),
            (12, "glyph"),
        ]
    );
    let kotlin = "import androidx.compose.foundation.clickable\n\
                  @Composable fun Private() {\n\
                  Box(Modifier.clickable { })\n\
                  Icon(painterResource(android.R.drawable.ic_menu_share), null)\n\
                  IconButton(onClick = {}) { }\n\
                  Text(\"Hello\")\n\
                  val prefs = context.getSharedPreferences(\"p\", 0)\n\
                  Modifier.semantics { contentDescription = \"share\" }\n\
                  Log.w(\"Tag\", \"Failed to open it\")\n\
                  }";
    assert_eq!(
        rules_of(Shell::Android, kotlin),
        [
            (3, "control"),
            (4, "glyph"),
            (4, "glyph"),
            (4, "glyph"),
            (5, "control"),
            (6, "text"),
            (7, "storage"),
            (8, "text"),
        ]
    );
    // Compose actions given as named arguments or semantics actions, and the activity's
    // preferences.
    let kotlin = "Surface(onClick = { open() }) { }\n\
                  Card(modifier = m, onClick = go) { }\n\
                  Box(Modifier.semantics { onClick { true } })\n\
                  Box(Modifier.semantics { onLongClick(label = l) { true } })\n\
                  val p = activity.getPreferences(0)\n\
                  IconButton(onClick = {}) { }\n\
                  fun Row(onClick: () -> Unit = {}) { val onClick = 1 }";
    assert_eq!(
        rules_of(Shell::Android, kotlin),
        [
            (1, "control"),
            (2, "control"),
            (3, "control"),
            (4, "control"),
            (5, "storage"),
            (6, "control"),
        ]
    );
    // Identifiers and format patterns are not prose.
    let swift = "Text(item.label).accessibilityIdentifier(\"settings open\")\n\
                 formatter.dateFormat = \"yyyy MM dd\"\n\
                 let t = DateFormatter.dateFormat(fromTemplate: \"yyyy MM dd\", options: 0, locale: nil)\n\
                 f.setLocalizedDateFormatFromTemplate(\"yyyy MM dd\")";
    assert_eq!(rules_of(Shell::Ios, swift), []);
    let kotlin = "Box(Modifier.testTag(\"settings open\"))\n\
                  Box(Modifier.semantics { testTag = \"settings open\" })\n\
                  val f = SimpleDateFormat(\"yyyy MM dd\", Locale.US)\n\
                  val g = DateTimeFormatter.ofPattern(\"yyyy MM dd\")";
    assert_eq!(rules_of(Shell::Android, kotlin), []);
    // A template's code is code: what follows a `{` in a char inside it is still scanned.
    let kotlin = "val n = \"${text.count { it == '{' }}\"\nButton(onClick = {}) { }";
    assert_eq!(rules_of(Shell::Android, kotlin), [(2, "control")]);
    // Layout stays free: stacks, padding, frames, colours and the core's own strings.
    let layout = "VStack(spacing: 4) { Text(item.label).padding(8).frame(maxWidth: .infinity) }\n\
                  .accessibilityIdentifier(item.key)";
    assert_eq!(rules_of(Shell::Ios, layout), []);
    let layout = "Row(Modifier.fillMaxWidth().padding(8.dp)) { Text(item.label, color = c) }";
    assert_eq!(rules_of(Shell::Android, layout), []);
}

#[test]
fn registry_membership_is_by_path_component() {
    assert!(Shell::Ios.in_registry("apps/native-ios/Datalith/Parity/Item.swift"));
    assert!(!Shell::Ios.in_registry("apps/native-ios/Datalith/ParityExtras.swift"));
    assert!(!Shell::Ios.in_registry("apps/native-ios/Datalith/Parity/Extras.swift"));
    let android = Shell::Android.registry();
    assert!(Shell::Android.in_registry(&format!("{android}/Item.kt")));
    assert!(!Shell::Android.in_registry(&format!("{android}/feature/Item.kt")));
    // Only the generated roots are skipped, not any folder named `Generated`.
    assert!(!skipped_dir("Generated"));
    assert_eq!(GENERATED_ROOTS, ["apps/native-ios/Generated"]);
    assert!(android_production(
        "apps/native-android/app/src/main/kotlin/a/B.kt"
    ));
    assert!(android_production(
        "apps/native-android/app/src/free/java/a/B.kt"
    ));
    assert!(!android_production(
        "apps/native-android/app/src/test/java/a/B.kt"
    ));
    assert!(!android_production(
        "apps/native-android/app/src/androidTest/java/a/B.kt"
    ));
}

/// The reviewer's bypass: a new view that calls a legacy helper, even wrapped in `AnyView` or a
/// `ViewModifier`, ships a control of its own.
#[test]
fn legacy_helper_calls_are_found() {
    let legacy = |path: &str, text: &str, lang: Lang| Source {
        path: path.to_owned(),
        tokens: scan::without_imports(scan::scan(text, lang).tokens),
        markers: Vec::new(),
    };
    let theme = legacy(
        "Theme.swift",
        "struct Pixel: View { var body: some View { Image(name) } }\n\
         struct IconAction: View {\n  var body: some View { Button(action: action) { Pixel(icon) } }\n}\n\
         private struct Hidden: View { var body: some View { Button(\"\") {} } }\n\
         enum Theme { static let ink = 1 }\n\
         struct Screen { func open() { Toggle(isOn: x) {} } }\n\
         extension View { func barItem() -> some View { Toggle(isOn: x) {} } }",
        Lang::Swift,
    );
    let helpers = helpers_of(Shell::Ios, &[&theme]);
    let names: Vec<(&str, Rule)> = helpers
        .iter()
        .map(|(name, rule)| (name.as_str(), *rule))
        .collect();
    assert_eq!(
        names,
        [
            ("IconAction", Rule::Control),
            ("Pixel", Rule::Glyph),
            ("Screen", Rule::Control),
            ("barItem", Rule::Control),
        ]
    );
    let caller = "struct NewView: View {\n\
                  var body: some View { AnyView(IconAction(icon: \"gear\", label: l, id: k) {}) }\n\
                  }\n\
                  struct Wrap: ViewModifier {\n\
                  func body(content: Content) -> some View { content.overlay(IconAction(icon: i, label: l, id: k) {}) }\n\
                  }\n\
                  let p = Pixel(icon)\n\
                  let v = Text(x).barItem()\n\
                  let s = Screen().open()";
    let tokens = scan::scan(caller, Lang::Swift).tokens;
    let found: Vec<(usize, Rule)> = findings(Shell::Ios, &tokens, &helpers)
        .into_iter()
        .map(|finding| (finding.line, finding.rule))
        .collect();
    assert_eq!(
        found,
        [
            (2, Rule::Control),
            (5, Rule::Control),
            (7, Rule::Glyph),
            (8, Rule::Control),
            (9, Rule::Control),
        ]
    );
    let bars = legacy(
        "Bars.kt",
        "@Composable\nfun Glyph(id: Int, label: String? = null) = Icon(painterResource(id), label)\n\
         @Composable\nfun Tool(id: Int, click: () -> Unit) {\n  Box(Modifier.combinedClickable(onClick = click)) { Glyph(id) }\n}\n\
         internal fun BarSurface(content: @Composable () -> Unit) { Column { content() } }",
        Lang::Kotlin,
    );
    let helpers = helpers_of(Shell::Android, &[&bars]);
    assert_eq!(
        helpers.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Glyph", "Tool"]
    );
    let caller = "@Composable fun NewBar() {\n  BarSurface {\n    Tool(R.x, click = {})\n    Glyph(1)\n  }\n}";
    let tokens = scan::scan(caller, Lang::Kotlin).tokens;
    let found: Vec<(usize, Rule)> = findings(Shell::Android, &tokens, &helpers)
        .into_iter()
        .map(|finding| (finding.line, finding.rule))
        .collect();
    assert_eq!(found, [(3, Rule::Control), (4, Rule::Glyph)]);
}

#[test]
fn effect_handlers_that_do_nothing_are_found() {
    let kotlin = "when (effect) {\n\
                  is Effect.Announce -> Unit\n\
                  Effect.LeaveApp -> moveTaskToBack(true)\n\
                  is Effect.CopyText ->\n    copy(effect.text)\n        .also { }\n\
                  Effect.PickFolder -> {}\n\
                  }";
    let tokens = scan::scan(kotlin, Lang::Kotlin).tokens;
    let nothing = |variant: &str| {
        kotlin_branch_body(&tokens, variant)
            .as_deref()
            .is_none_or(does_nothing)
    };
    assert!(nothing("Announce"));
    assert!(!nothing("LeaveApp"));
    assert!(!nothing("CopyText"));
    assert!(nothing("PickFolder"));
    let swift = "switch effect {\n\
                 case .announce: break\n\
                 case let .share(a, b): presenter.share(a, b)\n\
                 case .leaveApp:\n  return\n\
                 }";
    let tokens = scan::scan(swift, Lang::Swift).tokens;
    let nothing = |name: &str| {
        swift_case_body(&tokens, name)
            .as_deref()
            .is_none_or(does_nothing)
    };
    assert!(nothing("announce"));
    assert!(!nothing("share"));
    assert!(nothing("leaveApp"));
}

#[test]
fn markers_bind_to_one_finding_at_their_site() {
    let toml = "[[exception]]\nid = \"clear\"\nrule = \"control\"\nreason = \"r\"\n\
                ios = { file = \"a.swift\", snippet = \"Button\" }\n\
                android = { file = \"a.kt\", snippet = \"IconButton\" }\n";
    let exceptions = exceptions_from(toml).unwrap_or_else(|error| panic!("{error}"));
    let source = |path: &str, text: &str| {
        let scanned = scan::scan(text, Lang::Swift);
        Source {
            path: path.to_owned(),
            tokens: scanned.tokens,
            markers: scanned
                .comments
                .iter()
                .filter_map(|comment| {
                    let (_, id) = comment.text.split_once("parity-allow: ")?;
                    Some((id.trim().to_owned(), comment.line))
                })
                .collect(),
        }
    };
    let run = |source: &Source| {
        let found = findings(Shell::Ios, &source.tokens, &Helpers::new());
        let mut seen = BTreeMap::new();
        apply_markers(Shell::Ios, source, found, &exceptions, &mut seen)
    };
    // Its own line, its site: the one finding goes.
    let (left, problems) = run(&source("a.swift", "Button {} // parity-allow: clear"));
    assert!(left.is_empty() && problems.is_empty(), "{problems:?}");
    // Not the next line.
    let (left, problems) = run(&source("a.swift", "// parity-allow: clear\nButton {}"));
    assert_eq!((left.len(), problems.len()), (1, 1));
    // Not another file.
    let (left, problems) = run(&source("b.swift", "Button {} // parity-allow: clear"));
    assert_eq!((left.len(), problems.len()), (1, 1));
    // Not two findings.
    let (_, problems) = run(&source(
        "a.swift",
        "Button {}; Button {} // parity-allow: clear",
    ));
    assert_eq!(problems.len(), 1);
    // Not unused.
    let (_, problems) = run(&source("a.swift", "let x = 1 // parity-allow: clear"));
    assert_eq!(problems.len(), 1);
    // The snippet names the code, not the marker's comment: a toggle does not use the button's
    // exception by quoting it.
    let (left, problems) = run(&source(
        "a.swift",
        "Toggle(isOn: x) {} // parity-allow: clear Button {",
    ));
    assert_eq!((left.len(), problems.len()), (1, 1), "{problems:?}");
    let (left, problems) = run(&source(
        "a.swift",
        "Toggle(isOn: x) { Text(\"Button\") } // parity-allow: clear",
    ));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(left.iter().any(|finding| finding.rule == Rule::Control));
    // An exception names a site in both shells.
    assert!(
        exceptions_from(
            "[[exception]]\nid = \"x\"\nrule = \"control\"\nreason = \"r\"\n\
             ios = { file = \"a.swift\", snippet = \"Button\" }\n"
        )
        .is_err()
    );
}

#[test]
fn the_baseline_only_goes_down() {
    let parse = |text: &str| baseline_from(text).unwrap_or_else(|error| panic!("{error}"));
    let (format, older) = parse("[\"a.kt\"]\ntext = 2\n");
    assert_eq!(format, 1);
    let (_, newer) = parse("format = 2\n[\"a.kt\"]\ntext = 3\n[\"b.kt\"]\ncontrol = 1\n");
    assert_eq!(raised(&older, &newer).len(), 2);
    assert_eq!(raised(&newer, &older), Vec::<String>::new());
    assert_eq!(parse(&baseline_text(&newer)), (BASELINE_FORMAT, newer));
    // A format the check does not know is refused, so the file cannot jump ahead of the code.
    assert!(baseline_from(&format!("format = {}\n", BASELINE_FORMAT.saturating_add(1))).is_err());
}

#[test]
fn string_resources_and_labels_are_read_whole() {
    let xml = "<resources>\n<string name='app_name'>Datalith</string>\n\
               <string-array name=\"a\"><item>x</item></string-array>\n\
               <item type=\"string\" name=\"b\">Hello there</item>\n\
               <item type=\"id\" name=\"c\"/>\n</resources>";
    let found = string_resources(xml).unwrap_or_else(|error| panic!("{error}"));
    let tags: Vec<(&str, &str)> = found
        .iter()
        .map(|resource| (resource.tag.as_str(), resource.name.as_str()))
        .collect();
    assert_eq!(
        tags,
        [
            ("string", "app_name"),
            ("string-array", "a"),
            ("item type=\"string\"", "b")
        ]
    );
    assert!(
        found
            .first()
            .is_some_and(|resource| resource.text == "Datalith")
    );
    let ns = "xmlns:android=\"http://schemas.android.com/apk/res/android\"";
    let main = format!(
        "<manifest {ns}><application android:label='App'>\n\
         <activity android:name='a.MainActivity'><intent-filter>\n\
         <action android:name='android.intent.action.MAIN'/>\n\
         <category android:name='android.intent.category.LAUNCHER'/></intent-filter></activity>\n\
         <activity android:label=\"Clip\" android:name=\"a.ClipActivity\"><intent-filter>\n\
         <action android:name=\"android.intent.action.SEND\"/></intent-filter></activity>\n\
         </application></manifest>"
    );
    let resources = BTreeMap::from([("share".to_owned(), "Clip".to_owned())]);
    let run = |manifests: &[(&str, &str)]| {
        let manifests: Vec<(String, String)> = manifests
            .iter()
            .map(|(path, xml)| ((*path).to_owned(), (*xml).to_owned()))
            .collect();
        manifest_problems(&manifests, &resources, "App", "Clip")
    };
    assert_eq!(run(&[("main", &main)]), Vec::<String>::new());
    // A launcher activity that sets a label of its own.
    let launcher = main.replace(
        "<activity android:name='a.MainActivity'>",
        "<activity android:name='a.MainActivity' android:label='Other'>",
    );
    assert_eq!(run(&[("main", &launcher)]).len(), 1);
    // A release manifest that relabels the application or the share target.
    let release = format!(
        "<manifest {ns}><application android:label=\"Release\">\n\
         <activity android:name=\".ClipActivity\" android:label=\"@string/missing\"/>\n\
         </application></manifest>"
    );
    assert_eq!(run(&[("main", &main), ("release", &release)]).len(), 2);
    // A label only a debug overlay sets leaves the release build without one.
    let unlabelled = main.replace("<application android:label='App'>", "<application>");
    let debug = format!("<manifest {ns}><application android:label='App'/></manifest>");
    assert_eq!(run(&[("main", &unlabelled), ("debug", &debug)]).len(), 1);
    // A share target with no label of its own shows the application's.
    let inherits = main.replace(" android:label=\"Clip\"", "");
    assert_eq!(run(&[("main", &inherits)]).len(), 1);
    // A label on the share filter itself is what the chooser shows.
    let filter = main.replace(
        "<intent-filter>\n<action android:name=\"android.intent.action.SEND\"",
        "<intent-filter android:label=\"@string/share\">\n<action android:name=\"android.intent.action.SEND\"",
    );
    assert_eq!(run(&[("main", &filter)]), Vec::<String>::new());
}
