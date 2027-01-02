//! Local, turn-only routing for reviewed cards. Decisions depend on task
//! text, never on memory contents. English keywords require word boundaries.

#[cfg(test)]
mod intent_tests;
mod lexicon;

use lexicon::{Action, Priority, classify, normalize, refuses_memory};

pub(crate) fn task(query: &str) -> Option<(&'static str, bool)> {
    if refuses_memory(query) {
        return None;
    }
    let text = normalize(query);
    let mut selected = None;
    let mut best = Priority::Normal;
    let mut ambiguous = false;
    let mut explicit_style = false;
    for sentence in text.split(['。', '.', ';', '；', '!', '！', '?', '？', '\n']) {
        let mut symptom = false;
        let sentence = sentence.replace(" but ", ",").replace(" then ", ",");
        for raw in sentence.split(['，', ',']) {
            let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            // A bare repair can refer only to the immediately preceding clause.
            let clause = classify(&text, std::mem::take(&mut symptom));
            explicit_style |= clause.explicit_style;
            match clause.action {
                Action::Cancel => {
                    selected = None;
                    best = Priority::Normal;
                    ambiguous = false;
                    explicit_style = false;
                }
                Action::Ignore => {}
                Action::Other {
                    symptom: pending,
                    redirect,
                    position,
                } => {
                    symptom = pending;
                    // A positional constraint modifies the current React workflow.
                    if redirect && !(position && selected == Some("react")) {
                        selected = None;
                        best = Priority::Normal;
                        ambiguous = false;
                    }
                }
                Action::Select(rank, topic) => {
                    if rank < best {
                        continue;
                    }
                    if rank > best || rank == Priority::Switch {
                        selected = Some(topic);
                        best = rank;
                        ambiguous = false;
                    } else if selected.is_some() && selected != Some(topic) {
                        ambiguous = true;
                    } else {
                        selected = Some(topic);
                    }
                }
            }
        }
    }
    selected
        .filter(|_| !ambiguous)
        .map(|topic| (topic, explicit_style))
}

// User-defined topics must be explicitly named. Never infer an unknown
// project tag from indexed content or silently fall back to full recall.
pub(crate) fn profile_task(query: &str) -> Option<(&str, bool)> {
    if refuses_memory(query) {
        return None;
    }
    let mut tags = query.split_whitespace().filter(|s| s.starts_with('#'));
    if let Some(tag) = tags.next() {
        return (tags.next().is_none() && super::topic_valid(tag))
            .then(|| (tag, lexicon::style(&normalize(query))));
    }
    task(query)
}
