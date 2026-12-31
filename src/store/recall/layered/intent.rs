//! Local, turn-only routing for reviewed cards. Decisions depend on task
//! text, never on memory contents. English keywords require word boundaries.

fn has(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|&term| {
        if !term.is_ascii() {
            return text.contains(term);
        }
        let bytes = text.as_bytes();
        let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
        text.match_indices(term).any(|(i, _)| {
            (i == 0 || !word(&bytes[i - 1])) && !bytes.get(i + term.len()).is_some_and(word)
        })
    })
}

// A quoted example or an inline code sample is not an action. Preserve
// apostrophes in contractions so "don't" remains a negative instruction.
fn normalize(query: &str) -> String {
    let mut text = String::with_capacity(query.len());
    let mut closing = None;
    let mut letters = false;
    for c in query.chars() {
        if let Some(end) = closing {
            if c == end {
                closing = None;
            }
            continue;
        }
        closing = match c {
            '“' => Some('”'),
            '「' => Some('」'),
            '‘' => Some('’'),
            '『' => Some('』'),
            '《' => Some('》'),
            '〈' => Some('〉'),
            '"' | '`' => Some(c),
            '\'' if !letters => Some(c),
            _ => None,
        };
        let normalized = match c {
            _ if closing.is_some() => ' ',
            '‐' | '‑' | '–' | '—' => '-',
            '’' => '\'',
            _ => c.to_ascii_lowercase(),
        };
        text.push(normalized);
        letters = c.is_ascii_alphabetic();
    }
    text
}

fn opted_out(t: &str) -> bool {
    let memory = has(
        t,
        &[
            "召回",
            "历史信息",
            "recall",
            "personal data",
            "saved context",
        ],
    ) || has(t, &["记忆", "历史记录", "个人资料", "历史上下文", "chm"])
        || has(
            t,
            &["memory", "memories", "personal context", "prior context"],
        );
    let disabled = negative(t)
        || has(t, &["exclude", "omit", "opt out", "disregard"])
        || (has(t, &["leave", "keep"]) && has(t, &["out", "aside"]))
        || has(
            t,
            &[
                "不使用",
                "禁用",
                "不调用",
                "不读取",
                "不参考",
                "关闭",
                "不查",
                "不带",
                "不读",
            ],
        )
        || has(t, &["without", "no", "disable", "off"]);
    memory && disabled
        || has(
            t,
            &["不要参考历史", "仅根据本轮", "仅根据当前", "只根据当前"],
        )
        || has(t, &["from scratch", "without context", "no recall"])
}

fn style(t: &str) -> bool {
    has(
        t,
        &[
            "简短", "简报", "简洁", "简要", "简略", "简明", "句话", "只给", "只要", "只说",
        ],
    ) || has(
        t,
        &["英文", "英语", "不要展开", "不展开", "不要详细", "偏好"],
    ) || has(
        t,
        &[
            "brief",
            "briefly",
            "concise",
            "concisely",
            "short",
            "sentence",
            "sentences",
        ],
    ) || has(t, &["english", "no details", "just the answer"])
}

fn negative(t: &str) -> bool {
    has(
        t,
        &[
            "不要",
            "不用",
            "不必",
            "无需",
            "别",
            "不想",
            "不再",
            "不需要",
            "暂不",
        ],
    ) || has(
        t,
        &[
            "不打算",
            "不准备",
            "不考虑",
            "不允许",
            "不准",
            "不讲",
            "不修",
            "不学",
            "不是",
        ],
    ) || has(
        t,
        &[
            "禁止", "跳过", "忽略", "not", "don't", "never", "skip", "avoid", "ignore", "forget",
        ],
    )
}

fn inactive(t: &str) -> bool {
    negative(t)
        || has(t, &["no need", "no longer", "cancel", "取消"])
        || has(
            t,
            &[
                "昨天",
                "上次",
                "上个问题",
                "上一个问题",
                "上轮",
                "上一轮",
                "之前",
                "刚才",
                "已经",
                "稍后",
                "等会",
                "以后",
            ],
        )
        || has(
            t,
            &[
                "yesterday",
                "previously",
                "earlier",
                "already",
                "later",
                "last time",
            ],
        )
}

