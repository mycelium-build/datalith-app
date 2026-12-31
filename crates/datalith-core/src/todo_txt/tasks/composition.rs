use super::{
    description_parts, due, set_task_description, set_task_due, set_task_priority, task_line,
    valid_date,
};

/// The picker supplies the project or context marker separately.
#[must_use]
pub fn task_tag_slug(query: &str) -> String {
    query
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '+' | '@'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TaskInput {
    pub title: String,
    pub priority: String,
    pub due: String,
    pub project: String,
    pub context: String,
}

impl TaskInput {
    fn tags(&self, title: &str, editing: bool) -> String {
        let mut tags = Vec::new();
        for (marker, value) in [('+', &self.project), ('@', &self.context)] {
            let name = task_tag_slug(value);
            if name.is_empty()
                || (!editing && title.split_whitespace().any(|w| w.starts_with(marker)))
            {
                continue;
            }
            tags.push(format!("{marker}{name}"));
        }
        tags.join(" ")
    }
}

/// A typed priority, tag or due date takes precedence over its picker.
#[must_use]
pub fn compose_task(input: &TaskInput, today: &str) -> Option<String> {
    let title = input.title.trim();
    if title.is_empty() || title.contains(['\r', '\n']) || !valid_date(today) {
        return None;
    }
    let (priority, text) = match title.split_once(char::is_whitespace) {
        Some((token, rest)) if matches!(token.as_bytes(), [b'(', b'A'..=b'Z', b')']) => {
            (token.get(1..2)?, rest.trim_start())
        }
        _ => (input.priority.as_str(), title),
    };
    let mut line = match priority.as_bytes() {
        [] => today.to_owned(),
        [b'A'..=b'Z'] => format!("({priority}) {today}"),
        _ => return None,
    };
    line.push(' ');
    line.push_str(text);
    let tags = input.tags(text, false);
    if !tags.is_empty() {
        line.push(' ');
        line.push_str(&tags);
    }
    if !input.due.is_empty() && !text.split_whitespace().any(|word| word.starts_with("due:")) {
        if !valid_date(&input.due) {
            return None;
        }
        line.push_str(" due:");
        line.push_str(&input.due);
    }
    Some(line)
}

fn metadata(word: &str) -> bool {
    word.split_once(':').is_some_and(|(key, value)| {
        key.starts_with(|c: char| c.is_ascii_alphabetic())
            && key
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            && !value.is_empty()
            && !value.starts_with('/')
    })
}

// Only the first tag of each kind belongs to a picker. Extra tags stay editable.
fn parts(task: &txtodo::Task) -> (TaskInput, Vec<String>) {
    let mut input = TaskInput {
        priority: task.priority.map_or_default(|p| p.as_char().to_string()),
        due: task
            .description
            .split_whitespace()
            .find_map(due::date)
            .unwrap_or_default()
            .to_owned(),
        ..TaskInput::default()
    };
    let mut extra = Vec::new();
    let (description, _) = description_parts(task);
    let mut title = Vec::new();
    for word in description.split_whitespace() {
        if word.starts_with('+') && word.len() > 1 && input.project.is_empty() {
            word.clone_into(&mut input.project);
        } else if word.starts_with('@') && word.len() > 1 && input.context.is_empty() {
            word.clone_into(&mut input.context);
        } else if metadata(word) {
            extra.push(word.to_owned());
        } else {
            title.push(word);
        }
    }
    input.title = title.join(" ");
    (input, extra)
}

#[must_use]
pub fn task_input(source: &str, line: u64) -> Option<TaskInput> {
    Some(parts(&task_line(source, line)?.2).0)
}

#[must_use]
pub fn apply_task_input(source: &str, line: u64, input: &TaskInput) -> Option<String> {
    let (old, extra) = parts(&task_line(source, line)?.2);
    let mut title = input.title.trim();
    if title.is_empty() {
        title = &old.title;
    }
    let mut result =
        if title == old.title && input.project == old.project && input.context == old.context {
            source.to_owned()
        } else {
            let mut body = vec![title.to_owned(), input.tags(title, true)];
            body.extend(extra);
            body.retain(|word| !word.is_empty());
            set_task_description(source, line, &body.join(" "))?
        };
    if input.priority != old.priority {
        result = set_task_priority(&result, line, &input.priority)?;
    }
    if input.due != old.due {
        result = set_task_due(&result, line, &input.due)?;
    }
    Some(result)
}

#[test]
fn composition_respects_authored_tokens_and_preserves_inner_spacing() {
    let mut input = TaskInput {
        title: "  Réserver  le café rec:+1w  ".into(),
        priority: "C".into(),
        due: "2027-01-02".into(),
        project: "+Fin d’année".into(),
        context: "Maison".into(),
    };
    let today = "2026-12-31";
    assert_eq!(
        compose_task(&input, today).unwrap(),
        "(C) 2026-12-31 Réserver  le café rec:+1w +Fin-d’année @Maison due:2027-01-02"
    );
    input.title = "(Z)\tAppeler +A +B @Maison due:2027-02-01 rec:1m".into();
    assert_eq!(
        compose_task(&input, today).unwrap(),
        "(Z) 2026-12-31 Appeler +A +B @Maison due:2027-02-01 rec:1m"
    );
    for title in ["", "  ", "one\r\ntwo"] {
        input.title = title.into();
        assert!(compose_task(&input, today).is_none());
    }
}

#[test]
fn editing_keeps_extensions_urls_and_extra_tags() {
    let source = "head\r\n  (C) 2026-12-31 Café   https://a.fr +A @B +C @D ref:1 ref:2 rec:+1m due:2027-01-02\r\nlast";
    let mut input = task_input(source, 1).unwrap();
    assert_eq!(input.title, "Café https://a.fr +C @D");
    assert_eq!(input.project, "+A");
    assert_eq!(input.context, "@B");
    assert_eq!(apply_task_input(source, 1, &input).unwrap(), source);
    input.priority.clear();
    input.due = "2027-02-02".into();
    input.project = "+Été".into();
    assert_eq!(
        apply_task_input(source, 1, &input).unwrap(),
        "head\r\n  2026-12-31 Café https://a.fr +C @D +Été @B ref:1 ref:2 rec:+1m due:2027-02-02\r\nlast"
    );
}

#[test]
fn tag_names_keep_accents_and_internal_punctuation() {
    for (query, expected) in [
        ("  +@Été  à\tParis ", "Été-à-Paris"),
        (" @ +  Cafe\u{301}\u{a0}C++ ", "Cafe\u{301}-C++"),
        ("++@ @ ", ""),
        ("", ""),
        ("@à-la-maison", "à-la-maison"),
    ] {
        assert_eq!(task_tag_slug(query), expected);
    }
}