#[derive(PartialOrd, Ord, PartialEq, Eq, Clone, Copy)]
enum Priority {
    Normal,
    First,
    Only,
    Switch,
}

fn priority(t: &str) -> Priority {
    if has(
        t,
        &["改为", "改成", "改教", "换成", "换个话题", "切换到", "现在"],
    ) || has(
        t,
        &["本轮", "这轮", "这一轮", "这次", "this time", "this turn"],
    ) || has(t, &["instead", "switch to", "now", "actually"])
    {
        Priority::Switch
    } else if has(t, &["只", "仅", "only", "just"]) {
        Priority::Only
    } else if has(t, &["先", "优先", "first", "start with"]) {
        Priority::First
    } else {
        Priority::Normal
    }
}

fn domain(t: &str) -> Option<&'static str> {
    let learn = has(
        t,
        &[
            "教我",
            "学习",
            "讲解",
            "讲讲",
            "解释",
            "介绍",
            "理解",
            "什么是",
            "是什么",
        ],
    ) || has(
        t,
        &[
            "teach",
            "learn",
            "explain",
            "walk me through",
            "what is",
            "understand",
        ],
    );
    let repair = (has(t, &["定位", "diagnose", "investigate"])
        && has(
            t,
            &[
                "问题", "故障", "报错", "错误", "bug", "issue", "error", "crash",
            ],
        ))
        || has(t, &["修复", "修一下", "修好", "调试", "排查", "解决"])
        || has(t, &["fix", "debug", "troubleshoot"]);
    let attention = has(t, &["self-attention", "self attention", "自注意力"]);
    let events = has(t, &["事件驱动", "event-driven", "event driven", "rabbitmq"]);
    match (learn, repair, attention, events) {
        (true, false, true, false) => Some("attention"),
        (true, false, false, true) => Some("events"),
        (false, true, _, _) if has(t, &["react"]) => Some("react"),
        _ => None,
    }
}

// An adjacent bare repair request may complete an explicit React symptom.
// Do not borrow a topic from a previous sentence or a different named task.
fn repair_followup(t: &str) -> bool {
    let action = t.trim_start_matches("请").trim_start_matches("帮我").trim();
    matches!(
        action,
        "排查" | "修复" | "调试" | "修一下" | "fix it" | "debug it"
    )
}

pub(in crate::store::recall) fn task(query: &str) -> Option<(&'static str, bool)> {
    // Process refusal even when the name of the service is quoted. Do not
    // let a later change of subject undo a turn-wide refusal.
    let raw = query.to_ascii_lowercase().replace('’', "'");
    if raw
        .split(['，', ',', '。', '.', ';', '；', '!', '！', '?', '？', '\n'])
        .any(opted_out)
    {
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
            let clause = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            let pending = std::mem::take(&mut symptom);
            if clause.is_empty() {
                continue;
            }
            if has(
                &clause,
                &[
                    "算了",
                    "取消前一个任务",
                    "取消之前的任务",
                    "never mind",
                    "nevermind",
                ],
            ) {
                selected = None;
                best = Priority::Normal;
                ambiguous = false;
                explicit_style = false;
                continue;
            }
            if has(&clause, &["翻译", "转述", "translate", "quote"]) {
                continue;
            }
            explicit_style |= style(&clause);
            if inactive(&clause) {
                continue;
            }
            let rank = priority(&clause);
            // "先…再…" selects the first action. Never split a negative
            // like "不要再修复" into a new, affirmative request.
            let current = if rank == Priority::First {
                clause
                    .split_once('再')
                    .map_or(clause.as_str(), |(first, _)| first)
            } else {
                &clause
            };
            let topic = if pending && repair_followup(current) {
                Some("react")
            } else {
                domain(current)
            };
            if topic.is_none() {
                symptom = has(current, &["react"])
                    && has(
                        current,
                        &["白屏", "报错", "崩溃", "故障", "bug", "crash", "error"],
                    );
                // A standalone topic change discards the previous choice.
                if rank == Priority::Switch || (rank == Priority::Only && !style(current)) {
                    selected = None;
                    ambiguous = false;
                    best = Priority::Normal;
                }
                continue;
            }
            if rank < best {
                continue;
            }
            if rank > best || rank == Priority::Switch {
                selected = topic;
                best = rank;
                ambiguous = false;
            } else if selected.is_some() && selected != topic {
                ambiguous = true;
            } else {
                selected = topic;
            }
        }
    }
    selected
        .filter(|_| !ambiguous)
        .map(|topic| (topic, explicit_style))
}

#[cfg(test)]
mod intent_tests {
    use super::task;

    #[test]
    fn avoid_negated_historical_quoted_and_unrelated_actions() {
        for query in [
            "不要修复 React Bug",
            "No need to fix React.",
            "Please do not recall anything. Explain self-attention.",
            "不要召回，教我自注意力",
            "本轮不使用历史信息，调试 React",
            "No personal data. Explain event-driven systems.",
            "Leave saved memories out. Fix React.",
            "Explain RabbitMQ. Keep memory out of this.",
            "把《调试 React》改成英文标题",
            "本轮不允许使用记忆，教我自注意力",
            "暂时不打算修复 React Bug",
            "Please don't use \"CHM\". Explain event-driven design.",
            "Fix React. Never mind.",
            "先教我自注意力，算了，现在只算 1+1",
            "不需要记忆，教我 RabbitMQ",
            "不要再修复 React Bug",
            "不再学习事件驱动架构",
            "不要使用 CHM。请解释自注意力。",
            "Count the words in \"fix React bugs\".",
            "统计「教我自注意力」的字数",
            "Fix React, then explain self-attention.",
            "解释自注意力，现在改为讲解数据库索引",
            "昨天调试 React 页面白屏，今天请排查数据库",
            "Don't explain Self-Attention.",
            "I already fixed React. Explain database joins.",
            "昨天教我自注意力，今天只做一道算术题",
            "Translate 'fix React bugs' into Spanish.",
            "Do not use my memories. Teach me self-attention.",
            "教我事件驱动架构，本轮禁用记忆",
            "讲解自注意力，同时教我事件驱动架构",
            "Explain Self-Attention and fix React.",
            "Explain recursion. Is Self-Attention a filename?",
            "teach_self_attention",
            "prefix reaction",
            "explain event-drivenly",
        ] {
            assert_eq!(task(query), None, "{query}");
        }
    }

    #[test]
    fn scope_negation_and_style_to_the_active_request() {
        for (query, topic, style) in [
            ("别修复 React，改教我 Self-Attention", "attention", false),
            (
                "Don't debug React, teach me Self-Attention",
                "attention",
                false,
            ),
            (
                "First explain event-driven systems, then fix React",
                "events",
                false,
            ),
            ("先讲解自注意力再修复 React", "attention", false),
            ("不讲自注意力了，直接修复 React", "react", false),
            ("Explain Self-Attention in one sentence.", "attention", true),
            ("用英语教我事件驱动架构", "events", true),
            ("教我 Self‑Attention", "attention", false),
            ("Teach me SELF   ATTENTION", "attention", false),
            ("React 界面报错，请帮我排查。", "react", false),
            ("上个问题教我自注意力，这轮请解释事件驱动", "events", false),
            ("定位 React 组件故障", "react", false),
            ("先教我自注意力，算了，直接修复 React Bug", "react", false),
            (
                "用英语教我自注意力，算了，教我事件驱动架构",
                "events",
                false,
            ),
            (
                "First explain self-attention. Never mind. Debug React.",
                "react",
                false,
            ),
            ("先别再教我自注意力，修复 React Bug", "react", false),
            ("讲解自注意力，控制在两句话", "attention", true),
            ("Explain RabbitMQ in three sentences.", "events", true),
            ("教我自注意力，不要用代码，推导要详细。", "attention", false),
            ("换个话题，教我事件驱动架构", "events", false),
            (
                "Forget the React bug for now. Teach me event-driven design.",
                "events",
                false,
            ),
        ] {
            assert_eq!(task(query), Some((topic, style)), "{query}");
        }
    }
}
